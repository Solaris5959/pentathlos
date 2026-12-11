# Obsidian MCP Server TODO

## P0 — Core / Essential

- [x] Expose vault directories and files as MCP Resources
- [x] Tool to read notes
- [x] Tool to create new notes
- [x] Tool to append text to existing notes
- [x] Tool to search & replace text within a note (replaces granular list/task editing)
- [x] Tool to delete notes
- [ ] Tool to move/rename files (without auto-updating references)
- [x] Tool to search vault by filename
- [x] Tool to search vault by text content (Tantivy fuzzy full-text search)
- [ ] Prevent writes outside the configured vault root (verify `..` path traversal blocking in `resolve_uri`)
- [x] Atomic file writes
- [ ] Configurable excluded paths
- [ ] Consistent MCP error handling
- [x] Basic unit tests for every added feature in P0

## P1 — Obsidian Semantics & Properties

- [ ] Basic Markdown parsing / AST in Rust
- [ ] YAML/frontmatter parsing in Rust
- [ ] Parse and resolve Obsidian internal links (`[[]]`)
- [ ] Support link aliases (`[[note|alias]]`)
- [ ] Support heading links (`[[note#heading]]`)
- [ ] Support block references (`[[note#^block]]`)
- [ ] Parse Obsidian embeds (`![[...]]`)
- [ ] Find backlinks to a note
- [ ] Find outgoing links from a note
- [ ] Find unresolved/broken internal links
- [ ] Read note properties / frontmatter
- [ ] Update note properties
- [ ] Query notes by property
- [ ] List all tags and usage counts
- [ ] Find notes by tag
- [ ] Correctly distinguish tags in Markdown, YAML, and code blocks

## P1 — Safe Mutations & Index Sync

- [ ] Watch vault filesystem for changes & incrementally update search index
- [ ] Add dry-run mode for mutations
- [ ] Return before/after diffs for edits
- [ ] Maximum file-size limits

## P2 — Search & Context (LLM Power Tools)

- [ ] Search within a directory/subtree across all search tools
- [ ] Search excluding configured directories across all search tools
- [ ] Tag & Property search
- [ ] Link/backlink search
- [ ] `get_note_context` tool (Mega-tool returning note contents + frontmatter + backlinks + outgoing links + tags in one payload)
- [ ] Vault health/diagnostics tool (Find broken links, orphans, empty notes, malformed YAML)

## P2 — MCP Resources

- [x] `vault://index`
- [ ] `vault://daily/today`

## P3 — Architecture & Infrastructure

- [ ] Build reusable Rust vault engine independent of MCP
- [x] Keep MCP layer thin over vault primitives
- [ ] Create reusable `resolve_link()` primitive
- [ ] Create reusable `backlinks()` primitive
- [x] Create reusable `search()` abstraction
- [ ] Create reusable mutation/diff abstraction
- [x] Add comprehensive unit tests
- [ ] Add integration tests against real Obsidian vaults
- [ ] Expand fixture vault to contain common Obsidian syntax (wikilinks, frontmatter, tags, embeds)
- [ ] Benchmark indexing/search performance

## P4 — Reach Goals & Advanced Features

- [ ] Detect newly added attachments
- [ ] Recent Screenshot Sorting to appropriate note directories
- [ ] Find notes referencing an attachment
- [ ] Find unused/missing attachments
- [ ] Parse callouts
- [ ] Support daily notes & note templates natively
- [ ] Vault graph mapping (Query incoming/outgoing graph edges)
- [ ] Find connected/isolated notes
- [ ] Find clusters of related notes
- [ ] Export vault graph (JSON, Graphviz/DOT, Mermaid)
- [ ] MCP prompt for daily note creation
- [ ] MCP prompt for weekly review
- [ ] Allow user-defined prompt templates

## Running/Developing

To test against the MCP server, use `npx @modelcontextprotocol/inspector cargo run --quiet` to send messages to the server and receive responses.

To build and run the MCP server, use `cargo build` and `cargo run --quiet`.

To connect the MCP server to your local LLM, point the MCP to the local working directory, with command `cargo` and arguments `run` and `--quiet`.
Note that `--quiet` is required, otherwise the LLM will be inundated with logs and it will be unable to properly parse the incoming information.