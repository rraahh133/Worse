//! Agent versions of the scripted core: one agent in every state, for Settings › Agent updates.

use harness_core_api::agent_store::{AgentUpdate, AgentUpdateState, AgentUpdates, OldAgentCopy};
use harness_core_api::{AgentId, AgentStoreOp};

fn agent(id: &str, name: &str, versions: (&str, &str), state: AgentUpdateState) -> AgentUpdate {
    let some = |text: &str| (!text.is_empty()).then(|| text.to_owned());
    AgentUpdate {
        id: AgentId::new(id),
        name: name.to_owned(),
        installed: some(versions.0),
        latest: some(versions.1),
        state,
        detail: match state {
            AgentUpdateState::Working => some("Downloading, 46%"),
            AgentUpdateState::Failed => {
                some("The new version did not start, so version 1.4.0 stays.")
            }
            _ => None,
        },
        place: (state != AgentUpdateState::NotInstalled).then(|| {
            format!(
                "C:\\Users\\demo\\.harness\\tools\\acp\\{id}\\{}",
                versions.0
            )
        }),
        source: match state {
            AgentUpdateState::Manual => String::new(),
            _ => format!("npm, @demo/{id}"),
        },
    }
}

/// `None` when `op` is not about updates.
pub(super) fn answer(op: &AgentStoreOp) -> Option<AgentUpdates> {
    use AgentUpdateState as S;
    let removed = match op {
        AgentStoreOp::Updates | AgentStoreOp::CheckUpdates | AgentStoreOp::Update { .. } => false,
        AgentStoreOp::RemoveOldCopies => true,
        _ => return None,
    };
    Some(AgentUpdates {
        automatic: true,
        last_check: std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .ok()
            .and_then(|now| i64::try_from(now.as_secs()).ok())
            .map(|now| now - 2 * 60 * 60 - 60),
        agents: vec![
            agent(
                "claude-code",
                "Claude Code",
                ("0.120.1", "0.120.1"),
                S::UpToDate,
            ),
            agent("codex", "Codex", ("2.8.0", "2.18.0"), S::Available),
            agent("agy", "Antigravity", ("1.5.24", "1.6.7"), S::Working),
            agent("opencode", "OpenCode", ("1.4.2", "1.5.0"), S::Waiting),
            agent("goose", "Goose", ("1.4.0", "1.5.0"), S::Failed),
            agent("gemini", "Gemini CLI", ("0.9.0", ""), S::Unchecked),
            agent("kimi", "Kimi", ("0.4.0", "0.5.0"), S::Available),
            agent("mine", "My agent", ("", ""), S::Manual),
            agent("qwen", "Qwen Code", ("", "0.8.0"), S::NotInstalled),
        ],
        old: if removed {
            Vec::new()
        } else {
            vec![
                OldAgentCopy {
                    name: "Claude Code".into(),
                    version: Some("0.109.0".into()),
                    place: "C:\\Users\\demo\\AppData\\Roaming\\npm".into(),
                },
                OldAgentCopy {
                    name: "Antigravity".into(),
                    version: None,
                    place: "C:\\Users\\demo\\AppData\\Local\\agy\\bin\\agy.exe".into(),
                },
            ]
        },
        ..AgentUpdates::default()
    })
}
