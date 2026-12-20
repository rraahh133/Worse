use harness_core_api::{Orchestra, OrchestraEdge, OrchestraNode, OrchestraRole};

use super::{index, role_int, role_of};

#[derive(Debug, Default, Clone)]
pub struct SheetState {
    pub open: bool,
    /// "add" | "edit" | "leader" | "add-leader"
    pub mode: String,
    pub node_idx: i32,
    pub parent_id: String,
    pub agent: String,
    pub role: i32,
    pub instructions: String,
    /// Model override of the helper; empty = the agent's default.
    pub model: String,
    pub confirm_remove: bool,
}

impl SheetState {
    pub fn close(&mut self) {
        self.open = false;
        self.confirm_remove = false;
    }

    pub fn open_add(
        &mut self,
        graph: &Orchestra,
        agents: &[(String, String, bool)],
        parent_id: &str,
        prefill_instructions: &str,
        agent_hint: &str,
        role: i32,
    ) {
        let resolved_parent =
            if !parent_id.is_empty() && graph.nodes.iter().any(|n| n.id == parent_id) {
                parent_id.to_owned()
            } else {
                graph
                    .orchestrator()
                    .map(|n| n.id.clone())
                    .unwrap_or_default()
            };
        // 默认选画布上还没有的 agent；已有的也可以选（同一 agent 作为自己的子代理）。
        let unused: Vec<&(String, String, bool)> = agents
            .iter()
            .filter(|a| !graph.nodes.iter().any(|n| n.agent.as_str() == a.0))
            .collect();
        let addable: Vec<&(String, String, bool)> = agents.iter().collect();
        let picked = if agent_hint.is_empty() {
            unused
                .iter()
                .find(|a| a.2)
                .or_else(|| addable.iter().find(|a| a.2))
                .or_else(|| addable.first())
        } else {
            addable
                .iter()
                .find(|a| {
                    let id = a.0.to_ascii_lowercase();
                    let name = a.1.to_ascii_lowercase();
                    id.contains(agent_hint) || name.contains(agent_hint)
                })
                .or_else(|| addable.iter().find(|a| a.2))
                .or_else(|| addable.first())
        };

        self.open = true;
        "add".clone_into(&mut self.mode);
        self.node_idx = -1;
        self.parent_id = resolved_parent;
        self.agent = picked.map(|a| a.0.clone()).unwrap_or_default();
        self.role = if role == 2 || role == 3 { role } else { 1 };
        prefill_instructions.clone_into(&mut self.instructions);
        self.model.clear();
        self.confirm_remove = false;
    }

    pub fn open_edit(&mut self, graph: &Orchestra, node_idx: i32) {
        let Some(node) = index(node_idx).and_then(|i| graph.nodes.get(i)) else {
            return;
        };
        let parent_id = graph
            .edges
            .iter()
            .find(|e| e.to == node.id)
            .map(|e| e.from.clone())
            .or_else(|| graph.orchestrator().map(|o| o.id.clone()))
            .unwrap_or_default();
        self.open = true;
        "edit".clone_into(&mut self.mode);
        self.node_idx = node_idx;
        self.parent_id = parent_id;
        node.agent.as_str().clone_into(&mut self.agent);
        self.role = role_int(node.role);
        self.instructions.clone_from(&node.instructions);
        self.model.clone_from(&node.model);
        self.confirm_remove = false;
    }

    pub fn open_leader(
        &mut self,
        graph: &Orchestra,
        agents: &[(String, String, bool)],
        add_new: bool,
    ) {
        let current = graph.orchestrator().map(|n| n.agent.as_str().to_owned());
        let picked = if add_new {
            agents
                .iter()
                .find(|a| a.2 && !graph.nodes.iter().any(|n| n.agent.as_str() == a.0))
                .or_else(|| {
                    agents
                        .iter()
                        .find(|a| !graph.nodes.iter().any(|n| n.agent.as_str() == a.0))
                })
                .map(|a| a.0.clone())
                .unwrap_or_default()
        } else {
            current
                .or_else(|| agents.iter().find(|a| a.2).map(|a| a.0.clone()))
                .or_else(|| agents.first().map(|a| a.0.clone()))
                .unwrap_or_default()
        };
        self.open = true;
        if add_new { "add-leader" } else { "leader" }.clone_into(&mut self.mode);
        self.node_idx = -1;
        self.parent_id.clear();
        self.agent = picked;
        self.role = 0;
        self.instructions.clear();
        self.model.clear();
        self.confirm_remove = false;
    }

    /// Applies the sheet's pending edits to `graph` and returns true when the graph changed and should be saved.
    #[allow(clippy::too_many_lines)]
    pub fn apply_save(
        &mut self,
        graph: &mut Orchestra,
        agents: &[(String, String, bool)],
        selected: &mut String,
    ) -> bool {
        if self.agent.is_empty() {
            return false;
        }
        let changed = match self.mode.as_str() {
            "edit" => {
                if let Some(node) = index(self.node_idx).and_then(|i| graph.nodes.get_mut(i)) {
                    if node.role != OrchestraRole::Orchestrator {
                        node.role = role_of(self.role);
                    }
                    self.instructions.trim().clone_into(&mut node.instructions);
                    // 修复：子代理以前只能用 agent 的默认模型；现在每个 helper 可单独选模型。
                    if node.role != OrchestraRole::Orchestrator {
                        node.model.clone_from(&self.model);
                    }
                    *selected = node.id.clone();
                    true
                } else {
                    false
                }
            }
            "leader" => {
                apply_change_leader(graph, &self.agent, selected);
                true
            }
            "add-leader" => {
                if let Some(node) = graph
                    .nodes
                    .iter_mut()
                    .find(|n| n.agent.as_str() == self.agent)
                {
                    node.role = OrchestraRole::Orchestrator;
                    *selected = node.id.clone();
                } else {
                    graph.nodes.push(OrchestraNode {
                        id: self.agent.clone(),
                        agent: self.agent.as_str().into(),
                        role: OrchestraRole::Orchestrator,
                        x: 40.0,
                        y: 40.0,
                        instructions: String::new(),
                        model: String::new(),
                    });
                    selected.clone_from(&self.agent);
                }
                true
            }
            _ => {
                // "add": ensure a leader exists if the team was empty, create helper node, and connect parent -> helper.
                let mut parent = self.parent_id.clone();
                if parent.is_empty() {
                    if let Some(lead) = graph.orchestrator() {
                        parent.clone_from(&lead.id);
                    } else if let Some(first_lead) = agents
                        .iter()
                        .find(|a| a.2 && a.0 != self.agent)
                        .or_else(|| agents.iter().find(|a| a.0 != self.agent))
                    {
                        graph.nodes.push(OrchestraNode {
                            id: first_lead.0.clone(),
                            agent: first_lead.0.as_str().into(),
                            role: OrchestraRole::Orchestrator,
                            x: 40.0,
                            y: 40.0,
                            instructions: String::new(),
                            model: String::new(),
                        });
                        parent.clone_from(&first_lead.0);
                    }
                }
                // 修复：原来选了已在画布上的 agent 会改写那个节点（Orchestrator 变成子代理后从列表消失）；
                // 现在总是新建节点，同一 agent 可以同时是 Orchestrator 和它的子代理。
                let node_id = crate::orchestra::fresh_id(graph, &self.agent);
                graph.nodes.push(OrchestraNode {
                    id: node_id.clone(),
                    agent: self.agent.as_str().into(),
                    role: role_of(self.role),
                    x: 260.0,
                    y: 40.0,
                    instructions: self.instructions.trim().to_owned(),
                    model: self.model.clone(),
                });
                if !parent.is_empty() && parent != node_id {
                    let exists = graph.edges.iter().any(|e| {
                        (e.from == parent && e.to == node_id)
                            || (e.from == node_id && e.to == parent)
                    });
                    if !exists {
                        graph.edges.push(OrchestraEdge {
                            from: parent,
                            to: node_id.clone(),
                        });
                    }
                }
                *selected = node_id;
                true
            }
        };
        if changed {
            self.close();
        }
        changed
    }

    /// Two-step remove: first click arms `confirm_remove`, second removes the node + its edges and closes the sheet.
    pub fn apply_remove(&mut self, graph: &mut Orchestra, selected: &mut String) -> bool {
        if self.mode != "edit" {
            return false;
        }
        if !self.confirm_remove {
            self.confirm_remove = true;
            return false;
        }
        let Some(i) = index(self.node_idx).filter(|i| *i < graph.nodes.len()) else {
            self.close();
            return false;
        };
        let id = graph.nodes.remove(i).id;
        graph.edges.retain(|e| e.from != id && e.to != id);
        if *selected == id {
            selected.clear();
        }
        self.close();
        true
    }
}

fn apply_change_leader(graph: &mut Orchestra, new_agent: &str, selected: &mut String) {
    let old_lead = graph.orchestrator().map(|n| n.id.clone());
    if old_lead.as_deref() == Some(new_agent) {
        return;
    }
    let new_id = if let Some(existing) = graph
        .nodes
        .iter_mut()
        .find(|n| n.agent.as_str() == new_agent)
    {
        existing.role = OrchestraRole::Orchestrator;
        existing.id.clone()
    } else {
        graph.nodes.insert(
            0,
            OrchestraNode {
                id: new_agent.to_owned(),
                agent: new_agent.into(),
                role: OrchestraRole::Orchestrator,
                x: 40.0,
                y: 40.0,
                instructions: String::new(),
                model: String::new(),
            },
        );
        new_agent.to_owned()
    };
    if let Some(old_id) = old_lead {
        // Re-point outgoing edges from the old primary leader to the new leader, and drop self-loops.
        for edge in &mut graph.edges {
            if edge.from == old_id {
                edge.from.clone_from(&new_id);
            }
        }
        graph.edges.retain(|e| e.from != e.to);
        // If the previous leader has no incoming links, remove it so "Change leader" swaps cleanly.
        let has_in = graph.edges.iter().any(|e| e.to == old_id);
        if !has_in {
            graph.nodes.retain(|n| n.id != old_id);
        } else if let Some(old_node) = graph.nodes.iter_mut().find(|n| n.id == old_id) {
            old_node.role = OrchestraRole::Subagent;
        }
    }
    *selected = new_id;
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    #[test]
    fn save_new_helper_creates_leader_node_and_edge() {
        let mut graph = Orchestra::default();
        let agents = vec![
            ("claude".into(), "Claude Code".into(), true),
            ("agy".into(), "Antigravity".into(), true),
            ("codex".into(), "Codex".into(), true),
        ];
        let mut selected = String::new();
        let mut sheet = SheetState::default();
        sheet.open_add(&graph, &agents, "", "Frontend and UI work", "agy", 1);
        assert_eq!(sheet.agent, "agy");
        assert!(sheet.apply_save(&mut graph, &agents, &mut selected));
        assert!(!sheet.open);
        assert_eq!(graph.nodes.len(), 2);
        assert_eq!(graph.edges.len(), 1);
        assert_eq!(graph.edges[0].from, "claude");
        assert_eq!(graph.edges[0].to, "agy");
        assert_eq!(graph.nodes[1].instructions, "Frontend and UI work");
    }

    #[test]
    fn remove_requires_two_steps_and_cleans_edges() {
        let mut graph = Orchestra {
            nodes: vec![
                OrchestraNode {
                    id: "claude".into(),
                    agent: "claude".into(),
                    role: OrchestraRole::Orchestrator,
                    x: 0.0,
                    y: 0.0,
                    instructions: String::new(),
                    model: String::new(),
                },
                OrchestraNode {
                    id: "codex".into(),
                    agent: "codex".into(),
                    role: OrchestraRole::Reviewer,
                    x: 0.0,
                    y: 0.0,
                    instructions: "Review".into(),
                    model: String::new(),
                },
            ],
            edges: vec![OrchestraEdge {
                from: "claude".into(),
                to: "codex".into(),
            }],
        };
        let mut selected = "codex".to_owned();
        let mut sheet = SheetState::default();
        sheet.open_edit(&graph, 1);
        assert!(!sheet.apply_remove(&mut graph, &mut selected));
        assert!(sheet.confirm_remove);
        assert_eq!(graph.nodes.len(), 2);

        assert!(sheet.apply_remove(&mut graph, &mut selected));
        assert!(!sheet.open);
        assert_eq!(graph.nodes.len(), 1);
        assert_eq!(graph.edges.len(), 0);
        assert_eq!(selected, "");
    }
}
