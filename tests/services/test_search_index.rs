use crate::common::TestVault;
use pentathlos::services::{SearchIndex, SearchIndexError};
use std::fs;
use std::sync::Arc;
use std::thread;
use tempfile::TempDir;

#[test]
fn test_new_indexes_seeded_vault_root_and_nested_notes() {
    let vault = TestVault::new();
    let index = SearchIndex::new(&vault.path()).expect("Failed to build SearchIndex");

    let home_hits = index.search("Home", 10).unwrap();
    assert_eq!(home_hits.len(), 1);
    assert_eq!(home_hits[0].uri, "vault://Home.md");
    assert_eq!(home_hits[0].title, "Home");
    assert!(home_hits[0].score > 0.0);

    let nested_hits = index.search("Rust Server", 10).unwrap();
    assert_eq!(nested_hits.len(), 1);
    assert_eq!(nested_hits[0].uri, "vault://Projects/Rust_Server.md");
    assert_eq!(nested_hits[0].title, "Rust_Server");
}

#[test]
fn test_new_handles_empty_vault() {
    let empty_dir = TempDir::new().expect("Failed to create temp dir");
    let index = SearchIndex::new(empty_dir.path()).expect("Empty vault should index cleanly");

    let hits = index.search("anything", 10).unwrap();
    assert!(hits.is_empty());
}

#[test]
fn test_new_handles_nonexistent_vault_directory_gracefully() {
    let temp = TempDir::new().unwrap();
    let missing_path = temp.path().join("does_not_exist");

    let index = SearchIndex::new(&missing_path).expect("WalkDir errors should be filtered");
    assert!(index.search("anything", 10).unwrap().is_empty());
}

#[test]
fn test_new_excludes_ignored_directories_and_non_markdown_files() {
    let vault = TestVault::new();

    // Seed markdown files inside all excluded directories (.obsidian already exists in TestVault)
    fs::write(
        vault.path().join(".obsidian/HiddenNote.md"),
        "secret_obsidian_token",
    )
    .unwrap();

    let git_dir = vault.path().join(".git");
    fs::create_dir_all(&git_dir).unwrap();
    fs::write(git_dir.join("CommitNote.md"), "secret_git_token").unwrap();

    let trash_dir = vault.path().join(".trash");
    fs::create_dir_all(&trash_dir).unwrap();
    fs::write(trash_dir.join("DeletedNote.md"), "secret_trash_token").unwrap();

    // Seed non-markdown files (different extension and no extension)
    fs::write(vault.path().join("PlainText.txt"), "secret_txt_token").unwrap();
    fs::write(vault.path().join("README"), "secret_noext_token").unwrap();

    let index = SearchIndex::new(&vault.path()).unwrap();

    assert!(
        index
            .search("secret_obsidian_token", 10)
            .unwrap()
            .is_empty()
    );
    assert!(index.search("secret_git_token", 10).unwrap().is_empty());
    assert!(index.search("secret_trash_token", 10).unwrap().is_empty());
    assert!(index.search("secret_txt_token", 10).unwrap().is_empty());
    assert!(index.search("secret_noext_token", 10).unwrap().is_empty());
    assert!(index.search("workspace", 10).unwrap().is_empty());
}

#[test]
fn test_new_skips_invalid_utf8_markdown_files_without_failing() {
    let vault = TestVault::new();

    // Invalid UTF-8 bytes in a .md file should be skipped rather than aborting startup
    fs::write(vault.path().join("Corrupt.md"), [0xFF, 0xFE, 0xFD, 0x80]).unwrap();
    fs::write(vault.path().join("Valid.md"), "healthy_sentinel_word").unwrap();

    let index = SearchIndex::new(&vault.path()).expect("Corrupt file should be skipped");

    let hits = index.search("healthy_sentinel_word", 10).unwrap();
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].uri, "vault://Valid.md");
}

#[test]
fn test_search_empty_whitespace_and_zero_limit_return_empty() {
    let vault = TestVault::new();
    let index = SearchIndex::new(&vault.path()).unwrap();

    assert!(index.search("", 10).unwrap().is_empty());
    assert!(index.search("   \t\n  ", 10).unwrap().is_empty());
    assert!(index.search("Home", 0).unwrap().is_empty());
}

#[test]
fn test_search_fuzzy_matching_handles_single_edit_typos() {
    let vault = TestVault::new();
    fs::write(
        vault.path().join("Architecture.md"),
        "Modern microservice orchestration relies on resilient state machines.",
    )
    .unwrap();

    let index = SearchIndex::new(&vault.path()).unwrap();

    // 1-character substitution (e -> i)
    let sub_hits = index.search("orchistration", 10).unwrap();
    assert_eq!(sub_hits.len(), 1);
    assert_eq!(sub_hits[0].uri, "vault://Architecture.md");

    // 1-character deletion (missing 'i')
    let del_hits = index.search("orchestraton", 10).unwrap();
    assert_eq!(del_hits.len(), 1);
    assert_eq!(del_hits[0].uri, "vault://Architecture.md");

    // 1-character transposition ('ra' -> 'ar')
    let trans_hits = index.search("orchestartion", 10).unwrap();
    assert_eq!(trans_hits.len(), 1);
    assert_eq!(trans_hits[0].uri, "vault://Architecture.md");

    // Edit distance > 1 should NOT match
    let far_hits = index.search("orxhzstrxtion", 10).unwrap();
    assert!(far_hits.is_empty());
}

#[test]
fn test_search_is_case_insensitive() {
    let vault = TestVault::new();
    let index = SearchIndex::new(&vault.path()).unwrap();

    let hits = index.search("RUST SERVER", 10).unwrap();
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].uri, "vault://Projects/Rust_Server.md");
}

#[test]
fn test_search_title_boost_outranks_body_only_match() {
    let vault = TestVault::new();

    fs::write(
        vault.path().join("Kubernetes.md"),
        "General notes about container tooling and deployment workflows.",
    )
    .unwrap();
    fs::write(
        vault.path().join("Deployment.md"),
        "General notes about kubernetes tooling and deployment workflows.",
    )
    .unwrap();

    let index = SearchIndex::new(&vault.path()).unwrap();
    let hits = index.search("kubernetes", 10).unwrap();

    assert_eq!(hits.len(), 2);
    assert_eq!(hits[0].uri, "vault://Kubernetes.md");
    assert_eq!(hits[1].uri, "vault://Deployment.md");
    assert!(hits[0].score > hits[1].score);
}

#[test]
fn test_search_supports_phrase_and_boolean_queries() {
    let vault = TestVault::new();

    fs::write(
        vault.path().join("Consensus.md"),
        "distributed consensus protocol for state replication",
    )
    .unwrap();
    fs::write(
        vault.path().join("Storage.md"),
        "distributed storage engine without replication",
    )
    .unwrap();
    fs::write(
        vault.path().join("Separated.md"),
        "consensus happens after distributed nodes vote",
    )
    .unwrap();

    let index = SearchIndex::new(&vault.path()).unwrap();

    // Quoted phrase requires adjacent terms in order
    let phrase_hits = index.search("\"distributed consensus\"", 10).unwrap();
    assert_eq!(phrase_hits.len(), 1);
    assert_eq!(phrase_hits[0].uri, "vault://Consensus.md");

    // Boolean exclusion
    let exclude_hits = index.search("distributed -storage -vote", 10).unwrap();
    assert_eq!(exclude_hits.len(), 1);
    assert_eq!(exclude_hits[0].uri, "vault://Consensus.md");

    // Boolean AND
    let and_hits = index.search("distributed AND storage", 10).unwrap();
    assert_eq!(and_hits.len(), 1);
    assert_eq!(and_hits[0].uri, "vault://Storage.md");
}

#[test]
fn test_search_lenient_parser_handles_markdown_and_broken_syntax() {
    let vault = TestVault::new();
    let index = SearchIndex::new(&vault.path()).unwrap();

    // Unclosed quotes, brackets, wikilinks, and operators should fall back to matching valid terms
    let hits = index
        .search("[[Rust]] (unclosed [group \"orphan quote + - :", 10)
        .expect("Broken syntax should not error");
    assert!(!hits.is_empty());
    assert_eq!(hits[0].uri, "vault://Projects/Rust_Server.md");

    // Unknown field-like prefixes common in notes (e.g. "TODO: Rust") should also match
    let colon_hits = index
        .search("TODO: Rust", 10)
        .expect("Unknown field prefix should fall back cleanly");
    assert!(!colon_hits.is_empty());
    assert_eq!(colon_hits[0].uri, "vault://Projects/Rust_Server.md");

    // Pure punctuation / syntax symbols should return empty without erroring
    let punct_hits = index
        .search("[[[ ::: ((( \"\"\" +-", 10)
        .expect("Punctuation-only query should not error");
    assert!(punct_hits.is_empty());
}

#[test]
fn test_search_respects_limit_and_orders_by_descending_score() {
    let vault = TestVault::new();

    for i in 1..=5 {
        let content = "telemetry ".repeat(i);
        fs::write(vault.path().join(format!("Note_{i}.md")), content).unwrap();
    }

    let index = SearchIndex::new(&vault.path()).unwrap();
    let hits = index.search("telemetry", 3).unwrap();

    assert_eq!(hits.len(), 3);
    assert!(hits[0].score >= hits[1].score);
    assert!(hits[1].score >= hits[2].score);
}

#[test]
fn test_search_snippet_collapses_whitespace_on_body_match() {
    let vault = TestVault::new();
    fs::write(
        vault.path().join("Formatting.md"),
        "First line\n\n\tSecond   line   with   quantum_flux   marker\n\nThird line",
    )
    .unwrap();

    let index = SearchIndex::new(&vault.path()).unwrap();
    let hits = index.search("quantum_flux", 10).unwrap();

    assert_eq!(hits.len(), 1);
    assert!(hits[0].snippet.contains("quantum_flux"));
    assert!(!hits[0].snippet.contains('\n'));
    assert!(!hits[0].snippet.contains('\t'));
    assert!(!hits[0].snippet.contains("  "));
}

#[test]
fn test_search_snippet_fallback_short_long_multibyte_and_empty_bodies() {
    let vault = TestVault::new();

    // 1. Title-only match with short body (< 200 chars) -> collapsed, NO trailing "..."
    fs::write(
        vault.path().join("ShortTitleMatch.md"),
        "Line one\n\n\tLine two   extra",
    )
    .unwrap();

    // 2. Title-only match with long multibyte UTF-8 body (> 200 chars) -> truncated with "..."
    let long_body = "café 🦀 ".repeat(40);
    fs::write(vault.path().join("LongTitleMatch.md"), long_body).unwrap();

    // 3. Title-only match with empty body -> empty snippet, no panic
    fs::write(vault.path().join("EmptyBodyMatch.md"), "").unwrap();

    let index = SearchIndex::new(&vault.path()).unwrap();

    let short_hits = index.search("ShortTitleMatch", 10).unwrap();
    assert_eq!(short_hits.len(), 1);
    assert_eq!(short_hits[0].snippet, "Line one Line two extra");
    assert!(!short_hits[0].snippet.ends_with("..."));

    let long_hits = index.search("LongTitleMatch", 10).unwrap();
    assert_eq!(long_hits.len(), 1);
    assert!(long_hits[0].snippet.ends_with("..."));
    // 200 chars + 3 chars for "..."
    assert_eq!(long_hits[0].snippet.chars().count(), 203);

    let empty_hits = index.search("EmptyBodyMatch", 10).unwrap();
    assert_eq!(empty_hits.len(), 1);
    assert_eq!(empty_hits[0].snippet, "");
}

#[test]
fn test_upsert_file_inserts_new_note_and_replaces_existing_without_duplicates() {
    let vault = TestVault::new();
    let index = SearchIndex::new(&vault.path()).unwrap();

    // Create a brand new note after index initialization
    let new_path = vault.path().join("DynamicNote.md");
    fs::write(&new_path, "initial_obsidian_phrase").unwrap();

    index
        .upsert_file(&vault.path(), "vault://DynamicNote.md")
        .expect("Failed to upsert new file");

    let initial_hits = index.search("initial_obsidian_phrase", 10).unwrap();
    assert_eq!(initial_hits.len(), 1);
    assert_eq!(initial_hits[0].uri, "vault://DynamicNote.md");

    // Overwrite the note on disk and re-upsert
    fs::write(&new_path, "updated_replacement_phrase").unwrap();
    index
        .upsert_file(&vault.path(), "vault://DynamicNote.md")
        .expect("Failed to upsert updated file");

    // Old term must be purged (proves delete_term ran before add_document)
    assert!(
        index
            .search("initial_obsidian_phrase", 10)
            .unwrap()
            .is_empty()
    );

    // New term must appear exactly once (no duplicate documents)
    let updated_hits = index.search("updated_replacement_phrase", 10).unwrap();
    assert_eq!(updated_hits.len(), 1);
    assert_eq!(updated_hits[0].uri, "vault://DynamicNote.md");
}

#[test]
fn test_upsert_file_error_paths() {
    let vault = TestVault::new();
    let index = SearchIndex::new(&vault.path()).unwrap();

    // Invalid URI scheme -> SearchIndexError::InvalidUri
    let invalid_uri_err = index
        .upsert_file(&vault.path(), "http://Home.md")
        .expect_err("Expected InvalidUri error");
    assert!(matches!(invalid_uri_err, SearchIndexError::InvalidUri(_)));
    assert!(invalid_uri_err.to_string().contains("Invalid URI"));

    // Valid URI pointing to nonexistent file -> SearchIndexError::Io
    let missing_file_err = index
        .upsert_file(&vault.path(), "vault://NonExistent.md")
        .expect_err("Expected Io error");
    assert!(matches!(missing_file_err, SearchIndexError::Io(_)));
    assert!(missing_file_err.to_string().contains("I/O error"));
}

#[test]
fn test_delete_uri_removes_existing_and_is_idempotent_for_missing() {
    let vault = TestVault::new();
    let index = SearchIndex::new(&vault.path()).unwrap();

    assert_eq!(index.search("Home", 10).unwrap().len(), 1);

    // Delete an indexed note
    index
        .delete_uri("vault://Home.md")
        .expect("Failed to delete indexed URI");
    assert!(index.search("Home", 10).unwrap().is_empty());

    // Unrelated notes must remain intact
    assert_eq!(index.search("Rust Server", 10).unwrap().len(), 1);

    // Deleting an already-absent URI should succeed cleanly
    index
        .delete_uri("vault://NeverExisted.md")
        .expect("Deleting missing URI should be idempotent");
    assert_eq!(index.search("Rust Server", 10).unwrap().len(), 1);
}

#[test]
fn test_search_index_error_display_variants() {
    let lock_err = SearchIndexError::LockPoisoned;
    assert_eq!(
        lock_err.to_string(),
        "Search index writer lock was poisoned"
    );

    let uri_err = SearchIndexError::InvalidUri("bad://uri".to_string());
    assert_eq!(uri_err.to_string(), "Invalid URI: bad://uri");

    let io_err = SearchIndexError::from(std::io::Error::new(
        std::io::ErrorKind::NotFound,
        "missing file",
    ));
    assert!(io_err.to_string().contains("I/O error"));
}

#[test]
fn test_search_index_concurrent_reads_and_writes() {
    let vault = TestVault::new();
    let index = Arc::new(SearchIndex::new(&vault.path()).unwrap());

    let mut handles = Vec::new();

    // Concurrent readers
    for _ in 0..4 {
        let idx = Arc::clone(&index);
        handles.push(thread::spawn(move || {
            for _ in 0..20 {
                let hits = idx.search("Rust", 10).unwrap();
                assert!(!hits.is_empty());
            }
        }));
    }

    // Concurrent writer performing upserts and deletes
    let writer_idx = Arc::clone(&index);
    let vault_path = vault.path();
    handles.push(thread::spawn(move || {
        for i in 0..5 {
            let uri = format!("vault://Concurrent_{i}.md");
            let file_path = vault_path.join(format!("Concurrent_{i}.md"));
            fs::write(&file_path, format!("concurrent_payload_{i}")).unwrap();
            writer_idx.upsert_file(&vault_path, &uri).unwrap();
            writer_idx.delete_uri(&uri).unwrap();
        }
    }));

    for handle in handles {
        handle.join().expect("Worker thread panicked");
    }
}
