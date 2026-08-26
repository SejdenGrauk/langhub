use std::net::SocketAddr;
use std::path::PathBuf;
use std::process::ExitCode;

use anyhow::{Context, Result};
use clap::Parser;
use langhub::{find_config_root, DbSettings, Store};

#[derive(Parser)]
#[command(
    name = "langhub-web",
    version,
    about = "langhub HTTP API + static UI. Read is public; writes need an account."
)]
struct Cli {
    /// Directory with langhub.toml or .env.
    #[arg(long)]
    root: Option<PathBuf>,
    /// Listen address.
    #[arg(long, default_value = "127.0.0.1:3000")]
    bind: String,
    /// Built SPA directory (default: <root>/web/dist if it exists).
    #[arg(long)]
    web_dist: Option<PathBuf>,
}

#[tokio::main]
async fn main() -> ExitCode {
    match run().await {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("error: {e:#}");
            ExitCode::from(1)
        }
    }
}

async fn run() -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .init();

    let cli = Cli::parse();
    let root = find_config_root(cli.root.as_deref(), None)?;
    let bind = std::env::var("LANGHUB_WEB_BIND").unwrap_or(cli.bind);
    let settings = DbSettings::from_root(&root).ok_or_else(|| {
        anyhow::anyhow!(
            "no SurrealDB configured. Copy .env.example to .env and set LANGHUB_DB_URL / LANGHUB_DB_PASSWORD"
        )
    })?;
    let store = Store::open(&settings).await?;
    let dist = cli.web_dist.or_else(|| {
        let p = root.join("web").join("dist");
        p.is_dir().then_some(p)
    });
    let addr: SocketAddr = bind.parse().context("LANGHUB_WEB_BIND / --bind")?;
    println!("langhub-web listening on http://{addr}");
    if let Some(d) = &dist {
        println!("serving UI from {}", d.display());
    } else {
        println!("API only (no web/dist). In dev, run the Vite app in web/.");
    }
    langhub::http::serve(store, &bind, dist.as_deref()).await?;
    Ok(())
}
