use crate::common::TestVault;
use std::fs;

use pentathlos::services::SearchIndex;
use pentathlos::tools::{
    AppendFileParams, ContentSearchParams, CreateFileParams, DeleteFileParams, EditFileParams,
    FilenameSearchParams, append, content_search, create, delete, edit, filename_search,
};

#[tokio::test]
async fn test_filename_search_exact_match() {
    let vault = TestVault::new();

    // Leverage the default "Home.md" seeded in TestVault
    let params = FilenameSearchParams {
        filename: "Home.md".to_string(),
        directory: None,
    };

    let result = filename_search(params, &vault.path()).await;

    assert!(result.is_ok());
    let output = result.unwrap();
    assert!(output.contains("Home.md"));
    assert!(output.contains("# Home Note"));
}

#[tokio::test]
async fn test_filename_search_filters_by_subdirectory() {
    let vault = TestVault::new();

    // TestVault already creates Projects/Rust_Server.md with "# Rust Server".
    // Let's create a duplicate file in the root to ensure filtering works.
    fs::write(vault.path().join("Rust_Server.md"), "Root level copy").unwrap();

    let params = FilenameSearchParams {
        filename: "Rust_Server.md".to_string(),
        directory: Some("Projects".to_string()),
    };

    let result = filename_search(params, &vault.path()).await.unwrap();

    // Should ONLY return the original one in the Projects folder
    assert!(result.contains("# Rust Server"));
    assert!(!result.contains("Root level copy"));
}

#[tokio::test]
async fn test_filename_search_regex_multiple_matches() {
    let vault = TestVault::new();

    // We still inject these specific files because the default vault
    // lacks a good regex pattern group, but we rely on TestVault for the environment.
    fs::write(vault.path().join("Daily_2023-10-01.md"), "Day 1").unwrap();
    fs::write(vault.path().join("Daily_2023-10-02.md"), "Day 2").unwrap();

    let params = FilenameSearchParams {
        filename: r"Daily_\d{4}-\d{2}-\d{2}\.md".to_string(),
        directory: None,
    };

    let result = filename_search(params, &vault.path()).await.unwrap();

    assert!(result.contains("Daily_2023-10-01.md"));
    assert!(result.contains("Day 1"));
    assert!(result.contains("Daily_2023-10-02.md"));
    assert!(result.contains("Day 2"));

    // Make sure it doesn't accidentally pick up Home.md
    assert!(!result.contains("Home Note"));
}

#[tokio::test]
async fn test_filename_search_no_results() {
    let vault = TestVault::new();
    // The vault is already populated with Home.md and Projects/, so we
    // don't need to manually create an "Existing.md" to prove it doesn't find it.

    let params = FilenameSearchParams {
        filename: "Nonexistent.md".to_string(),
        directory: None,
    };

    let result = filename_search(params, &vault.path()).await;

    assert!(result.is_ok());
    assert_eq!(result.unwrap(), "No matching files found.");
}

#[tokio::test]
async fn test_filename_search_invalid_regex_fails() {
    let vault = TestVault::new();

    let params = FilenameSearchParams {
        filename: "[Unclosed group".to_string(), // Invalid regex
        directory: None,
    };

    let result = filename_search(params, &vault.path()).await;

    assert!(result.is_err());
    assert!(result.unwrap_err().contains("Failed to parse filename"));
}

#[tokio::test]
async fn test_filename_search_security_prevents_directory_traversal() {
    let vault = TestVault::new();

    let params = FilenameSearchParams {
        filename: ".*".to_string(),
        directory: Some("../../../etc".to_string()),
    };

    let result = filename_search(params, &vault.path()).await;

    assert!(result.is_err());
    assert!(
        result
            .unwrap_err()
            .contains("Path must be relative and within the vault")
    );
}

#[tokio::test]
async fn test_filename_search_security_prevents_absolute_paths() {
    let vault = TestVault::new();

    let params = FilenameSearchParams {
        filename: ".*".to_string(),
        directory: Some("/usr/bin".to_string()), // Or "C:\\Windows"
    };

    let result = filename_search(params, &vault.path()).await;

    assert!(result.is_err());
    assert!(
        result
            .unwrap_err()
            .contains("Path must be relative and within the vault")
    );
}

#[tokio::test]
async fn test_filename_search_missing_subdirectory_fails_gracefully() {
    let vault = TestVault::new();

    let params = FilenameSearchParams {
        filename: ".*".to_string(),
        directory: Some("GhostFolder".to_string()),
    };

    let result = filename_search(params, &vault.path()).await;

    assert!(result.is_err());
    assert!(result.unwrap_err().contains("does not exist in the vault"));
}

fn count_result_entries(output: &str) -> usize {
    output
        .lines()
        .filter(|line| line.contains("vault://"))
        .count()
}

#[tokio::test]
async fn test_content_search_returns_formatted_uris_scores_and_snippets_not_full_body() {
    let vault = TestVault::new();

    let filler = "background_padding ".repeat(60);
    fs::write(
        vault.path().join("LargeNote.md"),
        format!("Start sentinel_match_term end. {filler} TAIL_SHOULD_NOT_APPEAR"),
    )
    .unwrap();

    let index = SearchIndex::new(&vault.path()).unwrap();
    let params = ContentSearchParams {
        query: "sentinel_match_term".to_string(),
        limit: None,
    };

    let output = content_search(params, &index).await.unwrap();

    assert_eq!(count_result_entries(&output), 1);
    assert!(output.starts_with("1. vault://LargeNote.md (score: "));
    assert!(output.contains("   Snippet: "));
    assert!(output.contains("sentinel_match_term"));
    // Proves we return bounded snippets instead of dumping entire file contents
    assert!(!output.contains("TAIL_SHOULD_NOT_APPEAR"));
}

#[tokio::test]
async fn test_content_search_fuzzy_query_finds_typo_match() {
    let vault = TestVault::new();
    let index = SearchIndex::new(&vault.path()).unwrap();

    let params = ContentSearchParams {
        query: "Srever".to_string(), // Transposition typo for "Server"
        limit: None,
    };

    let output = content_search(params, &index).await.unwrap();

    assert!(output.contains("vault://Projects/Rust_Server.md"));
}

#[tokio::test]
async fn test_content_search_no_matches_returns_friendly_message() {
    let vault = TestVault::new();
    let index = SearchIndex::new(&vault.path()).unwrap();

    let params = ContentSearchParams {
        query: "xylophone_nonexistent_term".to_string(),
        limit: None,
    };

    let output = content_search(params, &index).await.unwrap();
    assert_eq!(output, "No matching notes found.");
}

#[tokio::test]
async fn test_content_search_rejects_empty_and_whitespace_queries() {
    let vault = TestVault::new();
    let index = SearchIndex::new(&vault.path()).unwrap();

    let empty_err = content_search(
        ContentSearchParams {
            query: "".to_string(),
            limit: None,
        },
        &index,
    )
    .await
    .expect_err("Empty query must error");
    assert_eq!(empty_err, "Search query cannot be empty.");

    let whitespace_err = content_search(
        ContentSearchParams {
            query: "   \n\t  ".to_string(),
            limit: None,
        },
        &index,
    )
    .await
    .expect_err("Whitespace-only query must error");
    assert_eq!(whitespace_err, "Search query cannot be empty.");
}

#[tokio::test]
async fn test_content_search_limit_default_custom_and_clamping() {
    let vault = TestVault::new();

    // Create 30 matching notes so we can test default (10), custom (3), min clamp (0 -> 1), and max clamp (100 -> 25)
    for i in 1..=30 {
        fs::write(
            vault.path().join(format!("Batch_{i:02}.md")),
            format!("cobalt_clamp_marker note number {i}"),
        )
        .unwrap();
    }

    let index = SearchIndex::new(&vault.path()).unwrap();

    // Default limit (None -> 10)
    let default_out = content_search(
        ContentSearchParams {
            query: "cobalt_clamp_marker".to_string(),
            limit: None,
        },
        &index,
    )
    .await
    .unwrap();
    assert_eq!(count_result_entries(&default_out), 10);

    // Custom limit within bounds (3)
    let custom_out = content_search(
        ContentSearchParams {
            query: "cobalt_clamp_marker".to_string(),
            limit: Some(3),
        },
        &index,
    )
    .await
    .unwrap();
    assert_eq!(count_result_entries(&custom_out), 3);

    // Lower-bound clamp (0 -> 1)
    let min_out = content_search(
        ContentSearchParams {
            query: "cobalt_clamp_marker".to_string(),
            limit: Some(0),
        },
        &index,
    )
    .await
    .unwrap();
    assert_eq!(count_result_entries(&min_out), 1);

    // Upper-bound clamp (100 -> 25)
    let max_out = content_search(
        ContentSearchParams {
            query: "cobalt_clamp_marker".to_string(),
            limit: Some(100),
        },
        &index,
    )
    .await
    .unwrap();
    assert_eq!(count_result_entries(&max_out), 25);
}

#[tokio::test]
async fn test_content_search_end_to_end_note_mutation_lifecycle() {
    let vault = TestVault::new();
    let index = SearchIndex::new(&vault.path()).unwrap();
    let uri = "vault://Projects/Lifecycle.md".to_string();

    // 1. Create via note tool + sync index
    create(
        CreateFileParams {
            uri: uri.clone(),
            content: "alpha_stage_token\nline_two_placeholder".to_string(),
        },
        &vault.path(),
    )
    .await
    .unwrap();
    index.upsert_file(&vault.path(), &uri).unwrap();

    let created_res = content_search(
        ContentSearchParams {
            query: "alpha_stage_token".to_string(),
            limit: None,
        },
        &index,
    )
    .await
    .unwrap();
    assert!(created_res.contains(&uri));

    // 2. Append via note tool + sync index
    append(
        AppendFileParams {
            uri: uri.clone(),
            new_content: "beta_appended_token".to_string(),
        },
        &vault.path(),
    )
    .await
    .unwrap();
    index.upsert_file(&vault.path(), &uri).unwrap();

    let appended_res = content_search(
        ContentSearchParams {
            query: "beta_appended_token".to_string(),
            limit: None,
        },
        &index,
    )
    .await
    .unwrap();
    assert!(appended_res.contains(&uri));

    // 3. Edit via note tool (replace line 1) + sync index
    edit(
        EditFileParams {
            uri: uri.clone(),
            start_line: 1,
            end_line: 1,
            new_content: "gamma_edited_token".to_string(),
        },
        &vault.path(),
    )
    .await
    .unwrap();
    index.upsert_file(&vault.path(), &uri).unwrap();

    // Replaced token must no longer match; new token must match
    let stale_res = content_search(
        ContentSearchParams {
            query: "alpha_stage_token".to_string(),
            limit: None,
        },
        &index,
    )
    .await
    .unwrap();
    assert_eq!(stale_res, "No matching notes found.");

    let edited_res = content_search(
        ContentSearchParams {
            query: "gamma_edited_token".to_string(),
            limit: None,
        },
        &index,
    )
    .await
    .unwrap();
    assert!(edited_res.contains(&uri));

    // 4. Delete via note tool + sync index
    delete(DeleteFileParams { uri: uri.clone() }, &vault.path())
        .await
        .unwrap();
    index.delete_uri(&uri).unwrap();

    let deleted_res = content_search(
        ContentSearchParams {
            query: "gamma_edited_token".to_string(),
            limit: None,
        },
        &index,
    )
    .await
    .unwrap();
    assert_eq!(deleted_res, "No matching notes found.");
}
