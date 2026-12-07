use rmcp::handler::server::wrapper::Parameters;
use rmcp::{RoleServer, ServerHandler, ServiceExt, tool, tool_router};
use std::path::PathBuf;
use std::sync::Arc;
use tokio::io::{stdin, stdout};

use rmcp::ErrorData;
use rmcp::model::{
    CallToolRequestParams, CallToolResponse, ListResourcesResult, ListToolsResult,
    PaginatedRequestParams, ReadResourceRequestParams, ReadResourceResponse, ReadResourceResult,
    Resource as MCPResource, ResourceContents, ResourcesCapability, ServerConfig,
};
use rmcp::service::RequestContext;

use crate::resources::vault::{ResourceError, ResourceManager};
use crate::services::SearchIndex;
use crate::tools;

/* Tools Implementation */
#[derive(Clone)]
struct Tools {
    vault_manager: Arc<ResourceManager>,
    search_index: Arc<SearchIndex>,
}

#[tool_router(server_handler)]
impl Tools {
    #[tool(description = "Echoes a message back to the user")]
    async fn echo(
        &self,
        Parameters(args): Parameters<tools::EchoParams>,
    ) -> Result<String, rmcp::ErrorData> {
        tools::run(args).await
    }

    #[tool(
        description = "Get a complete list of all available markdown file URIs in the Obsidian vault."
    )]
    async fn list_vault_files(
        &self,
        Parameters(args): Parameters<tools::ListFilesParams>,
    ) -> Result<String, rmcp::ErrorData> {
        // Map the internal String error to rmcp::ErrorData
        tools::list(args, self.vault_manager.vault_root())
            .await
            .map_err(|e| rmcp::ErrorData {
                code: rmcp::model::ErrorCode(-32602), // Invalid params / general error code
                message: e.into(),
                data: None,
            })
    }

    #[tool(
        description = "Read the contents of a single file from the vault. Provide the exact vault:// URI."
    )]
    async fn read_vault_file(
        &self,
        Parameters(args): Parameters<tools::ReadFileParams>,
    ) -> Result<String, rmcp::ErrorData> {
        tools::read_file(args, self.vault_manager.vault_root())
            .await
            .map_err(|e| rmcp::ErrorData {
                code: rmcp::model::ErrorCode(-32602),
                message: e.into(),
                data: None,
            })
    }

    #[tool(
        description = "Read the contents of multiple vault files simultaneously. Always prefer this over read_vault_file when you need to inspect more than one file."
    )]
    async fn read_multiple_vault_files(
        &self,
        Parameters(args): Parameters<tools::ReadFilesParams>,
    ) -> Result<String, rmcp::ErrorData> {
        tools::read_files(args, self.vault_manager.vault_root())
            .await
            .map_err(|e| rmcp::ErrorData {
                code: rmcp::model::ErrorCode(-32602),
                message: e.into(),
                data: None,
            })
    }

    #[tool(
        description = "Creates a new markdown file at the specified URI. Fails immediately if the file already exists. Parent directories are created automatically. URI must begin with vault://. CRITICAL: Do NOT include a `# Heading 1` title at the top of the content; Obsidian auto-generates the title from the filename."
    )]
    async fn create_vault_file(
        &self,
        Parameters(args): Parameters<tools::CreateFileParams>,
    ) -> Result<String, rmcp::ErrorData> {
        let uri = args.uri.clone();
        let result = tools::create(args, self.vault_manager.vault_root())
            .await
            .map_err(|e| rmcp::ErrorData {
                code: rmcp::model::ErrorCode(-32602),
                message: e.into(),
                data: None,
            })?;

        if let Err(e) = self
            .search_index
            .upsert_file(self.vault_manager.vault_root(), &uri)
        {
            eprintln!("Warning: failed to index created file {uri}: {e}");
        }

        Ok(result)
    }

    #[tool(
        description = "Deletes a markdown file at the specified URI. Fails immediately if the file at the provided URI does not exist. URI must begin with vault://"
    )]
    async fn delete_vault_file(
        &self,
        Parameters(args): Parameters<tools::DeleteFileParams>,
    ) -> Result<String, rmcp::ErrorData> {
        let uri = args.uri.clone();
        let result = tools::delete(args, self.vault_manager.vault_root())
            .await
            .map_err(|e| rmcp::ErrorData {
                code: rmcp::model::ErrorCode(-32602),
                message: e.into(),
                data: None,
            })?;

        if let Err(e) = self.search_index.delete_uri(&uri) {
            eprintln!("Warning: failed to remove deleted file {uri} from index: {e}");
        }

        Ok(result)
    }

    #[tool(
        description = "Appends the provided content to the markdown file at the specified URI. Always use the read tool to verify the exact contents of a file before and after making edits. Do not assume the file state based on previous tool calls or chat history. Fails immediately if the file at the provided URI does not exist. URI must begin with vault://"
    )]
    async fn append_vault_file(
        &self,
        Parameters(args): Parameters<tools::AppendFileParams>,
    ) -> Result<String, rmcp::ErrorData> {
        let uri = args.uri.clone();
        let result = tools::append(args, self.vault_manager.vault_root())
            .await
            .map_err(|e| rmcp::ErrorData {
                code: rmcp::model::ErrorCode(-32602),
                message: e.into(),
                data: None,
            })?;

        if let Err(e) = self
            .search_index
            .upsert_file(self.vault_manager.vault_root(), &uri)
        {
            eprintln!("Warning: failed to re-index appended file {uri}: {e}");
        }

        Ok(result)
    }

    #[tool(
        description = "Edits a vault file, replacing a specific range of lines with new content. Always use the read tool to verify the exact contents of a file before and after making edits. Do not assume the file state based on previous tool calls or chat history. Uses 1-based indexing for start_line and end_line. The number of inserted lines does not need to match the number of lines removed. Use this for targeted, granular edits instead of rewriting the entire file."
    )]
    async fn edit_vault_file(
        &self,
        Parameters(args): Parameters<tools::EditFileParams>,
    ) -> Result<String, rmcp::ErrorData> {
        let uri = args.uri.clone();
        let result = tools::edit(args, self.vault_manager.vault_root())
            .await
            .map_err(|e| rmcp::ErrorData {
                code: rmcp::model::ErrorCode(-32602),
                message: e.into(),
                data: None,
            })?;

        if let Err(e) = self
            .search_index
            .upsert_file(self.vault_manager.vault_root(), &uri)
        {
            eprintln!("Warning: failed to re-index edited file {uri}: {e}");
        }

        Ok(result)
    }

    #[tool(
        description = "Performs a fast, fuzzy full-text search across all note titles and contents in the Obsidian vault. Returns a ranked list of matching vault:// URIs with relevance scores and short matching snippets (not full file contents). Use read_vault_file or read_multiple_vault_files on the returned URIs when you need the full note text."
    )]
    async fn search_by_content(
        &self,
        Parameters(args): Parameters<tools::ContentSearchParams>,
    ) -> Result<String, rmcp::ErrorData> {
        tools::content_search(args, &self.search_index)
            .await
            .map_err(|e| rmcp::ErrorData {
                code: rmcp::model::ErrorCode(-32602),
                message: e.into(),
                data: None,
            })
    }

    #[tool(
        description = "Searches an Obsidian vault for notes matching a partial filename or regex pattern, and returns their full contents. You can optionally restrict the search to a specific sub-directory to narrow the results and save context space."
    )]
    async fn search_by_filename(
        &self,
        Parameters(args): Parameters<tools::FilenameSearchParams>,
    ) -> Result<String, rmcp::ErrorData> {
        tools::filename_search(args, self.vault_manager.vault_root())
            .await
            .map_err(|e| rmcp::ErrorData {
                code: rmcp::model::ErrorCode(-32602),
                message: e.into(),
                data: None,
            })
    }
}

/* Server/Resources Implementation */
#[derive(Clone)]
struct Server {
    vault_manager: Arc<ResourceManager>,
    tools: Tools,
}

impl ServerHandler for Server {
    fn get_info(&self) -> ServerConfig {
        // 1. Get the base configuration generated by the macro on MyTools
        // This automatically includes your tool capabilities!
        let mut info = ServerHandler::get_info(&self.tools);

        // 3. Explicitly tell the client we support Resources too!
        info.capabilities.resources = Some(ResourcesCapability::default());

        info
    }

    /* Tools */
    async fn list_tools(
        &self,
        req: Option<PaginatedRequestParams>,
        ctx: RequestContext<RoleServer>,
    ) -> Result<ListToolsResult, ErrorData> {
        // Forward the request to the macro-generated handler on MyTools
        ServerHandler::list_tools(&self.tools, req, ctx).await
    }

    async fn call_tool(
        &self,
        req: CallToolRequestParams,
        ctx: RequestContext<RoleServer>,
    ) -> Result<CallToolResponse, ErrorData> {
        // Forward the request to the macro-generated handler on MyTools
        ServerHandler::call_tool(&self.tools, req, ctx).await
    }

    /* Resources */

    /// Handles the `resources/list` MCP endpoint
    async fn list_resources(
        &self,
        _req: Option<PaginatedRequestParams>,
        _ctx: RequestContext<RoleServer>,
    ) -> Result<ListResourcesResult, ErrorData> {
        let custom_resources = self.vault_manager.list_resources();

        let mcp_resources = custom_resources
            .into_iter()
            .map(|r| {
                let mut res = MCPResource::new(r.uri, r.name);
                res.mime_type = r.mime_type;
                res.description = r.description;
                res
            })
            .collect();

        Ok(ListResourcesResult {
            resources: mcp_resources,
            ..Default::default()
        })
    }

    /// Handles the `resources/read` MCP endpoint
    async fn read_resource(
        &self,
        req: ReadResourceRequestParams,
        _ctx: RequestContext<RoleServer>,
    ) -> Result<ReadResourceResponse, ErrorData> {
        match self.vault_manager.read_resource(&req.uri) {
            Ok(content) => {
                let text_content = ResourceContents::text(content.uri, content.text);

                let result = ReadResourceResult::new(vec![text_content]);

                Ok(result.into())
            }
            Err(ResourceError::NotFound(uri)) => Err(ErrorData::invalid_params(
                format!("Resource not found: {}", uri),
                None,
            )),
            Err(e) => Err(ErrorData::internal_error(e.to_string(), None)),
        }
    }
}

// Configuration for the Obsidian Vault path, loaded from environment variables or testing defaults
pub struct ServerResourceConfig {
    vault_path: PathBuf,
}

impl ServerResourceConfig {
    /// Loads configuration from the environment for production use
    pub fn from_env() -> Self {
        dotenvy::dotenv().ok();
        let path_str = std::env::var("VAULT_PATH").unwrap_or_else(|_| "./vault".to_string());

        Self {
            vault_path: PathBuf::from(path_str),
        }
    }
}

// Function to start the server
pub async fn start(config: ServerResourceConfig) -> Result<(), Box<dyn std::error::Error>> {
    dotenvy::dotenv().ok();

    let transport = (stdin(), stdout());

    let vault_manager = Arc::new(ResourceManager::new(&config.vault_path)?);
    let search_index = Arc::new(SearchIndex::new(vault_manager.vault_root())?);

    let tools = Tools {
        vault_manager: vault_manager.clone(),
        search_index,
    };

    let service = Server {
        vault_manager,
        tools,
    };

    let server = service.serve(transport).await?;
    let _quit_reason = server.waiting().await?;

    Ok(())
}
