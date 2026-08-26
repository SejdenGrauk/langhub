//! Many languages, branches, spec snapshots in the DB.

use serde::{Deserialize, Serialize};

use crate::{GoldItem, IllItem, LanguageVersion};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LanguageInfo {
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub description: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BranchInfo {
    pub language: String,
    pub name: String,
    /// Head version string, e.g. `0.1.0`.
    pub head: String,
}

/// Spec + corpus at one `(language, branch, version)`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Snapshot {
    pub language: String,
    pub branch: String,
    pub version: LanguageVersion,
    /// Opaque to the hub: prover-specific JSON.
    pub spec: serde_json::Value,
    #[serde(default)]
    pub gold: Vec<GoldItem>,
    #[serde(default)]
    pub illformed: Vec<IllItem>,
}

impl Snapshot {
    pub fn key(language: &str, branch: &str, version: &LanguageVersion) -> String {
        format!(
            "{}:{}:{}.{}.{}",
            language, branch, version.major, version.minor, version.patch
        )
    }

    pub fn id_key(&self) -> String {
        Self::key(&self.language, &self.branch, &self.version)
    }
}
