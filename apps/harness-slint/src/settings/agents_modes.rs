//! Plain-language approval modes, unified status, and install command helpers for Settings › Agents.

use crate::ui::ModeChoice;
use slint::SharedString;

/// Unified status of an agent row (solves competing switch / auth / installed badges):
/// 0 Ready, 1 Sign in needed, 2 Paused, 3 Not installed, 4 Adapter missing.
pub(super) fn status_kind(installed: bool, adapter_missing: bool, enabled: bool, auth: i32) -> i32 {
    if !installed {
        return if adapter_missing { 4 } else { 3 };
    }
    if !enabled {
        return 2;
    }
    if auth == 1 {
        return 1;
    }
    0
}

/// Plain-language title and supporting description for an agent permission mode id.
pub(super) fn plain_mode(id: &str, raw_label: &str) -> (&'static str, &'static str) {
    match id.to_ascii_lowercase().as_str() {
        "" | "default" | "manual" | "ask" => (
            "Ask before changes",
            "Reviews file edits and terminal commands with you first.",
        ),
        "acceptedits" | "accept-edits" | "accept_edits" | "autoedit" | "auto-edit" => (
            "Edit files automatically",
            "Applies file edits right away; still asks before running commands.",
        ),
        "plan" => (
            "Plan only",
            "Reads your project and proposes a plan without changing files.",
        ),
        "read-only" | "readonly" | "read_only" => (
            "Read only",
            "Inspects files and answers questions without editing or running commands.",
        ),
        "workspace-write" | "workspace_write" | "workspace-access" | "workspaceaccess" => (
            "Edit inside workspace",
            "Edits files in the open workspace; asks before touching anything outside.",
        ),
        "auto-review" | "autoreview" | "auto_review" | "auto" => (
            "Auto approve safe actions",
            "Handles routine edits and checks automatically; asks on risky steps.",
        ),
        "full-access" | "fullaccess" | "full_access" | "bypasspermissions"
        | "bypass-permissions" | "bypass_permissions" | "yolo" | "dontask" | "dont-ask" => (
            "Full autonomy",
            "Runs edits and commands without pausing. Use only in trusted repos.",
        ),
        _ => {
            if raw_label.eq_ignore_ascii_case("default") {
                (
                    "Ask before changes",
                    "Reviews file edits and terminal commands with you first.",
                )
            } else {
                ("", "Starts new sessions in this mode.")
            }
        }
    }
}

fn is_default_mode(id: &str, label: &str) -> bool {
    id.is_empty() || id.eq_ignore_ascii_case("default") || label.eq_ignore_ascii_case("default")
}

/// Builds deduplicated plain-language mode radio choices from raw ACP modes.
// 修复：原来界面在每个 agent 模式列表前硬编码一个合成的 "Default"，而 agy 自己也上报了 "Default"，
// 导致出现两个 "Default"；现在先去重再标记推荐默认项，不再重复渲染。
pub(super) fn build_mode_choices(raw: &[(String, String)]) -> Vec<ModeChoice> {
    let mut out: Vec<ModeChoice> = Vec::new();
    let mut seen_ids: Vec<String> = Vec::new();
    let mut seen_default = false;
    for (id, label) in raw {
        let key = id.trim().to_ascii_lowercase();
        let is_def = is_default_mode(id.trim(), label.trim());
        if is_def && seen_default {
            continue;
        }
        if !key.is_empty() && seen_ids.contains(&key) {
            continue;
        }
        if is_def {
            seen_default = true;
        }
        if !key.is_empty() {
            seen_ids.push(key);
        }
        let (plain_title, desc) = plain_mode(id.trim(), label.trim());
        let title = if plain_title.is_empty() {
            label.trim()
        } else {
            plain_title
        };
        out.push(ModeChoice {
            id: SharedString::from(if is_def { "" } else { id.trim() }),
            title: SharedString::from(title),
            description: SharedString::from(desc),
            code: SharedString::from(if id.trim().is_empty() {
                "default"
            } else {
                id.trim()
            }),
            recommended: is_def,
        });
    }
    if !out.is_empty() && !out.iter().any(|c| c.recommended) {
        out.insert(
            0,
            ModeChoice {
                id: SharedString::new(),
                title: SharedString::from("Ask before changes"),
                description: SharedString::from(
                    "Reviews file edits and terminal commands with you first.",
                ),
                code: SharedString::from("default"),
                recommended: true,
            },
        );
    }
    out
}

/// Plain-language label of the currently selected mode for the overview summary line.
pub(super) fn summary_mode_label(raw: &[(String, String)], current: Option<&str>) -> String {
    let current = current.unwrap_or("").trim();
    if current.is_empty() {
        return "Ask before changes".to_string();
    }
    let raw_label = raw
        .iter()
        .find(|(id, _)| id.eq_ignore_ascii_case(current))
        .map_or(current, |(_, l)| l.as_str());
    let (plain, _) = plain_mode(current, raw_label);
    if plain.is_empty() {
        raw_label.to_string()
    } else {
        plain.to_string()
    }
}

/// Extracts a clean copyable install command for the not-installed view (empty if none).
pub(super) fn install_command(
    id: &str,
    adapter_package: Option<&str>,
    install_hint: Option<&str>,
) -> String {
    if let Some(pkg) = adapter_package.map(str::trim).filter(|p| !p.is_empty()) {
        return format!("npm install -g {pkg}");
    }
    if let Some(hint) = install_hint {
        for prefix in ["npm install -g ", "npm i -g "] {
            if let Some(rest) = hint.find(prefix).map(|i| &hint[i + prefix.len()..]) {
                let pkg = rest
                    .split(|c: char| c.is_whitespace() || c == ',' || c == ')' || c == ';')
                    .next()
                    .unwrap_or("");
                if !pkg.is_empty() {
                    return format!("npm install -g {pkg}");
                }
            }
        }
    }
    match id {
        "claude-code" => "npm install -g @agentclientprotocol/claude-agent-acp".to_string(),
        "codex" => "npm install -g @agentclientprotocol/codex-acp".to_string(),
        "command-code" => "npm install -g command-code".to_string(),
        _ => String::new(),
    }
}

/// Whether `SetupUi` can install this agent (or its missing adapter) directly in one click.
pub(super) fn can_one_click_install(id: &str, adapter_missing: bool) -> bool {
    if adapter_missing {
        return true;
    }
    let cli = match id {
        "claude-code" => "claude",
        "codex" => "codex",
        "agy" => "agy",
        other => other,
    };
    harness_agent_hub::setup::cli_downloadable(cli)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn agy_default_mode_is_not_duplicated() {
        let raw = vec![
            ("default".into(), "Default".into()),
            ("acceptEdits".into(), "Accept edits".into()),
            ("plan".into(), "Plan".into()),
        ];
        let choices = build_mode_choices(&raw);
        assert_eq!(choices.len(), 3);
        assert_eq!(choices.iter().filter(|c| c.recommended).count(), 1);
        assert_eq!(choices[0].id.as_str(), "");
        assert_eq!(choices[0].title.as_str(), "Ask before changes");
        assert_eq!(choices[0].code.as_str(), "default");
        assert_eq!(choices[1].title.as_str(), "Edit files automatically");
        assert_eq!(choices[2].title.as_str(), "Plan only");
    }

    #[test]
    fn duplicate_default_entries_collapse_to_one() {
        let raw = vec![
            (String::new(), "Default".into()),
            ("default".into(), "Default".into()),
            ("plan".into(), "Plan".into()),
        ];
        let choices = build_mode_choices(&raw);
        assert_eq!(choices.len(), 2);
        assert!(choices[0].recommended);
    }

    #[test]
    fn unified_status_replaces_competing_signals() {
        assert_eq!(status_kind(true, false, true, 0), 0); // Ready
        assert_eq!(status_kind(true, false, true, 1), 1); // Sign in needed
        assert_eq!(status_kind(true, false, false, 0), 2); // Paused even if signed in
        assert_eq!(status_kind(false, false, true, 1), 3); // Not installed
        assert_eq!(status_kind(false, true, true, 0), 4); // Adapter missing
    }

    #[test]
    fn extracts_install_command_from_hint_or_package() {
        assert_eq!(
            install_command(
                "claude-code",
                Some("@agentclientprotocol/claude-agent-acp"),
                None
            ),
            "npm install -g @agentclientprotocol/claude-agent-acp"
        );
        assert_eq!(
            install_command(
                "command-code",
                None,
                Some("install Command Code: npm i -g command-code, then sign in")
            ),
            "npm install -g command-code"
        );
    }
}
