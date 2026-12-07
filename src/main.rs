use pentathlos::server;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let config = server::ServerResourceConfig::from_env();
    server::start(config).await?;

    Ok(())
}
