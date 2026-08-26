//! Database layout. Tables stay SCHEMALESS so we can add fields without
//! migrations; Rust structs in this crate are the type contract.
//!
//! On read, extra DB fields are ignored. On write, we upsert the Rust
//! document so the workbench always stores what it understands.
//!
//! # Record links (no RELATE)
//!
//! Graph edges are fields on the document, never `RELATE`. Natural keys
//! (`slp_id`, `language`, `branch`) stay strings so existing queries keep
//! working. Each foreign key also has a record field:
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
"#;

/// Promote string ids written by older hubs into record links.
pub const RELINK: &str = r#"
UPDATE comment SET slp = type::record('slp', slp_id)
    WHERE slp = NONE AND slp_id != NONE;
UPDATE revision SET slp = type::record('slp', slp_id)
    WHERE slp = NONE AND slp_id != NONE;
UPDATE event SET slp = type::record('slp', slp_id)
    WHERE slp = NONE AND slp_id != NONE;
UPDATE comment SET parent_ref = type::record('comment', parent)
    WHERE parent_ref = NONE AND parent != NONE;
UPDATE comment SET revision = type::record('revision', revision_id)
    WHERE revision = NONE AND revision_id != NONE;
UPDATE branch SET language_ref = type::record('language', language)
    WHERE language_ref = NONE AND language != NONE;
UPDATE snapshot SET language_ref = type::record('language', language)
    WHERE language_ref = NONE AND language != NONE;
"#;

/// `slp` — one language-change proposal (`Proposal`).
/// `revision` — numbered snapshot after each write (`n` 1-based per SLP).
/// `comment` — discussion on an SLP, optionally a path in a revision.
/// `event` — try / apply / accept / comment.
/// `lang:current` — living language identity + semver (`LanguageVersion`).
/// `language` — a language this hub hosts.
/// `branch` — named line (`main`, experiments) pointing at a snapshot version.
/// `snapshot` — spec JSON + corpus at one version (source of truth).
#[allow(dead_code)]
pub const TABLES: &[&str] = &[
    "slp", "revision", "comment", "event", "lang", "language", "branch", "snapshot",
];
