#![recursion_limit = "512"]

use anyhow::Result;
use clap::Parser;

use dashboard::Opts;
use dashboard::runtime::DashboardRuntime;

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<()> {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info")).init();
    let opts = Opts::parse();
    let mut runtime = DashboardRuntime::initialize(opts).await?;
    let server_result = runtime.wait().await;
    let shutdown_result = runtime.shutdown().await;
    server_result?;
    shutdown_result
}
