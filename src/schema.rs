//! Database layout. Tables stay SCHEMALESS so we can add fields without
//! migrations; Rust structs in this crate are the type contract.
//!
//! On read, extra DB fields are ignored. On write, we upsert the Rust
//! document so the workbench always stores what it understands.
//!
//! # Record links (no RELATE)
//!
//! `RELATE` would make a graph edge table (`in` / `out`) per relationship.
//! This hub is a document store: an SLP is the change package, a comment
//! *belongs to* an SLP + revision, `requires` is a field the prover reads
//! on that document. Record fields (`type::record`) are foreign keys you
//! can still traverse (`comment.slp.title`) without splitting the row
//! across edge tables.
//!
//! Natural keys (`slp_id`, `language`, `branch`) stay strings so existing
//! queries keep working. Each foreign key also has a record field:
//!
//! | Table      | Record fields                                              | Points at                          |
//! | ---------- | ---------------------------------------------------------- | ---------------------------------- |
//! | `slp`      | `language_ref`, `requires_ref`, `supersedes_ref`           | `language`, `slp`                  |
//! | `revision` | `slp`                                                      | `slp`                              |
//! | `comment`  | `slp`, `revision`, `parent_ref`                            | `slp`, `revision`, `comment`       |
//! | `event`    | `slp`                                                      | `slp`                              |
//! | `branch`   | `language_ref`                                             | `language`                         |
//! | `snapshot` | `language_ref`, `branch_ref`                               | `language`, `branch`               |
//!
//! `revision.n` is 1-based per SLP. A comment pins to that revision and
//! may carry `path` + `quote` so discussion of a part survives later
//! edits (and can be marked outdated).

/// SurrealQL run once on connect. Not SCHEMAFULL.
pub const INIT: &str = r#"
DEFINE TABLE IF NOT EXISTS slp SCHEMALESS;
DEFINE TABLE IF NOT EXISTS revision SCHEMALESS;
DEFINE TABLE IF NOT EXISTS comment SCHEMALESS;
DEFINE TABLE IF NOT EXISTS event SCHEMALESS;
DEFINE TABLE IF NOT EXISTS lang SCHEMALESS;
DEFINE TABLE IF NOT EXISTS language SCHEMALESS;
DEFINE TABLE IF NOT EXISTS branch SCHEMALESS;
DEFINE TABLE IF NOT EXISTS snapshot SCHEMALESS;
DEFINE TABLE IF NOT EXISTS user SCHEMALESS;
DEFINE TABLE IF NOT EXISTS session SCHEMALESS;
"#;

/// Rewrite natural-key strings into record links. Idempotent; run on
/// every connect so a hub that predates the link fields is brought up
/// to date, not only rows whose link field is still NONE.
pub const RELINK: &str = r#"
UPDATE slp SET
    language_ref = type::record('language', language),
    requires_ref = IF type::is_array(requires) THEN array::map(requires, |$x| type::record('slp', $x)) ELSE [] END,
    supersedes_ref = IF type::is_array(supersedes) THEN array::map(supersedes, |$x| type::record('slp', $x)) ELSE [] END
    WHERE language != NONE AND language != '';
UPDATE revision SET slp = type::record('slp', slp_id)
    WHERE slp_id != NONE AND slp_id != '';
UPDATE event SET slp = type::record('slp', slp_id)
    WHERE slp_id != NONE AND slp_id != '';
UPDATE comment SET slp = type::record('slp', slp_id)
    WHERE slp_id != NONE AND slp_id != '';
UPDATE comment SET parent_ref = type::record('comment', parent)
    WHERE parent != NONE AND parent != '';
UPDATE comment SET revision = type::record('revision', revision_id)
    WHERE revision_id != NONE AND revision_id != '';
UPDATE branch SET language_ref = type::record('language', language)
    WHERE language != NONE AND language != '';
UPDATE snapshot SET language_ref = type::record('language', language)
    WHERE language != NONE AND language != '';
"#;

/// `slp` — one language-change proposal (`Proposal`).
/// `revision` — numbered snapshot after each write (`n` 1-based per SLP).
/// `comment` — discussion on an SLP, optionally a path in a revision.
/// `event` — try / apply / accept / comment.
/// `lang:current` — living language identity + semver (`LanguageVersion`).
/// `language` — a language this hub hosts.
/// `branch` — named line (`main`, experiments) pointing at a snapshot version.
/// `snapshot` — spec JSON + corpus at one version (source of truth).
/// `user` — account (password hash never leaves the store).
/// `session` — web login token → user.
#[allow(dead_code)]
pub const TABLES: &[&str] = &[
    "slp", "revision", "comment", "event", "lang", "language", "branch", "snapshot", "user",
    "session",
];
