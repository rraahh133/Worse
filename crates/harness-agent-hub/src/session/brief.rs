//! What Harness tells every agent once per session: what Harness is and which of its tool servers the session has
//! ([`crate::about`]), how to reply, and the working rules (`work-rules.md`).
//!
//! An agent that takes instructions from its client (ACP `sessionCapabilities.systemPrompt`: Claude Code, Codex)
//! gets it appended to its system prompt, where a compaction cannot remove it. The others get it as a block of
//! the first message, and again after a compaction.

use harness_config::PromptId;
use harness_core_api::{AgentId, SessionId};
use serde_json::{json, Value};

use crate::hub::HubCtx;

/// The brief for `agent` in `session`. The same text for as long as its servers and settings stay the same, so a loaded
/// session keeps its cached prefix.
pub(super) async fn text(
    ctx: &HubCtx,
    agent: &AgentId,
    session: &SessionId,
    workspace: &str,
) -> String {
    let child = ctx.subagents.is_child(session);
    let delegate = ctx.subagents.endpoint.get().is_some();
    let computer = matches!(
        ctx.config.helpers,
        crate::helpers::HelperLaunch::SelfExe { .. }
    );
    // The inbox router only hands requests out; it changes no code.
    let router = ctx.routers.is_router(session);
    let home = ctx.config.home.clone();
    let workspace = workspace.to_owned();
    let (graph, style, rules) = tokio::task::spawn_blocking(move || {
        let config = crate::recall::Store::new(&home).config();
        (
            config.graph && crate::graphify::mcp_server(&workspace).is_some(),
            config.concise,
            (config.work_rules && !router).then(|| harness_config::prompt(PromptId::WorkRules)),
        )
    })
    .await
    .unwrap_or((false, true, None));
    let figcraft = crate::figcraft::active(&ctx.config.home).await;
    let mut text = crate::about::block(crate::about::Attached {
        delegate: delegate && !child,
        child: delegate && child,
        computer,
        graph,
        figcraft: figcraft.is_some(),
        figcraft_live: figcraft.is_some_and(|s| !s.headless),
    });
    // A personal agent or a team member in its own chat hears who it is.
    if let Some(identity) = crate::members::identity(ctx, session).await {
        text.push('\n');
        text.push_str(&identity);
    }
    if style {
        text.push('\n');
        text.push_str(crate::about::STYLE);
    }
    if let Some(rules) = rules {
        text.push('\n');
        text.push_str(&rules);
    }
    if let Some(shell) = ctx
        .specs
        .get(agent)
        .as_ref()
        .and_then(|s| crate::codex_shell::rules(s))
    {
        text.push('\n');
        text.push_str(shell);
    }
    text
}

/// `systemPrompt` of `session/new` and `session/load`: added to the agent's own, never in place of it.
pub(super) fn system_prompt(text: &str) -> Value {
    json!({"mode": "append", "content": [{"type": "text", "text": text}]})
}
