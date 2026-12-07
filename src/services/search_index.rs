use std::fs;
use std::path::Path;
use std::sync::Mutex;

use tantivy::collector::TopDocs;
use tantivy::query::QueryParser;
use tantivy::schema::{Field, STORED, STRING, Schema, TEXT, Value};
use tantivy::snippet::SnippetGenerator;
use tantivy::{Index, IndexReader, IndexWriter, ReloadPolicy, TantivyDocument, Term, doc};
use thiserror::Error;
use walkdir::{DirEntry, WalkDir};

use crate::utils::uri::resolve_uri;

const EXCLUDED_DIRS: &[&str] = &[".obsidian", ".git", ".trash"];
const INDEX_WRITER_MEMORY_BYTES: usize = 20_000_000; // 20 MB single-thread budget
const SNIPPET_MAX_CHARS: usize = 200;

#[derive(Debug, Error)]
pub enum SearchIndexError {
    #[error("Tantivy error: {0}")]
    Tantivy(#[from] tantivy::TantivyError),
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("Invalid URI: {0}")]
    InvalidUri(String),
    #[error("Search index writer lock was poisoned")]
    LockPoisoned,
}

#[derive(Debug, Clone)]
pub struct SearchHit {
    pub uri: String,
    pub title: String,
    pub score: f32,
    pub snippet: String,
}

pub struct SearchIndex {
    index: Index,
    reader: IndexReader,
    writer: Mutex<IndexWriter>,
    uri_field: Field,
    title_field: Field,
    body_field: Field,
}

impl SearchIndex {
    /// Creates an in-memory Tantivy index and populates it with all markdown files in `vault_root`.
    pub fn new(vault_root: &Path) -> Result<Self, SearchIndexError> {
        let mut schema_builder = Schema::builder();
        // STRING = indexed verbatim as a single token (enables exact deletion by URI)
        let uri_field = schema_builder.add_text_field("uri", STRING | STORED);
        // TEXT = tokenized & lowercased for full-text search
        let title_field = schema_builder.add_text_field("title", TEXT | STORED);
        let body_field = schema_builder.add_text_field("body", TEXT | STORED);
        let schema = schema_builder.build();

        let index = Index::create_in_ram(schema);

        // Single-threaded writer avoids per-thread memory floor issues on high-core CPUs
        // and keeps parallel `cargo test` runs lightweight.
        let mut writer = index.writer_with_num_threads(1, INDEX_WRITER_MEMORY_BYTES)?;

        for entry in WalkDir::new(vault_root)
            .into_iter()
            .filter_entry(is_not_excluded)
            .filter_map(Result::ok)
        {
            if !entry.file_type().is_file() {
                continue;
            }

            let path = entry.path();
            if path.extension().is_none_or(|ext| ext != "md") {
                continue;
            }

            if let Ok(relative) = path.strip_prefix(vault_root)
                && let Ok(body) = fs::read_to_string(path)
            {
                let normalized = relative.to_string_lossy().replace('\\', "/");
                let uri = format!("vault://{normalized}");
                let title = extract_title(path);

                writer.add_document(doc!(
                    uri_field => uri,
                    title_field => title,
                    body_field => body,
                ))?;
            }
        }

        writer.commit()?;

        // Manual reload guarantees immediate read-after-write consistency after commits.
        let reader = index
            .reader_builder()
            .reload_policy(ReloadPolicy::Manual)
            .try_into()?;

        Ok(Self {
            index,
            reader,
            writer: Mutex::new(writer),
            uri_field,
            title_field,
            body_field,
        })
    }

    /// Executes a fuzzy full-text search across note titles and bodies.
    pub fn search(
        &self,
        query_str: &str,
        limit: usize,
    ) -> Result<Vec<SearchHit>, SearchIndexError> {
        let trimmed = query_str.trim();
        if trimmed.is_empty() || limit == 0 {
            return Ok(Vec::new());
        }

        let searcher = self.reader.searcher();
        let mut query_parser =
            QueryParser::for_index(&self.index, vec![self.title_field, self.body_field]);

        // Boost title matches above body matches
        query_parser.set_field_boost(self.title_field, 2.0);

        // Enable fuzzy matching (edit distance 1, transpositions cost 1) on both fields
        query_parser.set_field_fuzzy(self.title_field, false, 1, true);
        query_parser.set_field_fuzzy(self.body_field, false, 1, true);

        // Lenient parsing prevents syntax errors when an LLM sends punctuation like `[[link]]` or `C++`
        let (parsed_query, parse_errors) = query_parser.parse_query_lenient(trimmed);
        let query = if parse_errors.is_empty() {
            parsed_query
        } else {
            let sanitized = sanitize_query(trimmed);
            if sanitized.is_empty() {
                return Ok(Vec::new());
            }
            query_parser.parse_query_lenient(&sanitized).0
        };

        let top_docs = searcher.search(&query, &TopDocs::with_limit(limit).order_by_score())?;

        let mut snippet_generator = SnippetGenerator::create(&searcher, &*query, self.body_field)?;
        snippet_generator.set_max_num_chars(SNIPPET_MAX_CHARS);

        let mut hits = Vec::with_capacity(top_docs.len());

        for (score, doc_address) in top_docs {
            let retrieved_doc: TantivyDocument = searcher.doc(doc_address)?;

            let uri = retrieved_doc
                .get_first(self.uri_field)
                .and_then(|v| v.as_str())
                .unwrap_or_default()
                .to_string();

            let title = retrieved_doc
                .get_first(self.title_field)
                .and_then(|v| v.as_str())
                .unwrap_or_default()
                .to_string();

            let raw_snippet = snippet_generator.snippet_from_doc(&retrieved_doc);
            let mut snippet = collapse_whitespace(raw_snippet.fragment());

            // Fallback when the query matched the title rather than the body
            if snippet.is_empty() {
                let body_preview = retrieved_doc
                    .get_first(self.body_field)
                    .and_then(|v| v.as_str())
                    .unwrap_or_default();
                snippet = truncate_chars(&collapse_whitespace(body_preview), SNIPPET_MAX_CHARS);
            }

            hits.push(SearchHit {
                uri,
                title,
                score,
                snippet,
            });
        }

        Ok(hits)
    }

    /// Inserts or replaces a single note in the index by reading its latest contents from disk.
    pub fn upsert_file(&self, vault_root: &Path, uri: &str) -> Result<(), SearchIndexError> {
        let path = resolve_uri(uri, vault_root).map_err(SearchIndexError::InvalidUri)?;
        let body = fs::read_to_string(&path)?;
        let title = extract_title(&path);

        let mut writer = self
            .writer
            .lock()
            .map_err(|_| SearchIndexError::LockPoisoned)?;

        // Tantivy segments are immutable: updates are delete-by-term + re-insert
        writer.delete_term(Term::from_field_text(self.uri_field, uri));
        writer.add_document(doc!(
            self.uri_field => uri,
            self.title_field => title,
            self.body_field => body,
        ))?;
        writer.commit()?;
        self.reader.reload()?;

        Ok(())
    }

    /// Removes a note from the index by its exact `vault://` URI.
    pub fn delete_uri(&self, uri: &str) -> Result<(), SearchIndexError> {
        let mut writer = self
            .writer
            .lock()
            .map_err(|_| SearchIndexError::LockPoisoned)?;

        writer.delete_term(Term::from_field_text(self.uri_field, uri));
        writer.commit()?;
        self.reader.reload()?;

        Ok(())
    }
}

fn is_not_excluded(entry: &DirEntry) -> bool {
    let name = entry.file_name().to_string_lossy();
    !EXCLUDED_DIRS.iter().any(|ex| *ex == name)
}

fn extract_title(path: &Path) -> String {
    path.file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default()
}

fn collapse_whitespace(input: &str) -> String {
    input.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn truncate_chars(input: &str, max_chars: usize) -> String {
    let mut chars = input.chars();
    let truncated: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        format!("{truncated}...")
    } else {
        truncated
    }
}

fn sanitize_query(input: &str) -> String {
    let cleaned: String = input
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || c == '_' {
                c
            } else {
                ' '
            }
        })
        .collect();
    collapse_whitespace(&cleaned).to_lowercase()
}
