//! Language identity and compatibility.

use std::fmt;

use serde::{Deserialize, Serialize};
use surrealdb::types::SurrealValue;

/// How an SLP relates to the living language.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, SurrealValue)]
#[serde(rename_all = "lowercase")]
pub enum ChangeClass {
    /// Non-conflicting addition (new root, extra slot value, process docs).
    #[default]
    Additive,
    /// Breaks previous utterances or meaning of the **same** identity.
    Incompatible,
    /// New language identity. Resets the version line.
    Generation,
}

impl ChangeClass {
    pub fn as_str(self) -> &'static str {
        match self {
            ChangeClass::Additive => "additive",
            ChangeClass::Incompatible => "incompatible",
            ChangeClass::Generation => "generation",
        }
    }

    pub fn breaks_living_corpus(self) -> bool {
        matches!(self, ChangeClass::Incompatible | ChangeClass::Generation)
    }
}

impl fmt::Display for ChangeClass {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.pad(self.as_str())
    }
}

/// Living language: identity plus a three-part version inside that identity.
///
/// Examples: `kernel-0@0.1.0`, `mylang@1.0.0`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, SurrealValue)]
pub struct LanguageVersion {
    pub identity: String,
    pub major: i64,
    pub minor: i64,
    pub patch: i64,
}

impl LanguageVersion {
    pub fn new(identity: impl Into<String>, major: i64, minor: i64, patch: i64) -> Self {
        Self {
            identity: identity.into(),
            major,
            minor,
            patch,
        }
    }

    pub fn bump(&self, class: ChangeClass, language: &str) -> Self {
        match class {
            ChangeClass::Additive => Self {
                identity: self.identity.clone(),
                major: self.major,
                minor: self.minor + 1,
                patch: 0,
            },
            ChangeClass::Incompatible => Self {
                identity: self.identity.clone(),
                major: self.major + 1,
                minor: 0,
                patch: 0,
            },
            ChangeClass::Generation => Self::new(language, 1, 0, 0),
        }
    }
}

impl fmt::Display for LanguageVersion {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{}@{}.{}.{}",
            self.identity, self.major, self.minor, self.patch
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bumps() {
        let v = LanguageVersion::new("demo", 0, 1, 0);
        assert_eq!(
            v.bump(ChangeClass::Additive, "demo").to_string(),
            "demo@0.2.0"
        );
        assert_eq!(
            v.bump(ChangeClass::Incompatible, "demo").to_string(),
            "demo@1.0.0"
        );
        assert_eq!(
            v.bump(ChangeClass::Generation, "next").to_string(),
            "next@1.0.0"
        );
    }
}
