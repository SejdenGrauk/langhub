//! Index SLP tags in a spec snapshot (JSON from the hub).

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SpecAtom {
    pub path: String,
    pub slp: String,
    pub file: String,
}

#[derive(Debug, Clone)]
pub struct SpecIndex {
    pub atoms: Vec<SpecAtom>,
}

impl SpecIndex {
    pub fn from_json(spec: &serde_json::Value) -> Self {
        let mut atoms = Vec::new();
        walk_json("", spec, "snapshot", &mut atoms);
        atoms.sort_by(|a, b| a.file.cmp(&b.file).then(a.path.cmp(&b.path)));
        Self { atoms }
    }

    pub fn find(&self, query: &str) -> Vec<&SpecAtom> {
        let q = query.replace('\\', "/");
        self.atoms
            .iter()
            .filter(|a| a.path == q || a.path.ends_with(&q) || a.file.contains(&q))
            .collect()
    }
}

fn walk_json(prefix: &str, value: &serde_json::Value, file: &str, atoms: &mut Vec<SpecAtom>) {
    let serde_json::Value::Object(map) = value else {
        return;
    };
    if let Some(slp) = map.get("slp").and_then(|v| v.as_str()) {
        let recorded = if prefix.is_empty() {
            "meta".to_string()
        } else {
            prefix.to_string()
        };
        atoms.push(SpecAtom {
            path: recorded,
            slp: slp.to_string(),
            file: file.to_string(),
        });
    }
    for (k, v) in map {
        if k == "slp" {
            continue;
        }
        let child = if prefix.is_empty() {
            k.clone()
        } else {
            format!("{prefix}.{k}")
        };
        walk_json(&child, v, file, atoms);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn indexes_json_slp_tags() {
        let spec = serde_json::json!({
            "slots": {
                "role": {
                    "slp": "SLP-0001",
                    "values": { "agent": { "exponent": "a", "slp": "SLP-0001" } }
                }
            }
        });
        let idx = SpecIndex::from_json(&spec);
        assert!(idx.atoms.iter().any(|a| a.slp == "SLP-0001"));
        assert!(!idx.find("slots.role.values.agent").is_empty());
    }
}
