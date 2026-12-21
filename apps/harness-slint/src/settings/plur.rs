//! Settings › General › Conversation "PLUR memory hooks": the PLUR CLI (`npx @plur-ai/cli hook-*`) hooks in
//! the `settings.json` of every Claude Code account Harness runs (`<home>/accounts/<id>/`).
//!
//! Off moves them into `<account>/harness-disabled-hooks.json`; on puts them back. Each hook runs on every
//! prompt, tool call and stop (the Stop hook can even make the agent run another turn), so off saves time
//! and plan usage. Claude Code reads hooks when it starts: running sessions keep the old set.

use std::path::{Path, PathBuf};

use harness_settings::json::{OMap, OValue};
use serde_json::{json, Value};

/// File the disabled hooks are kept in, next to the account's `settings.json`.
const STASH: &str = "harness-disabled-hooks.json";
/// Marks a PLUR hook command.
const PLUR: &str = "@plur-ai/cli";

/// Applies the switch to every account, once per change (and once after start).
pub(super) fn sync(on: bool) {
    thread_local!(static LAST: std::cell::Cell<Option<bool>> = const { std::cell::Cell::new(None) });
    if LAST.with(|c| c.replace(Some(on))) == Some(on) {
        return;
    }
    let root = crate::startup::harness_home().join("accounts");
    std::thread::spawn(move || {
        for dir in accounts(&root) {
            let done = if on { restore(&dir) } else { stash(&dir) };
            if let Err(error) = done {
                eprintln!("harness-slint: PLUR hooks in {}: {error}", dir.display());
            }
        }
    });
}

fn accounts(root: &Path) -> Vec<PathBuf> {
    std::fs::read_dir(root)
        .map(|entries| {
            entries
                .filter_map(Result::ok)
                .map(|e| e.path())
                .filter(|p| p.join("settings.json").is_file())
                .collect()
        })
        .unwrap_or_default()
}

fn load(path: &Path) -> Result<(OValue, String), String> {
    let text = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
    let indent = harness_settings::json::detect_indent(&text);
    Ok((OValue::parse(&text).map_err(|e| e.to_string())?, indent))
}

/// Writes through a temporary file so a crash never leaves half a `settings.json`.
fn save(path: &Path, text: &str) -> Result<(), String> {
    let tmp = path.with_extension("json.harness-tmp");
    std::fs::write(&tmp, text).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, path).map_err(|e| e.to_string())
}

fn is_plur(hook: &OValue) -> bool {
    hook.as_object()
        .and_then(|h| h.get("command"))
        .and_then(OValue::as_str)
        .is_some_and(|c| c.contains(PLUR))
}

/// Takes the PLUR hooks out of `settings`: `[{event, matcher, hook}]`.
fn take(settings: &mut OValue) -> Vec<Value> {
    let mut taken = Vec::new();
    let Some(events) = settings
        .as_object_mut()
        .and_then(|r| r.get_mut("hooks"))
        .and_then(OValue::as_object_mut)
    else {
        return taken;
    };
    let names: Vec<String> = events.keys().map(str::to_owned).collect();
    for event in names {
        let Some(OValue::Array(groups)) = events.get_mut(&event) else {
            continue;
        };
        for group in groups.iter_mut() {
            let Some(g) = group.as_object_mut() else {
                continue;
            };
            let matcher = g.get("matcher").and_then(OValue::as_str).map(str::to_owned);
            let Some(OValue::Array(hooks)) = g.get_mut("hooks") else {
                continue;
            };
            for hook in hooks.iter().filter(|h| is_plur(h)) {
                taken.push(json!({"event": event, "matcher": matcher, "hook": hook.to_json()}));
            }
            hooks.retain(|h| !is_plur(h));
        }
        groups.retain(|g| {
            g.as_object()
                .and_then(|g| g.get("hooks"))
                .is_some_and(|h| !matches!(h, OValue::Array(a) if a.is_empty()))
        });
        if groups.is_empty() {
            events.remove(&event);
        }
    }
    taken
}

/// Puts stashed hooks back, each into the group with its matcher (made when missing).
fn put(settings: &mut OValue, stashed: &[Value]) {
    let Some(root) = settings.as_object_mut() else {
        return;
    };
    let events = root.object_mut("hooks");
    for entry in stashed {
        let (Some(event), Some(hook)) = (entry["event"].as_str(), entry.get("hook")) else {
            continue;
        };
        let matcher = entry["matcher"].as_str();
        if !matches!(events.get(event), Some(OValue::Array(_))) {
            events.insert(event, OValue::Array(Vec::new()));
        }
        let Some(OValue::Array(groups)) = events.get_mut(event) else {
            continue;
        };
        let same = |g: &OValue| {
            g.as_object()
                .and_then(|g| g.get("matcher"))
                .and_then(OValue::as_str)
                == matcher
        };
        if !groups.iter().any(same) {
            let mut group = OMap::new();
            if let Some(m) = matcher {
                group.insert("matcher", OValue::String(m.to_owned()));
            }
            group.insert("hooks", OValue::Array(Vec::new()));
            groups.push(OValue::Object(group));
        }
        if let Some(OValue::Array(hooks)) = groups
            .iter_mut()
            .find(|g| same(g))
            .and_then(OValue::as_object_mut)
            .and_then(|g| g.get_mut("hooks"))
        {
            hooks.push(OValue::from_json(hook.clone()));
        }
    }
}

fn stash(dir: &Path) -> Result<(), String> {
    let path = dir.join("settings.json");
    let (mut settings, indent) = load(&path)?;
    let taken = take(&mut settings);
    if taken.is_empty() {
        return Ok(());
    }
    let stash = dir.join(STASH);
    let mut all: Vec<Value> = std::fs::read_to_string(&stash)
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default();
    all.extend(taken);
    // 先写备份再改 settings.json：中途失败也不会丢掉用户的 hook。
    save(
        &stash,
        &serde_json::to_string_pretty(&all).map_err(|e| e.to_string())?,
    )?;
    save(&path, &settings.to_pretty(&indent, true))
}

fn restore(dir: &Path) -> Result<(), String> {
    let stash = dir.join(STASH);
    let Ok(text) = std::fs::read_to_string(&stash) else {
        return Ok(());
    };
    let stashed: Vec<Value> = serde_json::from_str(&text).map_err(|e| e.to_string())?;
    let path = dir.join("settings.json");
    let (mut settings, indent) = load(&path)?;
    put(&mut settings, &stashed);
    save(&path, &settings.to_pretty(&indent, true))?;
    std::fs::remove_file(&stash).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]
    use super::*;

    const SETTINGS: &str = r#"{"model":"opus","hooks":{"Stop":[{"hooks":[{"type":"command","command":"orca.cmd"}]},{"matcher":"*","hooks":[{"type":"command","command":"npx @plur-ai/cli hook-learn-check"}]}],"SessionEnd":[{"hooks":[{"type":"command","command":"npx @plur-ai/cli hook-session-end"}]}]}}"#;

    #[test]
    fn plur_hooks_go_away_and_come_back() {
        let dir = std::env::temp_dir().join(format!("harness-plur-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("settings.json");
        std::fs::write(&path, SETTINGS).unwrap();
        stash(&dir).unwrap();
        let off = std::fs::read_to_string(&path).unwrap();
        assert!(!off.contains(PLUR) && off.contains("orca.cmd") && !off.contains("SessionEnd"));
        assert!(dir.join(STASH).is_file());
        restore(&dir).unwrap();
        let on = std::fs::read_to_string(&path).unwrap();
        assert!(on.contains("hook-learn-check") && on.contains("hook-session-end"));
        assert!(!dir.join(STASH).exists());
        let back = OValue::parse(&on).unwrap().to_json();
        assert_eq!(back["hooks"]["Stop"][1]["matcher"], "*");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
