//! Generic language-change packages stored in SurrealDB.
//!
//! Proposals, snapshots, branches, and versions. Not bound to any one
//! language. A prover loads a snapshot and checks it.

mod discussion;
pub mod http;
mod hub;
mod pointer;
mod rt;
mod schema;
pub mod store;
mod user;
mod version;

pub mod index;

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

pub use discussion::{comment_threads, Comment, CommentOpts, Event, Revision};
pub use hub::{BranchInfo, LanguageInfo, Snapshot};
pub use index::{SpecAtom, SpecIndex};
pub use store::{display_ts, find_config_root, load_dotenv, DbSettings, LinkReport, Store};
pub use user::{Role, User};
pub use version::{ChangeClass, LanguageVersion};

use serde::{Deserialize, Serialize};
use surrealdb::types::SurrealValue;
use thiserror::Error;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, SurrealValue)]
#[serde(rename_all = "lowercase")]
pub enum Disposition {
    /// Author is designing the delta. A prover `try` must still pass.
    #[default]
    Draft,
    /// Maintainer accepted. Spec may be updated. `implemented` is computed, not set here.
    Accepted,
    Rejected,
    Withdrawn,
}

impl Disposition {
    pub fn as_str(self) -> &'static str {
        match self {
            Disposition::Draft => "draft",
            Disposition::Accepted => "accepted",
            Disposition::Rejected => "rejected",
            Disposition::Withdrawn => "withdrawn",
        }
    }

    pub fn is_terminal_no(self) -> bool {
        matches!(self, Disposition::Rejected | Disposition::Withdrawn)
    }
}

impl std::fmt::Display for Disposition {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.pad(self.as_str())
    }
}

/// Lifecycle as a prover reports it. `Implemented` and `Superseded` are computed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    Draft,
    Accepted,
    Implemented,
    Rejected,
    Withdrawn,
    Superseded,
}

impl Status {
    pub fn as_str(self) -> &'static str {
        match self {
            Status::Draft => "draft",
            Status::Accepted => "accepted",
            Status::Implemented => "implemented",
            Status::Rejected => "rejected",
            Status::Withdrawn => "withdrawn",
            Status::Superseded => "superseded",
        }
    }

    pub fn may_cite_in_spec(self) -> bool {
        matches!(self, Status::Accepted | Status::Implemented)
    }
}

impl std::fmt::Display for Status {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.pad(self.as_str())
    }
}

pub const KINDS: &[&str] = &[
    "process",
    "kernel",
    "orthography",
    "morphology",
    "syntax",
    "semantics",
    "lexicon",
    "tooling",
    "ir",
];

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Meta {
    pub id: String,
    pub title: String,
    #[serde(rename = "type")]
    pub kind: String,
    pub author: String,
    pub created: String,
    pub disposition: Disposition,
    /// Optional free-text pointer (not the discussion thread — that is comments).
    #[serde(default)]
    pub discussion: Option<String>,
    #[serde(default)]
    pub requires: Vec<String>,
    #[serde(default)]
    pub supersedes: Vec<String>,
    /// Paths or tokens this SLP introduced as a unit (genesis).
    #[serde(default)]
    pub owns: Vec<String>,
    /// Language identity this SLP belongs to (or introduces, if `generation`).
    #[serde(default)]
    pub language: String,
    /// Additive / incompatible / new generation.
    #[serde(default)]
    pub change: ChangeClass,
}

impl Meta {
    pub fn breaks_living_corpus(&self) -> bool {
        self.change.breaks_living_corpus()
    }
}

/// Default change-package vocabulary (slot-and-filler languages).
/// Other families can leave fields empty and put structure in the snapshot spec.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, SurrealValue)]
pub struct Delta {
    #[serde(default)]
    pub add_letters: String,
    #[serde(default)]
    pub add_role: Vec<AddRole>,
    #[serde(default)]
    pub add_root: Vec<AddRoot>,
    #[serde(default)]
    pub add_slot_value: Vec<AddSlotValue>,
    #[serde(default)]
    pub add_gold: Vec<GoldItem>,
    #[serde(default)]
    pub add_illformed: Vec<IllItem>,
}

impl Delta {
    pub fn is_empty(&self) -> bool {
        self.add_letters.is_empty()
            && self.add_role.is_empty()
            && self.add_root.is_empty()
            && self.add_slot_value.is_empty()
            && self.add_gold.is_empty()
            && self.add_illformed.is_empty()
    }

    pub fn summary(&self) -> String {
        let mut bits = Vec::new();
        if !self.add_letters.is_empty() {
            bits.push(format!("letters +{}", self.add_letters));
        }
        if !self.add_role.is_empty() {
            bits.push(format!("{} role(s)", self.add_role.len()));
        }
        if !self.add_root.is_empty() {
            bits.push(format!("{} root(s)", self.add_root.len()));
        }
        if !self.add_slot_value.is_empty() {
            bits.push(format!("{} slot value(s)", self.add_slot_value.len()));
        }
        if !self.add_gold.is_empty() {
            bits.push(format!("{} gold", self.add_gold.len()));
        }
        if !self.add_illformed.is_empty() {
            bits.push(format!("{} ill-formed", self.add_illformed.len()));
        }
        if bits.is_empty() {
            "empty".into()
        } else {
            bits.join(", ")
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, SurrealValue)]
pub struct AddRole {
    pub name: String,
    pub exponent: String,
    #[serde(default = "default_argument")]
    pub kind: String,
}

fn default_argument() -> String {
    "argument".into()
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, SurrealValue)]
pub struct AddRoot {
    pub id: String,
    pub form: String,
    pub gloss: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, SurrealValue)]
pub struct AddSlotValue {
    pub slot: String,
    pub name: String,
    pub exponent: String,
    #[serde(default)]
    pub default: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, SurrealValue)]
pub struct GoldItem {
    pub id: String,
    pub utterance: String,
    pub sexpr: String,
    #[serde(default)]
    pub slp: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, SurrealValue)]
pub struct IllItem {
    pub id: String,
    pub utterance: String,
    #[serde(default)]
    pub slp: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Proposal {
    pub meta: Meta,
    pub delta: Delta,
    pub notes: String,
}

#[derive(Debug, Error)]
pub enum ProposalError {
    #[error("io error at {path}: {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("{path}: {message}")]
    Parse { path: PathBuf, message: String },
    #[error("{0}")]
    Message(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LintIssue {
    pub path: String,
    pub message: String,
}

pub fn lint(proposals: &[Proposal]) -> Vec<LintIssue> {
    let mut issues = Vec::new();
    let mut ids = HashMap::<String, String>::new();
    let id_ok = |id: &str| {
        id.strip_prefix("SLP-")
            .filter(|rest| rest.len() == 4 && rest.chars().all(|c| c.is_ascii_digit()))
            .is_some()
    };

    for p in proposals {
        if !id_ok(&p.meta.id) {
            issues.push(LintIssue {
                path: p.meta.id.clone(),
                message: format!("id `{}` is not SLP-NNNN with four digits", p.meta.id),
            });
        }
        if let Some(other) = ids.insert(p.meta.id.clone(), p.meta.id.clone()) {
            issues.push(LintIssue {
                path: p.meta.id.clone(),
                message: format!("duplicate id {}; also seen as {other}", p.meta.id),
            });
        }
        if !KINDS.contains(&p.meta.kind.as_str()) {
            issues.push(LintIssue {
                path: p.meta.id.clone(),
                message: format!("unknown type `{}`", p.meta.kind),
            });
        }
        if p.meta.kind != "process" && p.delta.is_empty() && p.meta.owns.is_empty() {
            issues.push(LintIssue {
                path: p.meta.id.clone(),
                message: "language SLP has neither a delta nor owns[] — put discussion in comments"
                    .into(),
            });
        }
    }

    let known: HashSet<_> = proposals.iter().map(|p| p.meta.id.as_str()).collect();
    for p in proposals {
        for req in &p.meta.requires {
            if !known.contains(req.as_str()) {
                issues.push(LintIssue {
                    path: p.meta.id.clone(),
                    message: format!("requires `{req}` which does not exist"),
                });
            }
        }
        for sup in &p.meta.supersedes {
            if !known.contains(sup.as_str()) {
                issues.push(LintIssue {
                    path: p.meta.id.clone(),
                    message: format!("supersedes `{sup}` which does not exist"),
                });
            }
        }
    }
    issues
}

pub fn get<'a>(proposals: &'a [Proposal], id: &str) -> Option<&'a Proposal> {
    proposals.iter().find(|p| p.meta.id == id)
}

/// Requires-closure of `id`, sorted by id (apply order for unapplied deltas).
pub fn require_chain<'a>(proposals: &'a [Proposal], id: &str) -> Vec<&'a Proposal> {
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    fn walk<'a>(
        proposals: &'a [Proposal],
        id: &str,
        seen: &mut HashSet<String>,
        out: &mut Vec<&'a Proposal>,
    ) {
        if !seen.insert(id.to_string()) {
            return;
        }
        let Some(p) = get(proposals, id) else {
            return;
        };
        for req in &p.meta.requires {
            walk(proposals, req, seen, out);
        }
        out.push(p);
    }
    walk(proposals, id, &mut seen, &mut out);
    out
}

pub fn compute_status(p: &Proposal, realized: bool, superseded: bool) -> Status {
    if p.meta.disposition.is_terminal_no() {
        return match p.meta.disposition {
            Disposition::Rejected => Status::Rejected,
            Disposition::Withdrawn => Status::Withdrawn,
            _ => Status::Draft,
        };
    }
    if superseded {
        return Status::Superseded;
    }
    if realized {
        return Status::Implemented;
    }
    match p.meta.disposition {
        Disposition::Accepted => Status::Accepted,
        Disposition::Draft => Status::Draft,
        Disposition::Rejected => Status::Rejected,
        Disposition::Withdrawn => Status::Withdrawn,
    }
}

pub fn is_superseded(proposals: &[Proposal], id: &str) -> bool {
    proposals
        .iter()
        .any(|p| p.meta.supersedes.iter().any(|s| s == id))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Proposal {
        Proposal {
            meta: Meta {
                id: "SLP-0001".into(),
                title: "Genesis".into(),
                kind: "kernel".into(),
                author: "test".into(),
                created: "2026-08-26".into(),
                disposition: Disposition::Accepted,
                discussion: None,
                requires: vec![],
                supersedes: vec![],
                owns: vec!["language:example".into()],
                language: "example".into(),
                change: ChangeClass::Generation,
            },
            delta: Delta::default(),
            notes: "test".into(),
        }
    }

    #[test]
    fn lint_clean_sample() {
        let ps = vec![sample()];
        assert!(lint(&ps).is_empty());
    }

    #[tokio::test]
    async fn register_and_login_memory() {
        let store = Store::open_memory().await.unwrap();
        let u = store
            .register_user("alice", "correct-horse", None)
            .await
            .unwrap();
        assert_eq!(u.role, Role::Maintainer);
        let u2 = store.authenticate("alice", "correct-horse").await.unwrap();
        assert_eq!(u2.username, "alice");
        let token = store.create_session("alice").await.unwrap();
        let from_sess = store.user_for_session(&token).await.unwrap().unwrap();
        assert_eq!(from_sess.username, "alice");
    }

    #[tokio::test]
    async fn memory_store_roundtrip() {
        let store = Store::open_memory().await.unwrap();
        let p = sample();
        store.upsert(&p, "test", "seed", "bootstrap").await.unwrap();
        store
            .add_comment("SLP-0001", "test", "hello", CommentOpts::default())
            .await
            .unwrap();
        let comments = store.comments("SLP-0001").await.unwrap();
        assert_eq!(comments.len(), 1);
        let hist = store.history("SLP-0001").await.unwrap();
        assert!(!hist.is_empty());
        assert_eq!(hist[0].n, 1);
        assert!(!hist[0].id.is_empty());
        let listed = store.list().await.unwrap();
        assert!(listed.iter().any(|x| x.meta.id == "SLP-0001"));
    }

    #[tokio::test]
    async fn comments_pin_to_path_and_revision() {
        let store = Store::open_memory().await.unwrap();
        let mut p = sample();
        p.delta.add_root.push(AddRoot {
            id: "SAY".into(),
            form: "nat".into(),
            gloss: "say".into(),
        });
        store.upsert(&p, "test", "seed", "bootstrap").await.unwrap();

        let c = store
            .add_comment(
                "SLP-0001",
                "alice",
                "why nat not nad?",
                CommentOpts {
                    path: Some("delta.add_root.id=SAY.form"),
                    ..CommentOpts::default()
                },
            )
            .await
            .unwrap();
        assert_eq!(c.path.as_deref(), Some("/delta/add_root/id=SAY/form"));
        assert_eq!(c.quote.as_deref(), Some("nat"));
        assert_eq!(c.rev_n, 1);
        assert!(!c.outdated);
        assert!(!c.id.is_empty());
        assert!(!c.revision_id.is_empty());

        let reply = store
            .add_comment(
                "SLP-0001",
                "bob",
                "I like nat",
                CommentOpts {
                    parent: Some(&c.id),
                    ..CommentOpts::default()
                },
            )
            .await
            .unwrap();
        assert_eq!(reply.parent.as_deref(), Some(c.id.as_str()));
        assert_eq!(reply.path, c.path);
        assert_eq!(reply.quote, c.quote);
        assert_eq!(reply.rev_n, 1);

        p.delta.add_root[0].form = "nad".into();
        store
            .upsert(&p, "test", "edit", "rename form")
            .await
            .unwrap();
        let hist = store.history("SLP-0001").await.unwrap();
        assert_eq!(hist.len(), 2);
        assert_eq!(hist[1].n, 2);

        let listed = store.comments("SLP-0001").await.unwrap();
        let threads = comment_threads(listed);
        assert_eq!(threads.len(), 1);
        assert!(threads[0].0.outdated);
        assert_eq!(threads[0].1.len(), 1);
        assert_eq!(threads[0].1[0].author, "bob");

        let on_old = store
            .add_comment(
                "SLP-0001",
                "alice",
                "the original form",
                CommentOpts {
                    path: Some("/delta/add_root/id=SAY/form"),
                    rev: Some(1),
                    ..CommentOpts::default()
                },
            )
            .await
            .unwrap();
        assert_eq!(on_old.rev_n, 1);
        assert_eq!(on_old.quote.as_deref(), Some("nat"));
        assert!(on_old.outdated);
    }

    #[tokio::test]
    async fn comment_rejects_bad_path_and_parent() {
        let store = Store::open_memory().await.unwrap();
        store
            .upsert(&sample(), "test", "seed", "bootstrap")
            .await
            .unwrap();
        let err = store
            .add_comment(
                "SLP-0001",
                "test",
                "nope",
                CommentOpts {
                    path: Some("delta.add_root.0"),
                    ..CommentOpts::default()
                },
            )
            .await
            .unwrap_err();
        assert!(err.to_string().contains("not found"));

        let err = store
            .add_comment(
                "SLP-0001",
                "test",
                "nope",
                CommentOpts {
                    parent: Some("missing"),
                    ..CommentOpts::default()
                },
            )
            .await
            .unwrap_err();
        assert!(err.to_string().contains("no comment"));
    }

    #[tokio::test]
    async fn migrates_legacy_string_ids_to_record_links() {
        let store = Store::open_memory().await.unwrap();
        store
            .query_json(
                r#"
                UPSERT type::record('slp', 'SLP-0000') CONTENT {
                    title: 'Process',
                    kind: 'process',
                    author: 'test',
                    created: '2026-08-26',
                    disposition: 'accepted',
                    requires: [],
                    supersedes: [],
                    owns: [],
                    language: 'example',
                    change: 'additive',
                    delta: {},
                    notes: 'legacy'
                };
                UPSERT type::record('slp', 'SLP-0001') CONTENT {
                    title: 'Genesis',
                    kind: 'kernel',
                    author: 'test',
                    created: '2026-08-26',
                    disposition: 'accepted',
                    requires: ['SLP-0000'],
                    supersedes: [],
                    owns: ['language:example'],
                    language: 'example',
                    change: 'generation',
                    delta: {},
                    notes: 'legacy'
                };
                CREATE revision SET
                    slp_id = 'SLP-0001',
                    kind = 'seed',
                    author = 'test',
                    note = 'old',
                    at = time::now(),
                    snapshot = { slp_id: 'SLP-0001', title: 'Genesis' };
                CREATE comment SET
                    slp_id = 'SLP-0001',
                    author = 'test',
                    body = 'legacy thread',
                    at = time::now();
                CREATE event SET
                    slp_id = 'SLP-0001',
                    kind = 'comment',
                    at = time::now(),
                    detail = {};
                UPSERT type::record('language', 'example') CONTENT {
                    name: 'Example',
                    description: 'fixture'
                };
                UPSERT type::record('branch', 'example:main') CONTENT {
                    language: 'example',
                    name: 'main',
                    head: '0.1.0'
                };
                UPSERT type::record('snapshot', 'example:main:0.1.0') CONTENT {
                    language: 'example',
                    branch: 'main',
                    version: { identity: 'example', major: 0, minor: 1, patch: 0 },
                    spec: {},
                    gold: [],
                    illformed: []
                };
                "#,
            )
            .await
            .unwrap();

        let report = store.migrate_links().await.unwrap();
        assert_eq!(report.slp, 2);
        assert!(report.revision >= 1);
        assert_eq!(report.comment, 1);
        assert_eq!(report.comment_pinned, 1);
        assert!(report.unresolved.is_empty(), "{:?}", report.unresolved);

        let hist = store.history("SLP-0001").await.unwrap();
        assert_eq!(hist[0].n, 1);
        assert!(!hist[0].id.is_empty());

        let comments = store.comments("SLP-0001").await.unwrap();
        assert_eq!(comments[0].rev_n, 1);
        assert!(!comments[0].revision_id.is_empty());

        let rows = store
            .query_json("SELECT slp.title AS title FROM comment WHERE slp_id = 'SLP-0001'")
            .await
            .unwrap();
        assert_eq!(rows[0]["title"], "Genesis");

        let rows = store
            .query_json(
                "SELECT language_ref.name AS name, branch_ref.head AS head FROM snapshot WHERE language = 'example'",
            )
            .await
            .unwrap();
        assert_eq!(rows[0]["name"], "Example");
        assert_eq!(rows[0]["head"], "0.1.0");

        let rows = store
            .query_json("SELECT language_ref.name AS name FROM slp WHERE meta::id(id) = 'SLP-0001'")
            .await
            .unwrap();
        assert_eq!(rows[0]["name"], "Example");
    }

    #[tokio::test]
    async fn record_links_are_traversable() {
        let store = Store::open_memory().await.unwrap();
        let mut p = sample();
        p.meta.requires.push("SLP-0000".into());
        store.upsert(&p, "test", "seed", "bootstrap").await.unwrap();
        store
            .add_comment("SLP-0001", "test", "hello", CommentOpts::default())
            .await
            .unwrap();
        store
            .upsert_language(&LanguageInfo {
                id: "example".into(),
                name: "Example".into(),
                description: "fixture".into(),
            })
            .await
            .unwrap();
        store
            .put_snapshot(&Snapshot {
                language: "example".into(),
                branch: "main".into(),
                version: LanguageVersion::new("example", 0, 1, 0),
                spec: serde_json::json!({}),
                gold: vec![],
                illformed: vec![],
            })
            .await
            .unwrap();

        let rows = store
            .query_json("SELECT slp.title AS title FROM comment WHERE slp_id = 'SLP-0001'")
            .await
            .unwrap();
        assert_eq!(rows[0]["title"], "Genesis");

        let rows = store
            .query_json("SELECT language_ref.name AS name FROM snapshot WHERE language = 'example'")
            .await
            .unwrap();
        assert_eq!(rows[0]["name"], "Example");
    }
}
