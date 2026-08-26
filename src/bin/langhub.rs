use std::path::PathBuf;
use std::process::ExitCode;

use anyhow::{bail, Context, Result};
use clap::{Parser, Subcommand};
use langhub::{
    comment_threads, display_ts, find_config_root, Comment, CommentOpts, DbSettings, Disposition,
    Store,
};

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
    /// Rewrite string ids into record links on existing rows.
    Migrate,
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
    Show {
        id: String,
    },
    Comment {
        id: String,
        #[arg(short, long)]
        message: String,
        #[arg(long, default_value = "maintainer")]
        author: String,
        #[arg(long)]
        parent: Option<String>,
        /// Path into the SLP (`delta.add_root.id=SAY`, `/notes`).
        #[arg(long)]
        path: Option<String>,
        /// Pin to this revision number (default: latest, or inherit from --parent).
        #[arg(long)]
        rev: Option<i64>,
    },
    Comments {
        id: String,
    },
    History {
        id: String,
    },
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

fn print_migrate(store: &Store) -> Result<()> {
    let report = store.migrate_links_blocking()?;
    println!("migrated record links");
    println!("{report}");
    for line in store.link_probe_blocking()? {
        println!("  {line}");
    }
    if !report.unresolved.is_empty() {
        anyhow::bail!("unresolved links remain");
    }
    Ok(())
}

fn print_comment_posted(c: &Comment) {
    let path = c.path.as_deref().unwrap_or("-");
    println!("comment {} on {}  rev:{}  {path}", c.id, c.slp_id, c.rev_n);
}

fn print_comment_threads(comments: Vec<Comment>) {
    for (root, replies) in comment_threads(comments) {
        print_comment(&root, 0);
        for r in replies {
            print_comment(&r, 1);
        }
    }
}

fn print_comment(c: &Comment, depth: usize) {
    let indent = "  ".repeat(depth);
    let path = c.path.as_deref().unwrap_or("-");
    let stale = if c.outdated { "  outdated" } else { "" };
    println!(
        "{indent}{}  rev:{}  {path}  {}  {}{stale}",
        c.id,
        c.rev_n,
        display_ts(&c.at),
        c.author
    );
    println!("{indent}  {}", c.body.replace('\n', " "));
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
            let store = require_store(&root)?;
            let report = store.migrate_links_blocking()?;
            println!("hub schema ready at {}", root.display());
            println!("{report}");
            Ok(ExitCode::SUCCESS)
        }
        Command::Migrate => {
            let store = require_store(&root)?;
            print_migrate(&store)?;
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
                        println!(
                            "gold: {}  ill-formed: {}",
                            snap.gold.len(),
                            snap.illformed.len()
                        );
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
                    path,
                    rev,
                } => {
                    let c = store.add_comment_blocking(
                        &id,
                        &author,
                        &message,
                        CommentOpts {
                            parent: parent.as_deref(),
                            path: path.as_deref(),
                            rev,
                        },
                    )?;
                    print_comment_posted(&c);
                    Ok(ExitCode::SUCCESS)
                }
                ProposalCmd::Comments { id } => {
                    print_comment_threads(store.comments_blocking(&id)?);
                    Ok(ExitCode::SUCCESS)
                }
                ProposalCmd::History { id } => {
                    for r in store.history_blocking(&id)? {
                        println!(
                            "rev {:<3}  {}  {:12}  {}  {}",
                            r.n,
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
