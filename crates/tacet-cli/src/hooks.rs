use serde_json::{Map, Value, json};
use std::path::{Path, PathBuf};

const HOOK_EVENTS: &[&str] = &["SessionStart", "UserPromptSubmit"];
const HOOK_MARKER: &str = "hook-check";

pub fn default_claude_settings_path() -> PathBuf {
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/tmp"));
    home.join(".claude/settings.json")
}

pub fn is_hook_installed(settings_path: &Path) -> bool {
    let Ok(raw) = std::fs::read_to_string(settings_path) else {
        return false;
    };
    let Ok(val) = serde_json::from_str::<Value>(&raw) else {
        return false;
    };
    let Some(hooks) = val.get("hooks").and_then(Value::as_object) else {
        return false;
    };
    HOOK_EVENTS.iter().all(|ev| {
        hooks
            .get(*ev)
            .and_then(Value::as_array)
            .is_some_and(|arr| arr.iter().any(is_tacet_hook_group))
    })
}

/// Idempotently installs Tacet's Fail-Closed pre-prompt hooks (`SessionStart` & `UserPromptSubmit`)
/// into `~/.claude/settings.json` without clobbering any existing user settings or hooks.
pub fn install_claude_hooks(settings_path: &Path, tacet_bin: &str) -> Result<String, String> {
    if let Some(parent) = settings_path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("failed to create {}: {e}", parent.display()))?;
    }

    let mut root: Value = if settings_path.exists() {
        let raw = std::fs::read_to_string(settings_path)
            .map_err(|e| format!("failed to read {}: {e}", settings_path.display()))?;
        // Keep a safety backup before modifying user's Claude settings.
        let backup = settings_path.with_extension("json.tacet.bak");
        let _ = std::fs::write(&backup, &raw);
        if raw.trim().is_empty() {
            json!({})
        } else {
            serde_json::from_str(&raw)
                .map_err(|e| format!("invalid JSON in {}: {e}", settings_path.display()))?
        }
    } else {
        json!({})
    };

    let obj = root
        .as_object_mut()
        .ok_or_else(|| "Claude settings.json root must be a JSON object".to_string())?;

    let hooks_val = obj
        .entry("hooks")
        .or_insert_with(|| Value::Object(Map::new()));
    let hooks_obj = hooks_val
        .as_object_mut()
        .ok_or_else(|| "`hooks` field in settings.json must be a JSON object".to_string())?;

    let command = format!("{tacet_bin} hook-check");
    let new_entry = json!({
        "hooks": [
            {
                "type": "command",
                "command": command
            }
        ]
    });

    for event in HOOK_EVENTS {
        let list_val = hooks_obj
            .entry((*event).to_string())
            .or_insert_with(|| Value::Array(Vec::new()));
        let list = list_val
            .as_array_mut()
            .ok_or_else(|| format!("`hooks.{event}` must be a JSON array"))?;
        // Replace any prior Tacet entry so binary path stays current.
        list.retain(|item| !is_tacet_hook_group(item));
        list.push(new_entry.clone());
    }

    let pretty = serde_json::to_string_pretty(&root).map_err(|e| e.to_string())?;
    let tmp = settings_path.with_extension("json.tmp");
    std::fs::write(&tmp, format!("{pretty}\n"))
        .map_err(|e| format!("failed to write temp settings: {e}"))?;
    std::fs::rename(&tmp, settings_path)
        .map_err(|e| format!("failed to update {}: {e}", settings_path.display()))?;

    Ok(format!(
        "Installed Tacet pre-prompt hooks (SessionStart, UserPromptSubmit) in {}",
        settings_path.display()
    ))
}

pub fn uninstall_claude_hooks(settings_path: &Path) -> Result<String, String> {
    if !settings_path.exists() {
        return Ok("Claude settings.json not found; nothing to remove.".into());
    }
    let raw = std::fs::read_to_string(settings_path)
        .map_err(|e| format!("failed to read {}: {e}", settings_path.display()))?;
    let mut root: Value = serde_json::from_str(&raw)
        .map_err(|e| format!("invalid JSON in {}: {e}", settings_path.display()))?;

    if let Some(hooks_obj) = root.get_mut("hooks").and_then(Value::as_object_mut) {
        for event in HOOK_EVENTS {
            if let Some(list) = hooks_obj.get_mut(*event).and_then(Value::as_array_mut) {
                list.retain(|item| !is_tacet_hook_group(item));
            }
        }
    }

    let pretty = serde_json::to_string_pretty(&root).map_err(|e| e.to_string())?;
    let tmp = settings_path.with_extension("json.tmp");
    std::fs::write(&tmp, format!("{pretty}\n")).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, settings_path).map_err(|e| e.to_string())?;

    Ok(format!(
        "Removed Tacet hooks from {}",
        settings_path.display()
    ))
}

fn is_tacet_hook_group(val: &Value) -> bool {
    val.get("hooks")
        .and_then(Value::as_array)
        .is_some_and(|arr| {
            arr.iter().any(|h| {
                h.get("command")
                    .and_then(Value::as_str)
                    .is_some_and(|c| c.contains("tacet") && c.contains(HOOK_MARKER))
            })
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn installs_idempotently_and_preserves_existing_claude_settings() {
        let dir = std::env::temp_dir().join(format!("tacet-hook-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = dir.join("settings.json");
        let _ = std::fs::create_dir_all(&dir);
        let initial = json!({
            "theme": "dark",
            "hooks": {
                "SessionStart": [
                    { "hooks": [{ "type": "command", "command": "echo existing" }] }
                ]
            }
        });
        assert!(std::fs::write(&path, initial.to_string()).is_ok());

        assert!(!is_hook_installed(&path));
        assert!(install_claude_hooks(&path, "tacet").is_ok());
        assert!(is_hook_installed(&path));

        // Second install is idempotent (no duplicate Tacet entries) and keeps existing hook.
        assert!(install_claude_hooks(&path, "/Users/me/.local/bin/tacet").is_ok());
        let parsed: Value =
            serde_json::from_str(&std::fs::read_to_string(&path).unwrap_or_default())
                .unwrap_or_default();
        assert_eq!(parsed["theme"], "dark");
        let ss = parsed["hooks"]["SessionStart"]
            .as_array()
            .map(Vec::len)
            .unwrap_or(0);
        assert_eq!(ss, 2);

        assert!(uninstall_claude_hooks(&path).is_ok());
        assert!(!is_hook_installed(&path));
        let after: Value =
            serde_json::from_str(&std::fs::read_to_string(&path).unwrap_or_default())
                .unwrap_or_default();
        let ss_after = after["hooks"]["SessionStart"]
            .as_array()
            .map(Vec::len)
            .unwrap_or(0);
        assert_eq!(ss_after, 1);

        let _ = std::fs::remove_dir_all(&dir);
    }
}
