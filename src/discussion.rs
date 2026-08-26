//! Comments, revisions, and events on an SLP.
//!
//! Record links live in the database (`slp`, `revision`, `parent_ref`).
//! These structs keep the bare ids the CLI and prover use.

use std::collections::{HashMap, HashSet};

use serde::de::Deserializer;
use serde::{Deserialize, Serialize};

use crate::pointer;
use crate::schema;

#[derive(Debug, Clone, Default)]
pub struct CommentOpts<'a> {
    /// Reply to this comment id (same SLP).
    pub parent: Option<&'a str>,
    /// Path into the SLP document (`delta.add_root.id=SAY`, `/notes`, …).
    pub path: Option<&'a str>,
    /// Pin to this revision number. None = latest (or inherit from parent).
    pub rev: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Comment {
    #[serde(default, deserialize_with = "deser_id")]
    pub id: String,
    #[serde(default, deserialize_with = "deser_id")]
    pub slp_id: String,
    #[serde(default, deserialize_with = "deser_id")]
    pub revision_id: String,
    #[serde(default)]
    pub rev_n: i64,
    #[serde(default, deserialize_with = "deser_opt_id")]
    pub parent: Option<String>,
    #[serde(default)]
    pub path: Option<String>,
    #[serde(default)]
    pub quote: Option<String>,
    pub author: String,
    pub body: String,
    #[serde(default)]
    pub at: serde_json::Value,
    /// Computed: quoted part no longer matches the living SLP.
    #[serde(default, skip_serializing)]
    pub outdated: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Revision {
    #[serde(default, deserialize_with = "deser_id")]
    pub id: String,
    #[serde(default, deserialize_with = "deser_id")]
    pub slp_id: String,
    #[serde(default)]
    pub n: i64,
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
    #[serde(default, deserialize_with = "deser_id")]
    pub slp_id: String,
    pub kind: String,
    #[serde(default)]
    pub ok: Option<bool>,
    #[serde(default)]
    pub at: serde_json::Value,
    #[serde(default)]
    pub detail: serde_json::Value,
}

pub fn comment_threads(comments: Vec<Comment>) -> Vec<(Comment, Vec<Comment>)> {
    let ids: HashSet<String> = comments.iter().map(|c| c.id.clone()).collect();
    let mut children: HashMap<String, Vec<usize>> = HashMap::new();
    let mut roots = Vec::new();
    for (i, c) in comments.iter().enumerate() {
        match c.parent.as_deref() {
            Some(p) if ids.contains(p) => {
                children.entry(p.to_string()).or_default().push(i);
            }
            _ => roots.push(i),
        }
    }
    fn walk(
        idx: usize,
        comments: &[Comment],
        children: &HashMap<String, Vec<usize>>,
        acc: &mut Vec<Comment>,
    ) {
        if let Some(kids) = children.get(&comments[idx].id) {
            for &k in kids {
                acc.push(comments[k].clone());
                walk(k, comments, children, acc);
            }
        }
    }
    roots
        .into_iter()
        .map(|i| {
            let mut replies = Vec::new();
            walk(i, &comments, &children, &mut replies);
            (comments[i].clone(), replies)
        })
        .collect()
}

pub fn mark_outdated(comments: &mut [Comment], current: &serde_json::Value) {
    for c in comments.iter_mut() {
        c.outdated = match (c.path.as_deref(), c.quote.as_deref()) {
            (Some(path), Some(quote)) => match pointer::resolve(current, path) {
                Some(v) => pointer::quote_value(v) != quote,
                None => true,
            },
            _ => false,
        };
    }
}

pub(crate) fn record_key(v: &serde_json::Value) -> Option<String> {
    match v {
        serde_json::Value::Null => None,
        serde_json::Value::String(s) => Some(strip_table(s)),
        serde_json::Value::Number(n) => Some(n.to_string()),
        serde_json::Value::Object(m) => {
            if let Some(key) = m
                .get("key")
                .or_else(|| m.get("id"))
                .or_else(|| m.get("String"))
            {
                record_key(key)
            } else {
                None
            }
        }
        _ => None,
    }
}

fn strip_table(s: &str) -> String {
    let s = s.trim();
    for t in schema::TABLES {
        let bracket = format!("{t}:⟨");
        if let Some(rest) = s.strip_prefix(&bracket) {
            return rest.trim_end_matches('⟩').to_string();
        }
        let prefix = format!("{t}:");
        if let Some(rest) = s.strip_prefix(&prefix) {
            return rest
                .trim_matches(|c| c == '⟨' || c == '⟩' || c == '‹' || c == '›')
                .to_string();
        }
    }
    s.trim_matches(|c| c == '⟨' || c == '⟩' || c == '‹' || c == '›')
        .to_string()
}

fn deser_id<'de, D: Deserializer<'de>>(d: D) -> Result<String, D::Error> {
    Ok(record_key(&serde_json::Value::deserialize(d)?).unwrap_or_default())
}

fn deser_opt_id<'de, D: Deserializer<'de>>(d: D) -> Result<Option<String>, D::Error> {
    let v = Option::<serde_json::Value>::deserialize(d)?;
    Ok(v.and_then(|v| record_key(&v)).filter(|s| !s.is_empty()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_record_strings() {
        assert_eq!(
            record_key(&serde_json::json!("slp:⟨SLP-0001⟩")).as_deref(),
            Some("SLP-0001")
        );
        assert_eq!(
            record_key(&serde_json::json!("comment:abc123")).as_deref(),
            Some("abc123")
        );
        assert_eq!(
            record_key(&serde_json::json!("branch:kernel-0:main")).as_deref(),
            Some("kernel-0:main")
        );
        assert_eq!(
            record_key(&serde_json::json!("SLP-0002")).as_deref(),
            Some("SLP-0002")
        );
    }
}
