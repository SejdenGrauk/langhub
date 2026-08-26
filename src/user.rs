//! Hub accounts. Passwords are hashed; the public `User` never carries a hash.

use argon2::password_hash::{PasswordHash, PasswordHasher, PasswordVerifier, SaltString};
use argon2::Argon2;
use serde::{Deserialize, Serialize};

use crate::ProposalError;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    #[default]
    User,
    Maintainer,
}

impl Role {
    pub fn as_str(self) -> &'static str {
        match self {
            Role::User => "user",
            Role::Maintainer => "maintainer",
        }
    }

    pub fn is_maintainer(self) -> bool {
        matches!(self, Role::Maintainer)
    }
}

impl std::fmt::Display for Role {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.pad(self.as_str())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct User {
    pub username: String,
    #[serde(default)]
    pub display_name: String,
    #[serde(default)]
    pub role: Role,
    #[serde(default)]
    pub created: String,
}

impl User {
    pub fn can_edit_proposal(&self, author: &str, disposition_draft: bool) -> bool {
        self.role.is_maintainer() || (disposition_draft && self.username == author)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct UserRow {
    #[serde(default)]
    pub username: String,
    #[serde(default)]
    pub display_name: String,
    #[serde(default)]
    pub role: Role,
    #[serde(default)]
    pub created: String,
    #[serde(default)]
    pub password_hash: String,
}

impl UserRow {
    pub fn into_user(self) -> User {
        let display_name = if self.display_name.is_empty() {
            self.username.clone()
        } else {
            self.display_name
        };
        User {
            username: self.username,
            display_name,
            role: self.role,
            created: self.created,
        }
    }
}

pub fn validate_username(raw: &str) -> Result<&str, ProposalError> {
    let s = raw.trim();
    if s.len() < 2 || s.len() > 32 {
        return Err(ProposalError::Message(
            "username must be 2–32 characters".into(),
        ));
    }
    let mut chars = s.chars();
    let Some(first) = chars.next() else {
        return Err(ProposalError::Message("username is empty".into()));
    };
    if !first.is_ascii_alphabetic() {
        return Err(ProposalError::Message(
            "username must start with a letter".into(),
        ));
    }
    if !chars.all(|c| c.is_ascii_alphanumeric() || c == '_') {
        return Err(ProposalError::Message(
            "username may only contain letters, digits, and _".into(),
        ));
    }
    Ok(s)
}

pub fn hash_password(password: &str) -> Result<String, ProposalError> {
    if password.len() < 8 {
        return Err(ProposalError::Message(
            "password must be at least 8 characters".into(),
        ));
    }
    let salt = SaltString::generate(&mut argon2::password_hash::rand_core::OsRng);
    Argon2::default()
        .hash_password(password.as_bytes(), &salt)
        .map(|h| h.to_string())
        .map_err(|e| ProposalError::Message(format!("password hash: {e}")))
}

pub fn verify_password(password: &str, hash: &str) -> bool {
    let Ok(parsed) = PasswordHash::new(hash) else {
        return false;
    };
    Argon2::default()
        .verify_password(password.as_bytes(), &parsed)
        .is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn username_rules() {
        assert!(validate_username("ab").is_ok());
        assert!(validate_username("A_b1").is_ok());
        assert!(validate_username("a").is_err());
        assert!(validate_username("1abc").is_err());
        assert!(validate_username("has-dash").is_err());
    }

    #[test]
    fn password_roundtrip() {
        let h = hash_password("correct-horse").unwrap();
        assert!(verify_password("correct-horse", &h));
        assert!(!verify_password("wrong", &h));
        assert!(hash_password("short").is_err());
    }
}
