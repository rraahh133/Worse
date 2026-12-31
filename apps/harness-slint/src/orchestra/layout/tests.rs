#![allow(clippy::unwrap_used, clippy::expect_used)]
use super::*;
use harness_core_api::OrchestraEdge;

fn node(id: &str, role: OrchestraRole, instructions: &str) -> OrchestraNode {
    OrchestraNode {
        id: id.into(),
        agent: id.into(),
        role,
        x: 0.0,
        y: 0.0,
        instructions: instructions.into(),
        ..OrchestraNode::default()
    }
}

fn edge(from: &str, to: &str) -> OrchestraEdge {
    OrchestraEdge {
        from: from.into(),
        to: to.into(),
    }
}

fn sample_graph() -> Orchestra {
    Orchestra {
        nodes: vec![
            node("claude", OrchestraRole::Orchestrator, ""),
            node(
                "agy",
                OrchestraRole::Subagent,
                "Frontend and UI work. Build Slint screens.",
            ),
            node("codex", OrchestraRole::Reviewer, "Code review and tests"),
            node("deepseek", OrchestraRole::Subagent, "Cheap bulk edits"),
        ],
        edges: vec![
            edge("claude", "agy"),
            edge("claude", "codex"),
            edge("agy", "deepseek"),
        ],
    }
}

#[test]
fn headline_uses_first_sentence_or_role_fallback() {
    assert_eq!(
        headline_for(
            "Frontend and UI work. Build Slint screens.",
            OrchestraRole::Subagent
        ),
        "Frontend and UI work"
    );
    assert_eq!(
        headline_for("   \n- Fix regressions", OrchestraRole::Reviewer),
        "Fix regressions"
    );
    assert_eq!(
        headline_for("", OrchestraRole::Reviewer),
        "Code review and checks"
    );
    assert_eq!(
        headline_for("", OrchestraRole::Orchestrator),
        "Leads your chats"
    );
}

#[test]
fn layout_places_three_tiers_and_orthogonal_edges() {
    let graph = sample_graph();
    let agents = vec![
        ("claude".into(), "Claude Code".into(), true),
        ("agy".into(), "Antigravity".into(), true),
        ("codex".into(), "Codex".into(), true),
        ("deepseek".into(), "DeepSeek".into(), true),
    ];
    let mut models = HashMap::new();
    models.insert("claude".into(), "Opus 5.5".into());
    models.insert("agy".into(), "Gemini 4 Hydrogen".into());
    let mut running = HashMap::new();
    running.insert("agy".into(), 1);

    let out = compute_layout(&graph, &agents, &models, &running);
    assert_eq!(out.leaders.len(), 1);
    assert_eq!(out.helpers.len(), 3);
    assert!(out.any_running);

    let agy = out.helpers.iter().find(|h| h.id == "agy").unwrap();
    assert_eq!(agy.depth, 1);
    assert_eq!(agy.sub_count, 1);
    assert_eq!(agy.running, 1);
    assert_eq!(agy.headline, "Frontend and UI work");

    let deep = out.helpers.iter().find(|h| h.id == "deepseek").unwrap();
    assert_eq!(deep.depth, 2);
    assert_eq!(deep.parent_name, "Antigravity");

    let d_claude = out
        .diagram_nodes
        .iter()
        .find(|n| n.item.id == "claude")
        .unwrap();
    let d_agy = out
        .diagram_nodes
        .iter()
        .find(|n| n.item.id == "agy")
        .unwrap();
    let d_deep = out
        .diagram_nodes
        .iter()
        .find(|n| n.item.id == "deepseek")
        .unwrap();
    assert!((d_claude.x - TIER_LEAD_X).abs() < f32::EPSILON);
    assert!((d_agy.x - TIER_DIRECT_X).abs() < f32::EPSILON);
    assert!((d_deep.x - TIER_NESTED_X).abs() < f32::EPSILON);
    assert_eq!(out.diagram_edges.len(), 3);
    assert!(out.diagram_edges.iter().any(|e| e.active));
}
