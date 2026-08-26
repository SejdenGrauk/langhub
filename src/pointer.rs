//! Paths into an SLP document (revision snapshot).
//!
//! Accepts a JSON Pointer (`/delta/add_root/0`) or a dotted path
//! (`delta.add_root.0`). A `meta.` prefix is stripped so callers can
//! address the public `Proposal` shape while snapshots are stored flat.
//!
//! Array steps may be a numeric index or `id=SAY` / `name=agent` to pick
//! the object whose `id` or `name` field matches — stable across inserts.

use serde_json::Value;

pub fn canonicalize(path: &str) -> String {
    let p = path.trim();
    if p.is_empty() {
        return String::new();
    }
    let pointer = if p.starts_with('/') {
        p.to_string()
    } else {
        format!("/{}", p.replace('.', "/"))
    };
    if pointer == "/meta" {
        String::new()
    } else if let Some(rest) = pointer.strip_prefix("/meta/") {
        format!("/{rest}")
    } else {
        pointer
    }
}

pub fn resolve<'a>(doc: &'a Value, path: &str) -> Option<&'a Value> {
    let mut cur = doc;
    for seg in segments(path) {
        cur = step(cur, &seg)?;
    }
    Some(cur)
}

pub fn quote_value(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        other => other.to_string(),
    }
}

fn segments(path: &str) -> Vec<String> {
    let original = path.trim();
    let pointer = canonicalize(original);
    let body = match pointer.strip_prefix('/') {
        Some(rest) => rest,
        None => pointer.as_str(),
    };
    if body.is_empty() {
        return Vec::new();
    }
    body.split('/')
        .map(|seg| {
            if original.starts_with('/') {
                unescape_pointer(seg)
            } else {
                seg.to_string()
            }
        })
        .collect()
}

fn unescape_pointer(seg: &str) -> String {
    seg.replace("~1", "/").replace("~0", "~")
}

fn step<'a>(cur: &'a Value, seg: &str) -> Option<&'a Value> {
    if let Some(want) = seg.strip_prefix("id=") {
        return pick_array(cur, "id", want);
    }
    if let Some(want) = seg.strip_prefix("name=") {
        return pick_array(cur, "name", want);
    }
    if let Ok(i) = seg.parse::<usize>() {
        if let Some(arr) = cur.as_array() {
            return arr.get(i);
        }
    }
    cur.get(seg)
}

fn pick_array<'a>(cur: &'a Value, field: &str, want: &str) -> Option<&'a Value> {
    cur.as_array()?
        .iter()
        .find(|el| el.get(field).and_then(Value::as_str) == Some(want))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn sample() -> Value {
        json!({
            "title": "Kernel-0: add SAY root",
            "notes": "Unapplied fixture",
            "delta": {
                "add_root": [
                    { "id": "SEE", "form": "kas", "gloss": "see" },
                    { "id": "SAY", "form": "nat", "gloss": "say" }
                ]
            }
        })
    }

    #[test]
    fn dotted_and_pointer() {
        let doc = sample();
        assert_eq!(
            resolve(&doc, "title").and_then(Value::as_str),
            Some("Kernel-0: add SAY root")
        );
        assert_eq!(
            resolve(&doc, "/delta/add_root/1/form").and_then(Value::as_str),
            Some("nat")
        );
        assert_eq!(
            resolve(&doc, "delta.add_root.id=SAY.form").and_then(Value::as_str),
            Some("nat")
        );
        assert_eq!(
            resolve(&doc, "meta.title").and_then(Value::as_str),
            Some("Kernel-0: add SAY root")
        );
    }

    #[test]
    fn canonicalize_strips_meta() {
        assert_eq!(canonicalize("delta.add_root.0"), "/delta/add_root/0");
        assert_eq!(canonicalize("/meta/title"), "/title");
        assert_eq!(canonicalize("meta.notes"), "/notes");
        assert_eq!(canonicalize(""), "");
    }

    #[test]
    fn missing_path() {
        let doc = sample();
        assert!(resolve(&doc, "delta.add_role.0").is_none());
        assert!(resolve(&doc, "delta.add_root.id=GIVE").is_none());
    }
}
