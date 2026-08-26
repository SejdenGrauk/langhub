use std::path::PathBuf;
use std::process::ExitCode;

use anyhow::{bail, Context, Result};
use clap::{Parser, Subcommand};
use langhub::{display_ts, find_config_root, DbSettings, Disposition, Store};

#[derive(Parser)]
#[command(
    name = "langhub",
    version,
    about = "Generic language-proposal hub (SurrealDB). No prover."
)]
struct Cli {
    /// Directory with langhub.toml or .env.
    #[arg(long, global = true)]
    root: Option<PathBuf>,
    /// SurrealDB URL (overrides env / toml).
    #[arg(long, global = true)]
    db_url: Option<String>,
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Print connection settings (password omitted).
    Db,
    /// Connect and ensure tables exist.
    Init,
    Language {
        #[command(subcommand)]
        cmd: LanguageCmd,
    },
    Snapshot {
        #[command(subcommand)]
        cmd: SnapshotCmd,
    },
    Proposal {
        #[command(subcommand)]
        cmd: ProposalCmd,
    },
}

#[derive(Subcommand)]
enum LanguageCmd {
    List,
}

#[derive(Subcommand)]
enum SnapshotCmd {
    Get {
        language: String,
        #[arg(default_value = "main")]
        branch: String,
    },
}

#[derive(Subcommand)]
enum ProposalCmd {
    List,
    Show { id: String },
    Comment {
        id: String,
        #[arg(short, long)]
        message: String,
        #[arg(long, default_value = "maintainer")]
        author: String,
        #[arg(long)]
        parent: Option<String>,
    },
    Comments { id: String },
    History { id: String },
    Accept {
        id: String,
        #[arg(long, default_value = "maintainer")]
        author: String,
        #[arg(long, default_value = "")]
        note: String,
    },
    Reject {
        id: String,
        #[arg(long, default_value = "maintainer")]
        author: String,
        #[arg(long, default_value = "")]
        note: String,
    },
}

fn main() -> ExitCode {
    match run() {
        Ok(code) => code,
        Err(e) => {
            eprintln!("error: {e:#}");
            ExitCode::from(1)
        }
    }
}

fn require_store(root: &std::path::Path) -> Result<Store> {
    let settings = DbSettings::from_root(root).ok_or_else(|| {
        anyhow::anyhow!(
            "no SurrealDB configured. Copy .env.example to .env (or langhub.toml.example to langhub.toml) \
             and set LANGHUB_DB_URL / LANGHUB_DB_PASSWORD"
        )
    })?;
    Ok(Store::open_blocking(&settings)?)
}

fn run() -> Result<ExitCode> {
    let cli = Cli::parse();
    if let Some(url) = &cli.db_url {
        std::env::set_var("LANGHUB_DB_URL", url);
    }
    let root = find_config_root(cli.root.as_deref(), None)?;
    match cli.command {
        Command::Db => match DbSettings::from_root(&root) {
            Some(s) => {
                println!("url:        {}", s.url);
                println!("namespace:  {}", s.namespace);
                println!("database:   {}", s.database);
                println!("username:   {}", s.username);
                println!(
                    "password:   {}",
                    if s.password.is_some() {
                        "(set)"
                    } else {
                        "(missing)"
                    }
                );
                Ok(ExitCode::SUCCESS)
            }
            None => {
                println!("not configured. See .env.example / langhub.toml.example");
                Ok(ExitCode::from(2))
            }
        },
        Command::Init => {
            let _ = require_store(&root)?;
            println!("hub schema ready at {}", root.display());
            Ok(ExitCode::SUCCESS)
        }
        Command::Language { cmd } => match cmd {
            LanguageCmd::List => {
                let store = require_store(&root)?;
                for lang in store.list_languages_blocking()? {
                    println!("{}  {}  {}", lang.id, lang.name, lang.description);
                }
                Ok(ExitCode::SUCCESS)
            }
        },
        Command::Snapshot { cmd } => match cmd {
            SnapshotCmd::Get { language, branch } => {
                let store = require_store(&root)?;
                match store.get_snapshot_blocking(&language, &branch, None)? {
                    Some(snap) => {
                        println!("{}/{} {}", snap.language, snap.branch, snap.version);
                        println!("gold: {}  ill-formed: {}", snap.gold.len(), snap.illformed.len());
                    }
                    None => bail!("no snapshot {language}/{branch}"),
                }
                Ok(ExitCode::SUCCESS)
            }
        },
        Command::Proposal { cmd } => {
            let store = require_store(&root)?;
            match cmd {
                ProposalCmd::List => {
                    if let Ok(Some(v)) = store.language_blocking() {
                        println!("language {v}");
                    }
                    for p in store.list_blocking()? {
                        println!(
                            "{}  {:12}  {:12}  {}  {}  [{}]",
                            p.meta.id,
                            p.meta.disposition,
                            p.meta.change,
                            p.meta.language,
                            p.meta.title,
                            p.delta.summary()
                        );
                    }
                    Ok(ExitCode::SUCCESS)
                }
                ProposalCmd::Show { id } => {
                    let p = store
                        .get_blocking(&id)?
                        .with_context(|| format!("no proposal {id}"))?;
                    println!("id:           {}", p.meta.id);
                    println!("title:        {}", p.meta.title);
                    println!("type:         {}", p.meta.kind);
                    println!("disposition:  {}", p.meta.disposition);
                    println!("language:     {}", p.meta.language);
                    println!("change:       {}", p.meta.change);
                    println!("delta:        {}", p.delta.summary());
                    println!("owns:         {}", p.meta.owns.join(", "));
                    if !p.notes.trim().is_empty() {
                        println!("--- notes ---");
                        println!("{}", p.notes.trim());
                    }
                    Ok(ExitCode::SUCCESS)
                }
                ProposalCmd::Comment {
                    id,
                    message,
                    author,
                    parent,
                } => {
                    store.add_comment_blocking(&id, &author, &message, parent.as_deref())?;
                    println!("commented on {id}");
                    Ok(ExitCode::SUCCESS)
                }
                ProposalCmd::Comments { id } => {
                    for c in store.comments_blocking(&id)? {
                        println!(
                            "{}  {}  {}",
                            display_ts(&c.at),
                            c.author,
                            c.body.replace('\n', " ")
                        );
                    }
                    Ok(ExitCode::SUCCESS)
                }
                ProposalCmd::History { id } => {
                    for r in store.history_blocking(&id)? {
                        println!(
                            "{}  {:12}  {}  {}",
                            display_ts(&r.at),
                            r.kind,
                            r.author,
                            r.note
                        );
                    }
                    for e in store.events_blocking(&id)? {
                        println!(
                            "{}  event:{:8}  ok={:?}  {}",
                            display_ts(&e.at),
                            e.kind,
                            e.ok,
                            e.detail
                        );
                    }
                    Ok(ExitCode::SUCCESS)
                }
                ProposalCmd::Accept { id, author, note } => {
                    store.set_disposition_blocking(&id, Disposition::Accepted, &author, &note)?;
                    println!("{id} disposition → accepted");
                    Ok(ExitCode::SUCCESS)
                }
                ProposalCmd::Reject { id, author, note } => {
                    store.set_disposition_blocking(&id, Disposition::Rejected, &author, &note)?;
                    println!("{id} disposition → rejected");
                    Ok(ExitCode::SUCCESS)
                }
            }
        }
    }
}
