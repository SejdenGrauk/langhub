//! SurrealDB-backed proposals, snapshots, and discussion.

use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use surrealdb::engine::any::{self, Any};
use surrealdb::opt::auth::{Database, Namespace, Root};
use surrealdb::Surreal;

use crate::discussion::{self, Comment, CommentOpts, Event, Revision};
use crate::hub::{BranchInfo, LanguageInfo, Snapshot};
use crate::pointer;
use crate::rt::block_on;
use crate::schema;
use crate::user::{self, User, UserRow};
use crate::{ChangeClass, Delta, Disposition, LanguageVersion, Meta, Proposal, ProposalError};
use serde::de::DeserializeOwned;

fn decode_rows<T: DeserializeOwned>(rows: Vec<serde_json::Value>) -> Result<Vec<T>, ProposalError> {
    rows.into_iter()
        .map(|v| {
            serde_json::from_value(v).map_err(|e| ProposalError::Message(format!("decode: {e}")))
        })
        .collect()
}

const DEFAULT_NS: &str = "langhub";
const DEFAULT_DB: &str = "hub";
const DEFAULT_USER: &str = "root";

#[derive(Debug, Clone)]
pub struct DbSettings {
    pub url: String,
    pub namespace: String,
    pub database: String,
    pub username: String,
    pub password: Option<String>,
}

impl DbSettings {
    pub fn is_remote(&self) -> bool {
        let u = self.url.to_ascii_lowercase();
        u.starts_with("ws://")
            || u.starts_with("wss://")
            || u.starts_with("http://")
            || u.starts_with("https://")
    }

    /// From env (including `.env`), then `langhub.toml` / `sej.toml`. Missing url → `None`.
    pub fn from_root(root: &Path) -> Option<Self> {
        load_dotenv(root);
        let file = read_toml_db(root).unwrap_or_default();
        let url = env_first(&["LANGHUB_DB_URL", "SEJ_DB_URL"])
            .or(file.url)
            .filter(|s| !s.trim().is_empty())?;
        Some(Self {
            url,
            namespace: env_first(&["LANGHUB_DB_NS", "SEJ_DB_NS"])
                .or(file.namespace)
                .unwrap_or_else(|| DEFAULT_NS.into()),
            database: env_first(&["LANGHUB_DB_NAME", "SEJ_DB_NAME"])
                .or(file.database)
                .unwrap_or_else(|| DEFAULT_DB.into()),
            username: env_first(&["LANGHUB_DB_USER", "SEJ_DB_USER"])
                .or(file.username)
                .unwrap_or_else(|| DEFAULT_USER.into()),
            password: env_first(&[
                "LANGHUB_DB_PASSWORD",
                "LANGHUB_DB_PASS",
                "SEJ_DB_PASSWORD",
                "SEJ_DB_PASS",
            ])
            .or(file.password),
        })
    }

    pub fn memory() -> Self {
        Self {
            url: "memory".into(),
            namespace: DEFAULT_NS.into(),
            database: DEFAULT_DB.into(),
            username: DEFAULT_USER.into(),
            password: None,
        }
    }
}

#[derive(Default, Deserialize)]
struct FileRoot {
    #[serde(default)]
    db: FileDb,
}

#[derive(Default, Deserialize)]
struct FileDb {
    url: Option<String>,
    namespace: Option<String>,
    database: Option<String>,
    username: Option<String>,
    password: Option<String>,
}

fn env(key: &str) -> Option<String> {
    std::env::var(key).ok().filter(|s| !s.is_empty())
}

fn env_first(keys: &[&str]) -> Option<String> {
    keys.iter().find_map(|k| env(k))
}

/// Load `<root>/.env` then `./.env`. Existing process env is not overwritten.
pub fn load_dotenv(root: &Path) {
    let _ = dotenvy::from_path(root.join(".env"));
    let _ = dotenvy::dotenv();
}

fn read_toml_db(root: &Path) -> Option<FileDb> {
    for name in ["langhub.toml", "sej.toml"] {
        let path = root.join(name);
        if let Ok(text) = fs::read_to_string(&path) {
            if let Ok(f) = toml::from_str::<FileRoot>(&text) {
                return Some(f.db);
            }
        }
    }
    None
}

/// Walk up from `from` (or cwd) looking for `langhub.toml` or `.env`.
pub fn find_config_root(
    explicit: Option<&Path>,
    from: Option<&Path>,
) -> Result<PathBuf, ProposalError> {
    if let Some(p) = explicit {
        return Ok(p.to_path_buf());
    }
    if let Ok(env) = std::env::var("LANGHUB_ROOT") {
        return Ok(PathBuf::from(env));
    }
    let start = match from {
        Some(p) => p.to_path_buf(),
        None => std::env::current_dir().map_err(|source| ProposalError::Io {
            path: PathBuf::from("."),
            source,
        })?,
    };
    let mut dir = start.clone();
    loop {
        if dir.join("langhub.toml").is_file() || dir.join(".env").is_file() {
            return Ok(dir);
        }
        if !dir.pop() {
            break;
        }
    }
    Ok(start)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct SlpDoc {
    #[serde(default)]
    slp_id: String,
    title: String,
    kind: String,
    author: String,
    created: String,
    #[serde(default)]
    disposition: Disposition,
    #[serde(default)]
    requires: Vec<String>,
    #[serde(default)]
    supersedes: Vec<String>,
    #[serde(default)]
    owns: Vec<String>,
    #[serde(default)]
    language: String,
    #[serde(default)]
    change: ChangeClass,
    #[serde(default)]
    delta: Delta,
    #[serde(default)]
    notes: String,
}

impl SlpDoc {
    fn from_proposal(p: &Proposal) -> Self {
        Self {
            slp_id: p.meta.id.clone(),
            title: p.meta.title.clone(),
            kind: p.meta.kind.clone(),
            author: p.meta.author.clone(),
            created: p.meta.created.clone(),
            disposition: p.meta.disposition,
            requires: p.meta.requires.clone(),
            supersedes: p.meta.supersedes.clone(),
            owns: p.meta.owns.clone(),
            language: p.meta.language.clone(),
            change: p.meta.change,
            delta: p.delta.clone(),
            notes: p.notes.clone(),
        }
    }

    fn into_proposal(self) -> Proposal {
        let id = self.slp_id;
        Proposal {
            meta: Meta {
                id,
                title: self.title,
                kind: self.kind,
                author: self.author,
                created: self.created,
                disposition: self.disposition,
                discussion: None,
                requires: self.requires,
                supersedes: self.supersedes,
                owns: self.owns,
                language: self.language,
                change: self.change,
            },
            delta: self.delta,
            notes: self.notes,
        }
    }
}

async fn signin_remote(db: &Surreal<Any>, settings: &DbSettings) -> Result<(), ProposalError> {
    let password = settings.password.clone().ok_or_else(|| {
        ProposalError::Message(
            "remote SurrealDB requires a password (LANGHUB_DB_PASSWORD / SEJ_DB_PASSWORD)".into(),
        )
    })?;
    let database = Database {
        namespace: settings.namespace.clone(),
        database: settings.database.clone(),
        username: settings.username.clone(),
        password: password.clone(),
    };
    if db.signin(database).await.is_ok() {
        return Ok(());
    }
    let namespace = Namespace {
        namespace: settings.namespace.clone(),
        username: settings.username.clone(),
        password: password.clone(),
    };
    if db.signin(namespace).await.is_ok() {
        return Ok(());
    }
    db.signin(Root {
        username: settings.username.clone(),
        password,
    })
    .await
    .map(|_| ())
    .map_err(ProposalError::from_db)
}

/// Counts after rewriting string ids into record links.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LinkReport {
    pub slp: usize,
    pub revision: usize,
    pub comment: usize,
    pub comment_pinned: usize,
    pub event: usize,
    pub branch: usize,
    pub snapshot: usize,
    pub unresolved: Vec<String>,
}

impl std::fmt::Display for LinkReport {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "slp {}  revision {}  comment {} (pinned {})  event {}  branch {}  snapshot {}",
            self.slp,
            self.revision,
            self.comment,
            self.comment_pinned,
            self.event,
            self.branch,
            self.snapshot
        )?;
        for u in &self.unresolved {
            write!(f, "\n  unresolved: {u}")?;
        }
        Ok(())
    }
}

pub struct Store {
    db: Surreal<Any>,
}

impl Store {
    pub async fn open(settings: &DbSettings) -> Result<Self, ProposalError> {
        let db = any::connect(settings.url.as_str())
            .await
            .map_err(ProposalError::from_db)?;
        if settings.is_remote() {
            signin_remote(&db, settings).await?;
        }
        db.use_ns(&settings.namespace)
            .use_db(&settings.database)
            .await
            .map_err(ProposalError::from_db)?;
        let store = Self { db };
        store.init_schema().await?;
        Ok(store)
    }

    async fn init_schema(&self) -> Result<(), ProposalError> {
        self.db
            .query(schema::INIT)
            .await
            .map_err(ProposalError::from_db)?;
        self.migrate_links().await?;
        Ok(())
    }

    /// Rewrite every table's foreign keys as record links and pin
    /// pre-versioning comments onto a numbered revision.
    pub async fn migrate_links(&self) -> Result<LinkReport, ProposalError> {
        self.db
            .query(schema::RELINK)
            .await
            .map_err(ProposalError::from_db)?;
        self.relink_snapshots().await?;
        self.number_revisions().await?;
        let comment_pinned = self.pin_comments_to_revisions().await?;
        self.ensure_language_rows().await?;
        let mut report = self.link_counts().await?;
        report.comment_pinned = comment_pinned;
        report.unresolved = self.unresolved_links().await?;
        Ok(report)
    }

    pub fn migrate_links_blocking(&self) -> Result<LinkReport, ProposalError> {
        block_on(self.migrate_links())
    }

    async fn query_rows(&self, sql: &str) -> Result<Vec<serde_json::Value>, ProposalError> {
        let mut resp = self.db.query(sql).await.map_err(ProposalError::from_db)?;
        resp.take(0).map_err(ProposalError::from_db)
    }

    async fn count_table(&self, table: &str) -> Result<usize, ProposalError> {
        let sql = format!("SELECT count() FROM {table} GROUP ALL");
        let rows = self.query_rows(&sql).await?;
        Ok(rows
            .first()
            .and_then(|r| r.get("count").or_else(|| r.get("count()")))
            .and_then(|v| v.as_u64().or_else(|| v.as_i64().map(|n| n as u64)))
            .unwrap_or(0) as usize)
    }

    async fn link_counts(&self) -> Result<LinkReport, ProposalError> {
        Ok(LinkReport {
            slp: self.count_table("slp").await?,
            revision: self.count_table("revision").await?,
            comment: self.count_table("comment").await?,
            comment_pinned: 0,
            event: self.count_table("event").await?,
            branch: self.count_table("branch").await?,
            snapshot: self.count_table("snapshot").await?,
            unresolved: Vec::new(),
        })
    }

    async fn relink_snapshots(&self) -> Result<(), ProposalError> {
        let rows = self
            .query_rows("SELECT meta::id(id) AS id, language, branch FROM snapshot")
            .await?;
        for row in rows {
            let id = discussion::record_key(row.get("id").unwrap_or(&serde_json::Value::Null))
                .unwrap_or_default();
            let language =
                discussion::record_key(row.get("language").unwrap_or(&serde_json::Value::Null))
                    .unwrap_or_default();
            let branch =
                discussion::record_key(row.get("branch").unwrap_or(&serde_json::Value::Null))
                    .unwrap_or_default();
            if id.is_empty() || language.is_empty() || branch.is_empty() {
                continue;
            }
            let branch_id = format!("{language}:{branch}");
            self.db
                .query(
                    r#"
                    UPDATE type::record('snapshot', $id) SET
                        language_ref = type::record('language', $language),
                        branch_ref = type::record('branch', $branch_id)
                    "#,
                )
                .bind(("id", id))
                .bind(("language", language))
                .bind(("branch_id", branch_id))
                .await
                .map_err(ProposalError::from_db)?;
        }
        Ok(())
    }

    async fn number_revisions(&self) -> Result<(), ProposalError> {
        let rows = self
            .query_rows(
                "SELECT meta::id(id) AS id, slp_id, meta::id(slp) AS slp_link, n, at FROM revision ORDER BY at ASC",
            )
            .await?;
        let mut by_slp: std::collections::BTreeMap<String, Vec<(String, i64)>> =
            std::collections::BTreeMap::new();
        for row in rows {
            let id = discussion::record_key(row.get("id").unwrap_or(&serde_json::Value::Null))
                .unwrap_or_default();
            if id.is_empty() {
                continue;
            }
            let slp_id = row
                .get("slp_id")
                .and_then(|v| v.as_str())
                .filter(|s| !s.is_empty())
                .map(str::to_string)
                .or_else(|| {
                    discussion::record_key(row.get("slp_link").unwrap_or(&serde_json::Value::Null))
                })
                .unwrap_or_default();
            let n = row.get("n").and_then(|v| v.as_i64()).unwrap_or(0);
            by_slp.entry(slp_id).or_default().push((id, n));
        }
        for revs in by_slp.values() {
            let mut next = revs
                .iter()
                .map(|(_, n)| *n)
                .filter(|n| *n > 0)
                .max()
                .unwrap_or(0);
            for (id, n) in revs {
                if *n > 0 {
                    continue;
                }
                next += 1;
                self.db
                    .query("UPDATE type::record('revision', $id) SET n = $n")
                    .bind(("id", id.clone()))
                    .bind(("n", next))
                    .await
                    .map_err(ProposalError::from_db)?;
            }
        }
        Ok(())
    }

    async fn pin_comments_to_revisions(&self) -> Result<usize, ProposalError> {
        let rows = self
            .query_rows(
                r#"
                SELECT
                    meta::id(id) AS id,
                    slp_id,
                    revision_id,
                    rev_n,
                    at
                FROM comment
                "#,
            )
            .await?;
        let mut pinned = 0usize;
        for row in rows {
            let id = discussion::record_key(row.get("id").unwrap_or(&serde_json::Value::Null))
                .unwrap_or_default();
            let slp_id = row
                .get("slp_id")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            let has_rev = row
                .get("revision_id")
                .and_then(|v| discussion::record_key(v))
                .filter(|s| !s.is_empty())
                .is_some()
                && row.get("rev_n").and_then(|v| v.as_i64()).unwrap_or(0) > 0;
            if id.is_empty() || slp_id.is_empty() || has_rev {
                continue;
            }
            let hist = self.history(&slp_id).await?;
            if hist.is_empty() {
                continue;
            }
            let at = display_ts(row.get("at").unwrap_or(&serde_json::Value::Null));
            let rev = hist
                .iter()
                .rev()
                .find(|r| display_ts(&r.at) <= at)
                .unwrap_or(&hist[0]);
            self.db
                .query(
                    r#"
                    UPDATE type::record('comment', $id) SET
                        revision = type::record('revision', $rev_id),
                        revision_id = $rev_id,
                        rev_n = $rev_n
                    "#,
                )
                .bind(("id", id))
                .bind(("rev_id", rev.id.clone()))
                .bind(("rev_n", rev.n))
                .await
                .map_err(ProposalError::from_db)?;
            pinned += 1;
        }
        Ok(pinned)
    }

    async fn ensure_language_rows(&self) -> Result<(), ProposalError> {
        let mut ids = std::collections::BTreeSet::new();
        for p in self.list().await? {
            if !p.meta.language.is_empty() {
                ids.insert(p.meta.language);
            }
        }
        let snaps = self.query_rows("SELECT language FROM snapshot").await?;
        for row in snaps {
            if let Some(lang) =
                discussion::record_key(row.get("language").unwrap_or(&serde_json::Value::Null))
            {
                if !lang.is_empty() {
                    ids.insert(lang);
                }
            }
        }
        let existing: std::collections::HashSet<String> = self
            .list_languages()
            .await?
            .into_iter()
            .map(|l| l.id)
            .collect();
        for id in ids {
            if existing.contains(&id) {
                continue;
            }
            self.upsert_language(&LanguageInfo {
                id: id.clone(),
                name: id,
                description: String::new(),
            })
            .await?;
        }
        Ok(())
    }

    async fn unresolved_links(&self) -> Result<Vec<String>, ProposalError> {
        let mut out = Vec::new();
        for row in self
            .query_rows("SELECT meta::id(id) AS id, slp_id, slp FROM comment")
            .await?
        {
            let id = discussion::record_key(row.get("id").unwrap_or(&serde_json::Value::Null))
                .unwrap_or_default();
            let slp = discussion::record_key(row.get("slp").unwrap_or(&serde_json::Value::Null))
                .or_else(|| {
                    row.get("slp_id")
                        .and_then(|v| v.as_str())
                        .map(str::to_string)
                })
                .unwrap_or_default();
            if slp.is_empty() {
                out.push(format!("comment {id}: no slp link"));
            }
        }
        for row in self
            .query_rows("SELECT meta::id(id) AS id, slp_id, slp, n FROM revision")
            .await?
        {
            let id = discussion::record_key(row.get("id").unwrap_or(&serde_json::Value::Null))
                .unwrap_or_default();
            let slp = discussion::record_key(row.get("slp").unwrap_or(&serde_json::Value::Null))
                .or_else(|| {
                    row.get("slp_id")
                        .and_then(|v| v.as_str())
                        .map(str::to_string)
                })
                .unwrap_or_default();
            let n = row.get("n").and_then(|v| v.as_i64()).unwrap_or(0);
            if slp.is_empty() {
                out.push(format!("revision {id}: no slp link"));
            }
            if n <= 0 {
                out.push(format!("revision {id}: no n"));
            }
        }
        Ok(out)
    }

    pub async fn open_memory() -> Result<Self, ProposalError> {
        Self::open(&DbSettings::memory()).await
    }

    pub fn open_blocking(settings: &DbSettings) -> Result<Self, ProposalError> {
        block_on(Self::open(settings))
    }

    pub async fn list(&self) -> Result<Vec<Proposal>, ProposalError> {
        let mut resp = self
            .db
            .query("SELECT *, meta::id(id) AS slp_id FROM slp ORDER BY slp_id ASC")
            .await
            .map_err(ProposalError::from_db)?;
        let rows: Vec<serde_json::Value> = resp.take(0).map_err(ProposalError::from_db)?;
        Ok(decode_rows::<SlpDoc>(rows)?
            .into_iter()
            .map(SlpDoc::into_proposal)
            .collect())
    }

    pub fn list_blocking(&self) -> Result<Vec<Proposal>, ProposalError> {
        block_on(self.list())
    }

    pub fn get_blocking(&self, id: &str) -> Result<Option<Proposal>, ProposalError> {
        block_on(self.get(id))
    }

    pub fn comments_blocking(&self, id: &str) -> Result<Vec<Comment>, ProposalError> {
        block_on(self.comments(id))
    }

    pub fn history_blocking(&self, id: &str) -> Result<Vec<Revision>, ProposalError> {
        block_on(self.history(id))
    }

    pub fn events_blocking(&self, id: &str) -> Result<Vec<Event>, ProposalError> {
        block_on(self.events(id))
    }

    pub fn add_comment_blocking(
        &self,
        slp_id: &str,
        author: &str,
        body: &str,
        opts: CommentOpts<'_>,
    ) -> Result<Comment, ProposalError> {
        block_on(self.add_comment(slp_id, author, body, opts))
    }

    pub fn set_disposition_blocking(
        &self,
        id: &str,
        disposition: Disposition,
        author: &str,
        note: &str,
    ) -> Result<Proposal, ProposalError> {
        block_on(self.set_disposition(id, disposition, author, note))
    }

    pub async fn get(&self, id: &str) -> Result<Option<Proposal>, ProposalError> {
        let mut resp = self
            .db
            .query("SELECT *, meta::id(id) AS slp_id FROM type::record('slp', $id)")
            .bind(("id", id.to_string()))
            .await
            .map_err(ProposalError::from_db)?;
        let rows: Vec<serde_json::Value> = resp.take(0).map_err(ProposalError::from_db)?;
        Ok(decode_rows::<SlpDoc>(rows)?
            .into_iter()
            .next()
            .map(SlpDoc::into_proposal))
    }

    pub async fn count(&self) -> Result<usize, ProposalError> {
        Ok(self.list().await?.len())
    }

    pub async fn upsert(
        &self,
        p: &Proposal,
        author: &str,
        kind: &str,
        note: &str,
    ) -> Result<(), ProposalError> {
        let doc = SlpDoc::from_proposal(p);
        let snapshot = serde_json::to_value(&doc).unwrap_or(serde_json::Value::Null);
        self.db
            .query(
                r#"
                UPSERT type::record('slp', $id) CONTENT {
                    title: $title,
                    kind: $kind_field,
                    author: $author,
                    created: $created,
                    disposition: $disposition,
                    requires: $requires,
                    requires_ref: array::map($requires, |$x| type::record('slp', $x)),
                    supersedes: $supersedes,
                    supersedes_ref: array::map($supersedes, |$x| type::record('slp', $x)),
                    owns: $owns,
                    language: $language,
                    language_ref: type::record('language', $language),
                    change: $change,
                    delta: $delta,
                    notes: $notes
                };
                "#,
            )
            .bind(("id", p.meta.id.clone()))
            .bind(("title", doc.title.clone()))
            .bind(("kind_field", doc.kind.clone()))
            .bind(("author", doc.author.clone()))
            .bind(("created", doc.created.clone()))
            .bind(("disposition", doc.disposition.as_str()))
            .bind(("requires", doc.requires.clone()))
            .bind(("supersedes", doc.supersedes.clone()))
            .bind(("owns", doc.owns.clone()))
            .bind(("language", doc.language.clone()))
            .bind(("change", doc.change.as_str()))
            .bind((
                "delta",
                serde_json::to_value(&doc.delta).unwrap_or_default(),
            ))
            .bind(("notes", doc.notes.clone()))
            .await
            .map_err(ProposalError::from_db)?;

        let n = self.next_rev_n(&p.meta.id).await?;
        self.db
            .query(
                r#"
                CREATE revision SET
                    slp = type::record('slp', $id),
                    slp_id = $id,
                    n = $n,
                    kind = $rev_kind,
                    author = $rev_author,
                    note = $note,
                    at = time::now(),
                    snapshot = $snapshot
                "#,
            )
            .bind(("id", p.meta.id.clone()))
            .bind(("n", n))
            .bind(("rev_kind", kind.to_string()))
            .bind(("rev_author", author.to_string()))
            .bind(("note", note.to_string()))
            .bind(("snapshot", snapshot))
            .await
            .map_err(ProposalError::from_db)?;
        Ok(())
    }

    async fn next_rev_n(&self, slp_id: &str) -> Result<i64, ProposalError> {
        let hist = self.history(slp_id).await?;
        Ok(hist.iter().map(|r| r.n).max().unwrap_or(0) + 1)
    }

    pub async fn set_disposition(
        &self,
        id: &str,
        disposition: Disposition,
        author: &str,
        note: &str,
    ) -> Result<Proposal, ProposalError> {
        let mut p = self
            .get(id)
            .await?
            .ok_or_else(|| ProposalError::Message(format!("no proposal {id}")))?;
        p.meta.disposition = disposition;
        self.upsert(&p, author, "disposition", note).await?;
        self.log_event(
            id,
            "disposition",
            None,
            serde_json::json!({ "to": disposition.as_str(), "note": note }),
        )
        .await?;
        Ok(p)
    }

    pub async fn add_comment(
        &self,
        slp_id: &str,
        author: &str,
        body: &str,
        opts: CommentOpts<'_>,
    ) -> Result<Comment, ProposalError> {
        if body.trim().is_empty() {
            return Err(ProposalError::Message("comment body is empty".into()));
        }
        let proposal = self
            .get(slp_id)
            .await?
            .ok_or_else(|| ProposalError::Message(format!("no proposal {slp_id}")))?;

        let mut parent_id = opts.parent.map(str::to_string);
        let mut path = opts.path.map(str::to_string);
        let mut rev_n = opts.rev;
        let mut inherited_quote: Option<String> = None;

        if let Some(pid) = parent_id.clone() {
            let parent = self
                .comment_by_id(&pid)
                .await?
                .ok_or_else(|| ProposalError::Message(format!("no comment {pid}")))?;
            if parent.slp_id != slp_id {
                return Err(ProposalError::Message(format!(
                    "comment {pid} is not on {slp_id}"
                )));
            }
            if path.is_none() {
                path = parent.path.clone();
                inherited_quote = parent.quote.clone();
            }
            if rev_n.is_none() {
                rev_n = Some(parent.rev_n);
            }
            parent_id = Some(parent.id);
        }

        let hist = self.history(slp_id).await?;
        if hist.is_empty() {
            return Err(ProposalError::Message(format!("{slp_id} has no revisions")));
        }
        let revision = match rev_n {
            Some(n) => hist
                .iter()
                .find(|r| r.n == n)
                .ok_or_else(|| ProposalError::Message(format!("no revision {n} on {slp_id}")))?,
            None => hist.last().unwrap(),
        };
        let revision_id = revision.id.clone();
        let rev_n = revision.n;

        let mut quote = inherited_quote;
        let stored_path = match path.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            Some(raw) => {
                let canon = pointer::canonicalize(raw);
                if quote.is_none() {
                    let found = pointer::resolve(&revision.snapshot, &canon).ok_or_else(|| {
                        ProposalError::Message(format!(
                            "path `{raw}` not found on {slp_id} rev {rev_n}"
                        ))
                    })?;
                    quote = Some(pointer::quote_value(found));
                }
                Some(canon)
            }
            None => None,
        };

        let mut resp = if let Some(pid) = parent_id.as_deref() {
            self.db
                .query(
                    r#"
                    CREATE comment SET
                        slp = type::record('slp', $slp_id),
                        slp_id = $slp_id,
                        revision = type::record('revision', $rev_id),
                        revision_id = $rev_id,
                        parent = $parent,
                        parent_ref = type::record('comment', $parent),
                        rev_n = $rev_n,
                        path = $path,
                        quote = $quote,
                        author = $author,
                        body = $body,
                        at = time::now()
                    "#,
                )
                .bind(("slp_id", slp_id.to_string()))
                .bind(("rev_id", revision_id.clone()))
                .bind(("parent", pid.to_string()))
                .bind(("rev_n", rev_n))
                .bind(("path", stored_path.clone()))
                .bind(("quote", quote.clone()))
                .bind(("author", author.to_string()))
                .bind(("body", body.to_string()))
                .await
                .map_err(ProposalError::from_db)?
        } else {
            self.db
                .query(
                    r#"
                    CREATE comment SET
                        slp = type::record('slp', $slp_id),
                        slp_id = $slp_id,
                        revision = type::record('revision', $rev_id),
                        revision_id = $rev_id,
                        parent = NONE,
                        rev_n = $rev_n,
                        path = $path,
                        quote = $quote,
                        author = $author,
                        body = $body,
                        at = time::now()
                    "#,
                )
                .bind(("slp_id", slp_id.to_string()))
                .bind(("rev_id", revision_id.clone()))
                .bind(("rev_n", rev_n))
                .bind(("path", stored_path.clone()))
                .bind(("quote", quote.clone()))
                .bind(("author", author.to_string()))
                .bind(("body", body.to_string()))
                .await
                .map_err(ProposalError::from_db)?
        };
        let rows: Vec<serde_json::Value> = resp.take(0).map_err(ProposalError::from_db)?;
        let mut created: Comment = decode_rows(rows)?
            .into_iter()
            .next()
            .ok_or_else(|| ProposalError::Message("create comment returned no row".into()))?;
        let current = serde_json::to_value(SlpDoc::from_proposal(&proposal)).unwrap_or_default();
        discussion::mark_outdated(std::slice::from_mut(&mut created), &current);

        self.log_event(
            slp_id,
            "comment",
            None,
            serde_json::json!({
                "author": author,
                "comment": created.id,
                "path": stored_path,
                "rev": rev_n,
            }),
        )
        .await?;
        Ok(created)
    }

    pub async fn comment_by_id(&self, id: &str) -> Result<Option<Comment>, ProposalError> {
        let key = discussion::record_key(&serde_json::Value::String(id.to_string()))
            .unwrap_or_else(|| id.to_string());
        let mut resp = self
            .db
            .query(
                r#"
                SELECT
                    meta::id(id) AS id,
                    slp_id,
                    revision_id,
                    rev_n,
                    parent,
                    path,
                    quote,
                    author,
                    body,
                    at
                FROM type::record('comment', $id)
                "#,
            )
            .bind(("id", key))
            .await
            .map_err(ProposalError::from_db)?;
        let rows: Vec<serde_json::Value> = resp.take(0).map_err(ProposalError::from_db)?;
        Ok(decode_rows(rows)?.into_iter().next())
    }

    pub async fn comments(&self, slp_id: &str) -> Result<Vec<Comment>, ProposalError> {
        let mut resp = self
            .db
            .query(
                r#"
                SELECT
                    meta::id(id) AS id,
                    slp_id,
                    revision_id,
                    rev_n,
                    parent,
                    path,
                    quote,
                    author,
                    body,
                    at
                FROM comment
                WHERE slp = type::record('slp', $id) OR slp_id = $id
                ORDER BY at ASC
                "#,
            )
            .bind(("id", slp_id.to_string()))
            .await
            .map_err(ProposalError::from_db)?;
        let rows: Vec<serde_json::Value> = resp.take(0).map_err(ProposalError::from_db)?;
        let mut comments: Vec<Comment> = decode_rows(rows)?;
        if let Some(p) = self.get(slp_id).await? {
            let current = serde_json::to_value(SlpDoc::from_proposal(&p)).unwrap_or_default();
            discussion::mark_outdated(&mut comments, &current);
        }
        Ok(comments)
    }

    pub async fn history(&self, slp_id: &str) -> Result<Vec<Revision>, ProposalError> {
        let mut resp = self
            .db
            .query(
                r#"
                SELECT
                    meta::id(id) AS id,
                    slp_id,
                    n,
                    kind,
                    author,
                    note,
                    at,
                    snapshot
                FROM revision
                WHERE slp = type::record('slp', $id) OR slp_id = $id
                ORDER BY at ASC
                "#,
            )
            .bind(("id", slp_id.to_string()))
            .await
            .map_err(ProposalError::from_db)?;
        let rows: Vec<serde_json::Value> = resp.take(0).map_err(ProposalError::from_db)?;
        decode_rows(rows)
    }

    pub async fn events(&self, slp_id: &str) -> Result<Vec<Event>, ProposalError> {
        let mut resp = self
            .db
            .query(
                r#"
                SELECT slp_id, kind, ok, at, detail FROM event
                WHERE slp = type::record('slp', $id) OR slp_id = $id
                ORDER BY at ASC
                "#,
            )
            .bind(("id", slp_id.to_string()))
            .await
            .map_err(ProposalError::from_db)?;
        let rows: Vec<serde_json::Value> = resp.take(0).map_err(ProposalError::from_db)?;
        decode_rows(rows)
    }

    pub async fn log_event(
        &self,
        slp_id: &str,
        kind: &str,
        ok: Option<bool>,
        detail: serde_json::Value,
    ) -> Result<(), ProposalError> {
        self.db
            .query(
                r#"
                CREATE event SET
                    slp = type::record('slp', $id),
                    slp_id = $id,
                    kind = $kind,
                    ok = $ok,
                    at = time::now(),
                    detail = $detail
                "#,
            )
            .bind(("id", slp_id.to_string()))
            .bind(("kind", kind.to_string()))
            .bind(("ok", ok))
            .bind(("detail", detail))
            .await
            .map_err(ProposalError::from_db)?;
        Ok(())
    }

    pub fn log_event_blocking(
        &self,
        slp_id: &str,
        kind: &str,
        ok: Option<bool>,
        detail: serde_json::Value,
    ) -> Result<(), ProposalError> {
        block_on(self.log_event(slp_id, kind, ok, detail))
    }

    /// Insert packages that are not already in the database.
    pub async fn migrate(&self, packages: &[Proposal]) -> Result<usize, ProposalError> {
        let mut n = 0usize;
        for p in packages {
            if self.get(&p.meta.id).await?.is_none() {
                self.upsert(p, &p.meta.author, "seed", "bootstrap").await?;
                n += 1;
            }
        }
        Ok(n)
    }

    pub fn migrate_blocking(&self, packages: &[Proposal]) -> Result<usize, ProposalError> {
        block_on(self.migrate(packages))
    }

    pub async fn language(&self) -> Result<Option<LanguageVersion>, ProposalError> {
        let mut resp = self
            .db
            .query("SELECT identity, major, minor, patch FROM lang:current")
            .await
            .map_err(ProposalError::from_db)?;
        let rows: Vec<serde_json::Value> = resp.take(0).map_err(ProposalError::from_db)?;
        Ok(decode_rows::<LanguageVersion>(rows)?.into_iter().next())
    }

    pub fn language_blocking(&self) -> Result<Option<LanguageVersion>, ProposalError> {
        block_on(self.language())
    }

    pub async fn set_language(&self, v: &LanguageVersion) -> Result<(), ProposalError> {
        self.db
            .query(
                r#"
                UPSERT lang:current CONTENT {
                    identity: $identity,
                    major: $major,
                    minor: $minor,
                    patch: $patch
                }
                "#,
            )
            .bind(("identity", v.identity.clone()))
            .bind(("major", v.major))
            .bind(("minor", v.minor))
            .bind(("patch", v.patch))
            .await
            .map_err(ProposalError::from_db)?;
        Ok(())
    }

    pub fn set_language_blocking(&self, v: &LanguageVersion) -> Result<(), ProposalError> {
        block_on(self.set_language(v))
    }

    /// Advance `lang:current` after a successful apply.
    pub async fn advance_on_apply(&self, p: &Proposal) -> Result<LanguageVersion, ProposalError> {
        let current = self.language().await?.unwrap_or_else(|| {
            LanguageVersion::new(
                if p.meta.language.is_empty() {
                    "unknown"
                } else {
                    p.meta.language.as_str()
                },
                0,
                0,
                0,
            )
        });
        let next = current.bump(p.meta.change, &p.meta.language);
        self.set_language(&next).await?;
        self.log_event(
            &p.meta.id,
            "version",
            Some(true),
            serde_json::json!({
                "from": current.to_string(),
                "to": next.to_string(),
                "change": p.meta.change.as_str(),
            }),
        )
        .await?;
        Ok(next)
    }

    pub fn advance_on_apply_blocking(
        &self,
        p: &Proposal,
    ) -> Result<LanguageVersion, ProposalError> {
        block_on(self.advance_on_apply(p))
    }

    pub fn upsert_language_blocking(&self, info: &LanguageInfo) -> Result<(), ProposalError> {
        block_on(self.upsert_language(info))
    }

    pub async fn upsert_language(&self, info: &LanguageInfo) -> Result<(), ProposalError> {
        self.db
            .query(
                r#"
                UPSERT type::record('language', $id) CONTENT {
                    name: $name,
                    description: $description
                }
                "#,
            )
            .bind(("id", info.id.clone()))
            .bind(("name", info.name.clone()))
            .bind(("description", info.description.clone()))
            .await
            .map_err(ProposalError::from_db)?;
        Ok(())
    }

    pub async fn upsert_branch(&self, b: &BranchInfo) -> Result<(), ProposalError> {
        let id = format!("{}:{}", b.language, b.name);
        self.db
            .query(
                r#"
                UPSERT type::record('branch', $id) CONTENT {
                    language: $language,
                    language_ref: type::record('language', $language),
                    name: $name,
                    head: $head
                }
                "#,
            )
            .bind(("id", id))
            .bind(("language", b.language.clone()))
            .bind(("name", b.name.clone()))
            .bind(("head", b.head.clone()))
            .await
            .map_err(ProposalError::from_db)?;
        Ok(())
    }

    pub async fn put_snapshot(&self, snap: &Snapshot) -> Result<(), ProposalError> {
        let id = snap.id_key();
        let branch_id = format!("{}:{}", snap.language, snap.branch);
        self.db
            .query(
                r#"
                UPSERT type::record('snapshot', $id) CONTENT {
                    language: $language,
                    language_ref: type::record('language', $language),
                    branch: $branch,
                    branch_ref: type::record('branch', $branch_id),
                    version: $version,
                    spec: $spec,
                    gold: $gold,
                    illformed: $illformed
                }
                "#,
            )
            .bind(("id", id))
            .bind(("language", snap.language.clone()))
            .bind(("branch", snap.branch.clone()))
            .bind(("branch_id", branch_id))
            .bind((
                "version",
                serde_json::to_value(&snap.version).unwrap_or_default(),
            ))
            .bind(("spec", snap.spec.clone()))
            .bind(("gold", serde_json::to_value(&snap.gold).unwrap_or_default()))
            .bind((
                "illformed",
                serde_json::to_value(&snap.illformed).unwrap_or_default(),
            ))
            .await
            .map_err(ProposalError::from_db)?;
        let head = format!(
            "{}.{}.{}",
            snap.version.major, snap.version.minor, snap.version.patch
        );
        self.upsert_branch(&BranchInfo {
            language: snap.language.clone(),
            name: snap.branch.clone(),
            head,
        })
        .await?;
        self.set_language(&snap.version).await?;
        Ok(())
    }

    pub fn put_snapshot_blocking(&self, snap: &Snapshot) -> Result<(), ProposalError> {
        block_on(self.put_snapshot(snap))
    }

    pub async fn get_branch(
        &self,
        language: &str,
        name: &str,
    ) -> Result<Option<BranchInfo>, ProposalError> {
        let id = format!("{language}:{name}");
        let mut resp = self
            .db
            .query("SELECT language, name, head FROM type::record('branch', $id)")
            .bind(("id", id))
            .await
            .map_err(ProposalError::from_db)?;
        let rows: Vec<serde_json::Value> = resp.take(0).map_err(ProposalError::from_db)?;
        Ok(decode_rows(rows)?.into_iter().next())
    }

    pub async fn get_snapshot(
        &self,
        language: &str,
        branch: &str,
        version: Option<&LanguageVersion>,
    ) -> Result<Option<Snapshot>, ProposalError> {
        let ver = match version {
            Some(v) => v.clone(),
            None => {
                let Some(b) = self.get_branch(language, branch).await? else {
                    return Ok(None);
                };
                let parts: Vec<&str> = b.head.split('.').collect();
                if parts.len() != 3 {
                    return Ok(None);
                }
                LanguageVersion {
                    identity: language.to_string(),
                    major: parts[0].parse().unwrap_or(0),
                    minor: parts[1].parse().unwrap_or(0),
                    patch: parts[2].parse().unwrap_or(0),
                }
            }
        };
        let id = Snapshot::key(language, branch, &ver);
        let mut resp = self
            .db
            .query(
                "SELECT language, branch, version, spec, gold, illformed FROM type::record('snapshot', $id)",
            )
            .bind(("id", id))
            .await
            .map_err(ProposalError::from_db)?;
        let rows: Vec<serde_json::Value> = resp.take(0).map_err(ProposalError::from_db)?;
        Ok(decode_rows(rows)?.into_iter().next())
    }

    pub fn get_snapshot_blocking(
        &self,
        language: &str,
        branch: &str,
        version: Option<&LanguageVersion>,
    ) -> Result<Option<Snapshot>, ProposalError> {
        block_on(self.get_snapshot(language, branch, version))
    }

    pub async fn list_languages(&self) -> Result<Vec<LanguageInfo>, ProposalError> {
        let mut resp = self
            .db
            .query("SELECT meta::id(id) AS id, name, description FROM language")
            .await
            .map_err(ProposalError::from_db)?;
        let rows: Vec<serde_json::Value> = resp.take(0).map_err(ProposalError::from_db)?;
        decode_rows(rows)
    }

    pub fn list_languages_blocking(&self) -> Result<Vec<LanguageInfo>, ProposalError> {
        block_on(self.list_languages())
    }

    /// Sample traversals so a migrate can prove record links resolve.
    pub async fn link_probe(&self) -> Result<Vec<String>, ProposalError> {
        let mut lines = Vec::new();
        for row in self
            .query_rows(
                "SELECT slp_id, slp.title AS title, rev_n, at FROM comment ORDER BY at ASC LIMIT 20",
            )
            .await?
        {
            let slp_id = row.get("slp_id").and_then(|v| v.as_str()).unwrap_or("?");
            let title = row.get("title").and_then(|v| v.as_str()).unwrap_or("(unresolved)");
            let rev = row.get("rev_n").and_then(|v| v.as_i64()).unwrap_or(0);
            lines.push(format!("comment {slp_id} rev:{rev} → {title}"));
        }
        for row in self
            .query_rows(
                "SELECT language, language_ref.name AS name, branch, branch_ref.head AS head FROM snapshot",
            )
            .await?
        {
            let language = discussion::record_key(
                row.get("language").unwrap_or(&serde_json::Value::Null),
            )
            .unwrap_or_else(|| "?".into());
            let name = row.get("name").and_then(|v| v.as_str()).unwrap_or("(unresolved)");
            let branch = discussion::record_key(
                row.get("branch").unwrap_or(&serde_json::Value::Null),
            )
            .unwrap_or_else(|| "?".into());
            let head = row.get("head").and_then(|v| v.as_str()).unwrap_or("(unresolved)");
            lines.push(format!("snapshot {language}/{branch} → lang:{name} head:{head}"));
        }
        for row in self
            .query_rows(
                "SELECT meta::id(id) AS id, language_ref.name AS lang FROM slp ORDER BY id ASC",
            )
            .await?
        {
            let id = discussion::record_key(row.get("id").unwrap_or(&serde_json::Value::Null))
                .unwrap_or_else(|| "?".into());
            let lang = row
                .get("lang")
                .and_then(|v| v.as_str())
                .unwrap_or("(unresolved)");
            lines.push(format!("slp {id} → language:{lang}"));
        }
        Ok(lines)
    }

    pub fn link_probe_blocking(&self) -> Result<Vec<String>, ProposalError> {
        block_on(self.link_probe())
    }

    pub async fn list_branches(
        &self,
        language: Option<&str>,
    ) -> Result<Vec<BranchInfo>, ProposalError> {
        let mut resp = if let Some(lang) = language {
            self.db
                .query(
                    "SELECT language, name, head FROM branch WHERE language = $lang OR language_ref = type::record('language', $lang) ORDER BY name ASC",
                )
                .bind(("lang", lang.to_string()))
                .await
                .map_err(ProposalError::from_db)?
        } else {
            self.db
                .query("SELECT language, name, head FROM branch ORDER BY language ASC, name ASC")
                .await
                .map_err(ProposalError::from_db)?
        };
        let rows: Vec<serde_json::Value> = resp.take(0).map_err(ProposalError::from_db)?;
        let mut out = Vec::new();
        for row in rows {
            let language =
                discussion::record_key(row.get("language").unwrap_or(&serde_json::Value::Null))
                    .unwrap_or_default();
            let name = row
                .get("name")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            let head = row
                .get("head")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            if !name.is_empty() {
                out.push(BranchInfo {
                    language,
                    name,
                    head,
                });
            }
        }
        Ok(out)
    }

    pub async fn next_slp_id(&self) -> Result<String, ProposalError> {
        let listed = self.list().await?;
        let mut max = 0u32;
        for p in listed {
            if let Some(rest) = p.meta.id.strip_prefix("SLP-") {
                if let Ok(n) = rest.parse::<u32>() {
                    max = max.max(n);
                }
            }
        }
        Ok(format!("SLP-{:>04}", max + 1))
    }

    pub async fn register_user(
        &self,
        username: &str,
        password: &str,
        display_name: Option<&str>,
    ) -> Result<User, ProposalError> {
        let username = user::validate_username(username)?.to_string();
        if self.get_user(&username).await?.is_some() {
            return Err(ProposalError::Message(format!(
                "username `{username}` is taken"
            )));
        }
        let hash = user::hash_password(password)?;
        let role = if self.user_count().await? == 0 {
            user::Role::Maintainer
        } else {
            user::Role::User
        };
        let created = chrono::Utc::now().date_naive().to_string();
        let display = display_name
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(username.as_str())
            .to_string();
        self.db
            .query(
                r#"
                UPSERT type::record('user', $username) CONTENT {
                    display_name: $display_name,
                    role: $role,
                    created: $created,
                    password_hash: $password_hash
                }
                "#,
            )
            .bind(("username", username.clone()))
            .bind(("display_name", display.clone()))
            .bind(("role", role.as_str()))
            .bind(("created", created.clone()))
            .bind(("password_hash", hash))
            .await
            .map_err(ProposalError::from_db)?;
        Ok(User {
            username,
            display_name: display,
            role,
            created,
        })
    }

    pub async fn authenticate(
        &self,
        username: &str,
        password: &str,
    ) -> Result<User, ProposalError> {
        let Some(row) = self.get_user(username).await? else {
            return Err(ProposalError::Message(
                "invalid username or password".into(),
            ));
        };
        if !user::verify_password(password, &row.password_hash) {
            return Err(ProposalError::Message(
                "invalid username or password".into(),
            ));
        }
        Ok(row.into_user())
    }

    pub(crate) async fn get_user(&self, username: &str) -> Result<Option<UserRow>, ProposalError> {
        let mut resp = self
            .db
            .query(
                r#"
                SELECT
                    meta::id(id) AS username,
                    display_name,
                    role,
                    created,
                    password_hash
                FROM type::record('user', $username)
                "#,
            )
            .bind(("username", username.to_string()))
            .await
            .map_err(ProposalError::from_db)?;
        let rows: Vec<serde_json::Value> = resp.take(0).map_err(ProposalError::from_db)?;
        Ok(decode_rows(rows)?.into_iter().next())
    }

    pub async fn user_count(&self) -> Result<usize, ProposalError> {
        self.count_table("user").await
    }

    pub async fn create_session(&self, username: &str) -> Result<String, ProposalError> {
        let token = uuid::Uuid::new_v4().to_string();
        let expires = (chrono::Utc::now() + chrono::Duration::days(30)).to_rfc3339();
        self.db
            .query(
                r#"
                CREATE type::record('session', $sid) CONTENT {
                    username: $username,
                    user: type::record('user', $username),
                    expires: $expires
                }
                "#,
            )
            .bind(("sid", token.clone()))
            .bind(("username", username.to_string()))
            .bind(("expires", expires))
            .await
            .map_err(ProposalError::from_db)?;
        Ok(token)
    }

    pub async fn user_for_session(&self, token: &str) -> Result<Option<User>, ProposalError> {
        if token.is_empty() {
            return Ok(None);
        }
        let mut resp = self
            .db
            .query(
                r#"
                SELECT username, expires FROM type::record('session', $sid)
                "#,
            )
            .bind(("sid", token.to_string()))
            .await
            .map_err(ProposalError::from_db)?;
        let rows: Vec<serde_json::Value> = resp.take(0).map_err(ProposalError::from_db)?;
        let Some(row) = rows.into_iter().next() else {
            return Ok(None);
        };
        if let Some(exp) = row.get("expires").and_then(|v| v.as_str()) {
            if let Ok(when) = chrono::DateTime::parse_from_rfc3339(exp) {
                if when < chrono::Utc::now() {
                    let _ = self.delete_session(token).await;
                    return Ok(None);
                }
            }
        }
        let username = row
            .get("username")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        if username.is_empty() {
            return Ok(None);
        }
        Ok(self.get_user(&username).await?.map(UserRow::into_user))
    }

    pub async fn delete_session(&self, token: &str) -> Result<(), ProposalError> {
        self.db
            .query("DELETE type::record('session', $sid)")
            .bind(("sid", token.to_string()))
            .await
            .map_err(ProposalError::from_db)?;
        Ok(())
    }

    #[cfg(test)]
    pub(crate) async fn query_json(
        &self,
        sql: &str,
    ) -> Result<Vec<serde_json::Value>, ProposalError> {
        self.query_rows(sql).await
    }
}

impl ProposalError {
    fn from_db(err: surrealdb::Error) -> Self {
        ProposalError::Message(format!("surrealdb: {err}"))
    }
}

pub fn display_ts(v: &serde_json::Value) -> String {
    match v {
        serde_json::Value::String(s) => s.clone(),
        other => other.to_string(),
    }
}
