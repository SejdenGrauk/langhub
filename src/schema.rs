//! Database layout. Tables stay SCHEMALESS so we can add fields without
//! migrations; Rust structs in this crate are the type contract.
//!
//! On read, extra DB fields are ignored. On write, we upsert the Rust
//! document so the workbench always stores what it understands.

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

/// `slp` — one language-change proposal (`Proposal`).
/// `revision` — snapshot after each write.
/// `comment` — discussion thread.
/// `event` — try / apply / accept.
/// `lang:current` — living language identity + semver (`LanguageVersion`).
/// `language` — a language this hub hosts.
/// `branch` — named line (`main`, experiments) pointing at a snapshot version.
/// `snapshot` — spec JSON + corpus at one version (source of truth).
#[allow(dead_code)]
pub const TABLES: &[&str] = &[
    "slp",
    "revision",
    "comment",
    "event",
    "lang",
    "language",
    "branch",
    "snapshot",
];
