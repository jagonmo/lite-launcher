//! LiteLauncher's own record of when each game was launched (`state.json`, next to `games.json`).
//! Powers "Continue playing" even when the platform does not report the date (Epic, manual).

use serde_json::{json, Value};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

fn path() -> PathBuf {
    crate::platform::config_dir_in_use().join("state.json")
}

fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

pub fn load_played_from(file: &Path) -> HashMap<String, i64> {
    let Ok(text) = fs::read_to_string(file) else {
        return HashMap::new();
    };
    let Ok(v) = serde_json::from_str::<Value>(&text) else {
        return HashMap::new();
    };
    v.get("played")
        .and_then(Value::as_object)
        .map(|m| {
            m.iter()
                .filter_map(|(k, t)| t.as_i64().map(|t| (k.clone(), t)))
                .collect()
        })
        .unwrap_or_default()
}

pub fn record_played_in(file: &Path, id: &str, when: i64) {
    let mut root = fs::read_to_string(file)
        .ok()
        .and_then(|t| serde_json::from_str::<Value>(&t).ok())
        .filter(Value::is_object)
        .unwrap_or_else(|| json!({}));
    let obj = root.as_object_mut().expect("is an object");
    let played = obj.entry("played").or_insert_with(|| json!({}));
    if !played.is_object() {
        *played = json!({});
    }
    played[id] = json!(when);
    if let Some(dir) = file.parent() {
        let _ = fs::create_dir_all(dir);
    }
    if let Ok(text) = serde_json::to_string_pretty(&root) {
        let _ = fs::write(file, text + "\n");
    }
}

pub fn load_played() -> HashMap<String, i64> {
    load_played_from(&path())
}

pub fn record_played(id: &str) {
    record_played_in(&path(), id, now());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn records_and_reads() {
        let dir = std::env::temp_dir().join(format!("ll_state_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let f = dir.join("state.json");
        assert!(load_played_from(&f).is_empty());
        record_played_in(&f, "steam:620", 100);
        record_played_in(&f, "pc:x.exe", 200);
        record_played_in(&f, "steam:620", 300);
        let m = load_played_from(&f);
        assert_eq!(m.get("steam:620"), Some(&300));
        assert_eq!(m.get("pc:x.exe"), Some(&200));
        fs::write(&f, "{ roto").unwrap();
        assert!(load_played_from(&f).is_empty());
        record_played_in(&f, "a", 1); // recovers from a broken file
        assert_eq!(load_played_from(&f).get("a"), Some(&1));
        let _ = fs::remove_dir_all(&dir);
    }
}
