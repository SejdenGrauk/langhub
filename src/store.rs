//! SurrealDB-backed proposals, snapshots, and discussion.

use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use surrealdb::engine::any::{self, Any};
use surrealdb::opt::auth::{Database, Namespace, Root};
use surrealdb::Surreal;

use crate::hub::{BranchInfo, LanguageInfo, Snapshot};
use crate::rt::block_on;
use crate::schema;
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

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Comment {
    #[serde(default)]
    pub id: String,
    pub slp_id: String,
    pub parent: Option<String>,
    pub author: String,
    pub body: String,
    #[serde(default)]
    pub at: serde_json::Value,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Revision {
    pub slp_id: String,
    pub kind: String,
    pub author: String,
    #[serde(default)]
    pub note: String,
    #[serde(default)]
    pub at: serde_json::Value,
    #[serde(default)]
    pub snapshot: serde_json::Value,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Event {
    pub slp_id: String,
    pub kind: String,
    #[serde(default)]
    pub ok: Option<bool>,
    #[serde(default)]
    pub at: serde_json::Value,
    #[serde(default)]
    pub detail: serde_json::Value,
}

async fn signin_remote(db: &Surreal<Any>, settings: &DbSettings) -> Result<(), ProposalError> {
    let password = settings.password.clone().ok_or_else(|| {
        ProposalError::Message(
            "remote SurrealDB requires a password (LANGHUB_DB_PASSWORD / SEJ_DB_PASSWORD)"
                .into(),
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
        Ok(())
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
        parent: Option<&str>,
    ) -> Result<(), ProposalError> {
        block_on(self.add_comment(slp_id, author, body, parent))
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
                    supersedes: $supersedes,
                    owns: $owns,
                    language: $language,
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
            .bind(("delta", serde_json::to_value(&doc.delta).unwrap_or_default()))
            .bind(("notes", doc.notes.clone()))
            .await
            .map_err(ProposalError::from_db)?;

        self.db
            .query(
                r#"
                CREATE revision SET
                    slp_id = $id,
                    kind = $rev_kind,
                    author = $rev_author,
                    note = $note,
                    at = time::now(),
                    snapshot = $snapshot
                "#,
            )
            .bind(("id", p.meta.id.clone()))
            .bind(("rev_kind", kind.to_string()))
            .bind(("rev_author", author.to_string()))
            .bind(("note", note.to_string()))
            .bind(("snapshot", snapshot))
            .await
            .map_err(ProposalError::from_db)?;
        Ok(())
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
        parent: Option<&str>,
    ) -> Result<(), ProposalError> {
        if self.get(slp_id).await?.is_none() {
            return Err(ProposalError::Message(format!("no proposal {slp_id}")));
        }
        self.db
            .query(
                r#"
                CREATE comment SET
                    slp_id = $slp_id,
                    parent = $parent,
                    author = $author,
                    body = $body,
                    at = time::now()
                "#,
            )
            .bind(("slp_id", slp_id.to_string()))
            .bind(("parent", parent.map(|s| s.to_string())))
            .bind(("author", author.to_string()))
            .bind(("body", body.to_string()))
            .await
            .map_err(ProposalError::from_db)?;
        self.log_event(
            slp_id,
            "comment",
            None,
            serde_json::json!({ "author": author }),
        )
        .await?;
        Ok(())
    }

    pub async fn comments(&self, slp_id: &str) -> Result<Vec<Comment>, ProposalError> {
        let mut resp = self
            .db
            .query(
                "SELECT meta::id(id) AS id, slp_id, parent, author, body, at FROM comment WHERE slp_id = $id ORDER BY at ASC",
            )
            .bind(("id", slp_id.to_string()))
            .await
            .map_err(ProposalError::from_db)?;
        let rows: Vec<serde_json::Value> = resp.take(0).map_err(ProposalError::from_db)?;
        decode_rows(rows)
    }

    pub async fn history(&self, slp_id: &str) -> Result<Vec<Revision>, ProposalError> {
        let mut resp = self
            .db
            .query(
                "SELECT slp_id, kind, author, note, at, snapshot FROM revision WHERE slp_id = $id ORDER BY at ASC",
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
                "SELECT slp_id, kind, ok, at, detail FROM event WHERE slp_id = $id ORDER BY at ASC",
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
                self.upsert(p, &p.meta.author, "seed", "bootstrap")
                    .await?;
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
        self.db
            .query(
                r#"
                UPSERT type::record('snapshot', $id) CONTENT {
                    language: $language,
                    branch: $branch,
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
            .bind(("version", serde_json::to_value(&snap.version).unwrap_or_default()))
            .bind(("spec", snap.spec.clone()))
            .bind(("gold", serde_json::to_value(&snap.gold).unwrap_or_default()))
            .bind(("illformed", serde_json::to_value(&snap.illformed).unwrap_or_default()))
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
