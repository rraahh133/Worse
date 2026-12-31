//! Orchestra agent graph (API 0.10.0, spec `phase-9-parity.md` §9.11).

use serde::{Deserialize, Serialize};

use crate::types::AgentId;

/// Role of one node.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub enum OrchestraRole {
    Orchestrator,
    #[default]
    Subagent,
    Reviewer,
    Planner,
}

impl OrchestraRole {
    /// Name shown in the UI and given to the agent.
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::Orchestrator => "Orchestrator",
            Self::Subagent => "Subagent",
            Self::Reviewer => "QC / Reviewer",
            Self::Planner => "Planner / Researcher",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OrchestraNode {
    pub id: String,
    pub agent: AgentId,
    #[serde(default)]
    pub role: OrchestraRole,
    #[serde(default)]
    pub x: f32,
    #[serde(default)]
    pub y: f32,
    #[serde(default)]
    pub instructions: String,
    /// Model this helper runs with; empty = the agent's default model.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub model: String,
    /// The user's name for this member (API 0.40.0); empty = the agent's name.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub name: String,
    /// Picture shown for it; empty = the logo of its agent.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub avatar: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OrchestraEdge {
    pub from: String,
    pub to: String,
}

/// The whole graph; empty = Orchestra off.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Orchestra {
    #[serde(default)]
    pub nodes: Vec<OrchestraNode>,
    #[serde(default)]
    pub edges: Vec<OrchestraEdge>,
}

/// Largest graph.
pub const MAX_ORCHESTRA_NODES: usize = 32;
/// Longest instructions of one node.
pub const MAX_ORCHESTRA_INSTRUCTIONS: usize = 4_000;

impl Orchestra {
    /// Checks the §9.11 rules; the error text is user-facing.
    ///
    /// # Errors
    /// The first broken rule.
    pub fn validate(&self) -> Result<(), String> {
        if self.nodes.len() > MAX_ORCHESTRA_NODES {
            return Err(format!("at most {MAX_ORCHESTRA_NODES} agents"));
        }
        for (i, node) in self.nodes.iter().enumerate() {
            if node.id.trim().is_empty() {
                return Err("a node has no id".into());
            }
            if self.nodes[..i].iter().any(|n| n.id == node.id) {
                return Err(format!("duplicate node id {}", node.id));
            }
            // 修复：同一个 agent 不能出现两次，Orchestrator 无法把同一 agent（同一账号）加为自己的子代理；
            // 现在节点按 id 区分，同一 agent 可以有多个节点。
            if node.instructions.chars().count() > MAX_ORCHESTRA_INSTRUCTIONS {
                return Err(format!(
                    "instructions are limited to {MAX_ORCHESTRA_INSTRUCTIONS} characters"
                ));
            }
            if node.name.chars().count() > crate::MAX_MEMBER_NAME {
                return Err(format!(
                    "names are limited to {} characters",
                    crate::MAX_MEMBER_NAME
                ));
            }
            if !node.x.is_finite() || !node.y.is_finite() {
                return Err("a node has an invalid position".into());
            }
        }
        for (i, edge) in self.edges.iter().enumerate() {
            if edge.from == edge.to {
                return Err("an agent cannot connect to itself".into());
            }
            let known = |id: &str| self.nodes.iter().any(|n| n.id == id);
            if !known(&edge.from) || !known(&edge.to) {
                return Err("a connection points to a missing agent".into());
            }
            if self.edges[..i].iter().any(|e| {
                (e.from == edge.from && e.to == edge.to) || (e.from == edge.to && e.to == edge.from)
            }) {
                return Err("these agents are already connected".into());
            }
        }
        Ok(())
    }

    /// The first orchestrator node, if any (the one the inbox routes with).
    #[must_use]
    pub fn orchestrator(&self) -> Option<&OrchestraNode> {
        self.orchestrators().next()
    }

    /// Every orchestrator node, in node order (API 0.28.0: more than one is allowed, each with its own team).
    pub fn orchestrators(&self) -> impl Iterator<Item = &OrchestraNode> {
        self.nodes
            .iter()
            .filter(|n| n.role == OrchestraRole::Orchestrator)
    }

    /// The team of the first orchestrator.
    #[must_use]
    pub fn team(&self) -> Vec<&OrchestraNode> {
        self.orchestrator()
            .map(|root| self.team_of(root))
            .unwrap_or_default()
    }

    /// Nodes reachable from `root` over edges in either direction, in node order. Other orchestrators are
    /// neither included nor crossed: each orchestrator leads its own team.
    #[must_use]
    pub fn team_of(&self, root: &OrchestraNode) -> Vec<&OrchestraNode> {
        let is_other_root = |id: &str| {
            id != root.id
                && self
                    .nodes
                    .iter()
                    .any(|n| n.id == id && n.role == OrchestraRole::Orchestrator)
        };
        let mut seen: Vec<&str> = vec![root.id.as_str()];
        let mut frontier: Vec<&str> = vec![root.id.as_str()];
        while let Some(current) = frontier.pop() {
            for edge in &self.edges {
                let next = if edge.from == current {
                    edge.to.as_str()
                } else if edge.to == current {
                    edge.from.as_str()
                } else {
                    continue;
                };
                if !seen.contains(&next) && !is_other_root(next) {
                    seen.push(next);
                    frontier.push(next);
                }
            }
        }
        self.nodes
            .iter()
            .filter(|n| n.id != root.id && seen.contains(&n.id.as_str()))
            .collect()
    }

    /// The team an agent works in: the team of the orchestrator it is (`mine`), else of the first orchestrator
    /// whose team it belongs to, else of the first orchestrator. `None` when there is no orchestrator.
    #[must_use]
    pub fn team_for(&self, mine: impl Fn(&AgentId) -> bool) -> Option<Vec<&OrchestraNode>> {
        let roots: Vec<&OrchestraNode> = self.orchestrators().collect();
        let first = *roots.first()?;
        if let Some(root) = roots.iter().find(|r| mine(&r.agent)) {
            return Some(self.team_of(root));
        }
        let team = roots
            .iter()
            .map(|root| self.team_of(root))
            .find(|team| team.iter().any(|n| mine(&n.agent)));
        Some(team.unwrap_or_else(|| self.team_of(first)))
    }

    /// Whether `mine` is an orchestrator or in any orchestrator's team.
    #[must_use]
    pub fn involves(&self, mine: impl Fn(&AgentId) -> bool) -> bool {
        self.orchestrators()
            .any(|root| mine(&root.agent) || self.team_of(root).iter().any(|n| mine(&n.agent)))
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn node(id: &str, role: OrchestraRole) -> OrchestraNode {
        OrchestraNode {
            id: id.into(),
            agent: id.into(),
            role,
            ..OrchestraNode::default()
        }
    }

    fn edge(from: &str, to: &str) -> OrchestraEdge {
        OrchestraEdge {
            from: from.into(),
            to: to.into(),
        }
    }

    #[test]
    fn several_orchestrators_each_lead_their_own_team() {
        let graph = Orchestra {
            nodes: vec![
                node("claude", OrchestraRole::Orchestrator),
                node("codex", OrchestraRole::Orchestrator),
                node("deepseek", OrchestraRole::Subagent),
                node("glm", OrchestraRole::Subagent),
                node("cerebras", OrchestraRole::Subagent),
            ],
            edges: vec![
                edge("claude", "deepseek"),
                edge("deepseek", "glm"),
                edge("codex", "cerebras"),
                edge("glm", "codex"),
            ],
        };
        assert!(graph.validate().is_ok());
        let ids = |team: Vec<&OrchestraNode>| team.iter().map(|n| n.id.clone()).collect::<Vec<_>>();
        // A team stops at another orchestrator instead of running into its team.
        assert_eq!(
            ids(graph.team_for(|a| a.as_str() == "claude").unwrap()),
            ["deepseek", "glm"]
        );
        // glm is linked to both orchestrators, so codex's team reaches deepseek through it (but not claude).
        assert_eq!(
            ids(graph.team_for(|a| a.as_str() == "codex").unwrap()),
            ["deepseek", "glm", "cerebras"]
        );
        // A subagent works in the team of the first orchestrator that has it.
        assert_eq!(
            ids(graph.team_for(|a| a.as_str() == "glm").unwrap()),
            ["deepseek", "glm"]
        );
        assert!(graph.involves(|a| a.as_str() == "cerebras"));
        assert!(!graph.involves(|a| a.as_str() == "agy"));
        assert!(Orchestra::default().team_for(|_| true).is_none());
    }
}
