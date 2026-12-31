use std::collections::HashMap;
use std::fmt::Write as _;

use slint::{ComponentHandle, Model};

use crate::ui::{
    AgentsUi, ChatUi, OrchAgent, OrchConn, OrchDiagramEdge, OrchDiagramNode, OrchEdge, OrchLink,
    OrchNode, OrchTeamNode, OrchestraUi,
};

use super::layout::{compute_layout, TeamItem};
use super::{role_int, sv, sync, window, OrchestraNode, OrchestraRole, NODE_H, NODE_W, STATE};

fn agent_models(w: &crate::ui::AppWindow) -> HashMap<String, String> {
    let mut out = HashMap::new();
    let cards = w.global::<AgentsUi>().get_cards();
    for i in 0..cards.row_count() {
        if let Some(card) = cards.row_data(i) {
            let label = card.model_label.trim();
            if !label.is_empty() && label != "Default" && label != "Agent default" {
                out.insert(card.id.to_string(), label.to_owned());
            }
        }
    }
    out
}

/// The models `agent` offers (from its Agents card) and the label of `model` among them.
pub(crate) fn card_models(
    w: &crate::ui::AppWindow,
    agent: &str,
    model: &str,
) -> (slint::ModelRc<crate::ui::SelectOption>, String) {
    let cards = w.global::<AgentsUi>().get_cards();
    let models = (0..cards.row_count())
        .filter_map(|i| cards.row_data(i))
        .find(|card| card.id.as_str() == agent)
        .map(|card| card.models)
        .unwrap_or_default();
    let label = (0..models.row_count())
        .filter_map(|i| models.row_data(i))
        .find(|o| o.id.as_str() == model)
        .map_or_else(|| model.to_owned(), |o| o.label.to_string());
    (models, label)
}

fn live_running_counts(w: &crate::ui::AppWindow) -> HashMap<String, i32> {
    let mut out: HashMap<String, i32> = HashMap::new();
    let fleet = w.global::<ChatUi>().get_fleet();
    for g in 0..fleet.row_count() {
        let Some(group) = fleet.row_data(g) else {
            continue;
        };
        for s in 0..group.subagents.row_count() {
            if let Some(sub) = group.subagents.row_data(s) {
                if !sub.agent.is_empty() {
                    *out.entry(sub.agent.to_string()).or_insert(0) += 1;
                }
            }
        }
    }
    out
}

fn to_team_row(item: &TeamItem) -> OrchTeamNode {
    OrchTeamNode {
        idx: i32::try_from(item.idx).unwrap_or(-1),
        id: sv(&item.id),
        agent: sv(&item.agent),
        name: sv(&item.name),
        model_label: sv(&item.model_label),
        headline: sv(&item.headline),
        instructions: sv(&item.instructions),
        role: item.role,
        running: item.running,
        sub_count: item.sub_count,
        parent_id: sv(&item.parent_id),
        parent_name: sv(&item.parent_name),
        depth: item.depth,
        muted: item.muted,
    }
}

#[allow(clippy::too_many_lines)]
pub(super) fn render() {
    let Some(w) = window() else {
        return;
    };
    let agents = crate::bridge::orchestra_agents();
    let models = agent_models(&w);
    let running = live_running_counts(&w);
    let need_agent_models = w.global::<AgentsUi>().get_cards().row_count() == 0;

    STATE.with(|cell| {
        let s = cell.borrow();
        let ui = w.global::<OrchestraUi>();
        let name_of = |agent: &str| {
            agents
                .iter()
                .find(|a| a.0 == agent)
                .map_or_else(|| format!("{agent} (missing)"), |a| a.1.clone())
        };
        // The user's name for a member, else its agent's.
        let node_name = |n: &OrchestraNode| {
            if n.name.is_empty() {
                name_of(n.agent.as_str())
            } else {
                n.name.clone()
            }
        };

        // 1. Legacy node/edge/link/connection models (kept intact for existing callbacks & routing rules).
        let nodes: Vec<OrchNode> = s
            .graph
            .nodes
            .iter()
            .map(|n| {
                let name = node_name(n);
                let usable = agents.iter().any(|a| a.0 == n.agent.as_str() && a.2);
                OrchNode {
                    id: sv(&n.id),
                    initial: sv(&name
                        .chars()
                        .next()
                        .map(|c| c.to_uppercase().to_string())
                        .unwrap_or_default()),
                    name: sv(&name),
                    role: role_int(n.role),
                    x: n.x,
                    y: n.y,
                    muted: !usable,
                }
            })
            .collect();
        let find = |id: &str| s.graph.nodes.iter().find(|n| n.id == id);
        let edges: Vec<OrchEdge> = s
            .graph
            .edges
            .iter()
            .filter_map(|e| {
                let (a, b) = (find(&e.from)?, find(&e.to)?);
                let (top, bottom) = if a.y <= b.y { (a, b) } else { (b, a) };
                let mut commands = String::new();
                let _ = write!(
                    commands,
                    "M {} {} L {} {}",
                    top.x + NODE_W / 2.0,
                    top.y + NODE_H,
                    bottom.x + NODE_W / 2.0,
                    bottom.y
                );
                Some(OrchEdge {
                    commands: sv(&commands),
                    role: role_int(top.role),
                })
            })
            .collect();
        let links: Vec<OrchLink> = s
            .graph
            .edges
            .iter()
            .enumerate()
            .filter_map(|(i, e)| {
                let other = if e.from == s.selected {
                    &e.to
                } else if e.to == s.selected {
                    &e.from
                } else {
                    return None;
                };
                let node = find(other)?;
                Some(OrchLink {
                    edge: i32::try_from(i).unwrap_or(i32::MAX),
                    name: sv(&node_name(node)),
                })
            })
            .collect();
        let addable: Vec<OrchAgent> = agents
            .iter()
            // 修复：已在画布上的 agent 原来从列表中消失，无法把同一 agent 加为子代理；现在全部列出。
            .map(|a| OrchAgent {
                id: sv(&a.0),
                name: sv(&if a.2 {
                    a.1.clone()
                } else {
                    format!("{} (disabled)", a.1)
                }),
            })
            .collect();
        let all: Vec<OrchAgent> = agents
            .iter()
            .map(|a| OrchAgent {
                id: sv(&a.0),
                name: sv(&a.1),
            })
            .collect();
        let conn = |i: usize, from: &OrchestraNode, to: &OrchestraNode| OrchConn {
            edge: i32::try_from(i).unwrap_or(-1),
            from_id: sv(&from.id),
            from_agent: sv(from.agent.as_str()),
            from_name: sv(&node_name(from)),
            to_id: sv(&to.id),
            to_agent: sv(to.agent.as_str()),
            to_name: sv(&node_name(to)),
            role: role_int(to.role),
        };
        let connections: Vec<OrchConn> = s
            .graph
            .edges
            .iter()
            .enumerate()
            .filter_map(|(i, e)| Some(conn(i, find(&e.from)?, find(&e.to)?)))
            .collect();
        let mut order: Vec<&OrchestraNode> = s.graph.nodes.iter().collect();
        order.sort_by_key(|n| n.role != OrchestraRole::Orchestrator);
        let mut candidates = Vec::new();
        for a in &order {
            for b in &s.graph.nodes {
                let linked =
                    s.graph.edges.iter().any(|e| {
                        (e.from == a.id && e.to == b.id) || (e.from == b.id && e.to == a.id)
                    });
                let seen = candidates
                    .iter()
                    .any(|c: &OrchConn| c.from_id == b.id.as_str() && c.to_id == a.id.as_str());
                if a.id != b.id && !linked && !seen && b.role != OrchestraRole::Orchestrator {
                    candidates.push(conn(usize::MAX, a, b));
                }
            }
        }
        sync(&ui.get_agents(), all.clone(), |m| ui.set_agents(m));
        sync(&ui.get_connections(), connections, |m| {
            ui.set_connections(m);
        });
        sync(&ui.get_candidates(), candidates, |m| ui.set_candidates(m));

        // 2. Structured v3 Overview tree & auto-arranged 3-tier Diagram.
        let layout = compute_layout(&s.graph, &agents, &models, &running);
        let leader_rows: Vec<OrchTeamNode> = layout.leaders.iter().map(to_team_row).collect();
        let helper_rows: Vec<OrchTeamNode> = layout.helpers.iter().map(to_team_row).collect();
        let diagram_nodes: Vec<OrchDiagramNode> = layout
            .diagram_nodes
            .iter()
            .map(|n| OrchDiagramNode {
                idx: i32::try_from(n.item.idx).unwrap_or(-1),
                id: sv(&n.item.id),
                agent: sv(&n.item.agent),
                name: sv(&n.item.name),
                model_label: sv(&n.item.model_label),
                headline: sv(&n.item.headline),
                role: n.item.role,
                running: n.item.running,
                sub_count: n.item.sub_count,
                depth: n.item.depth,
                muted: n.item.muted,
                x: n.x,
                y: n.y,
                w: n.w,
                h: n.h,
            })
            .collect();
        let diagram_edges: Vec<OrchDiagramEdge> = layout
            .diagram_edges
            .iter()
            .map(|e| OrchDiagramEdge {
                commands: sv(&e.commands),
                active: e.active,
                from_x: e.from_x,
                from_y: e.from_y,
                to_x: e.to_x,
                to_y: e.to_y,
            })
            .collect();

        ui.set_view(sv(&s.view));
        ui.set_has_team(!s.graph.nodes.is_empty());
        ui.set_has_helpers(!layout.helpers.is_empty());
        ui.set_any_running(layout.any_running);
        ui.set_leader_count(i32::try_from(layout.leaders.len()).unwrap_or(0));
        ui.set_helper_count(i32::try_from(layout.helpers.len()).unwrap_or(0));
        if let Some(lead) = layout.leaders.first() {
            ui.set_primary_leader_id(sv(&lead.id));
            ui.set_primary_leader_agent(sv(&lead.agent));
            ui.set_primary_leader_name(sv(&lead.name));
            ui.set_primary_leader_model(sv(&lead.model_label));
            ui.set_primary_leader_idx(i32::try_from(lead.idx).unwrap_or(-1));
        } else {
            ui.set_primary_leader_id(sv(""));
            ui.set_primary_leader_agent(sv(""));
            ui.set_primary_leader_name(sv(""));
            ui.set_primary_leader_model(sv(""));
            ui.set_primary_leader_idx(-1);
        }
        ui.set_diagram_w(layout.diagram_w);
        ui.set_diagram_h(layout.diagram_h);
        ui.set_confirm_clear(s.confirm_clear);

        sync(&ui.get_leaders(), leader_rows, |m| ui.set_leaders(m));
        sync(&ui.get_helpers(), helper_rows, |m| ui.set_helpers(m));
        sync(&ui.get_diagram_nodes(), diagram_nodes, |m| {
            ui.set_diagram_nodes(m);
        });
        sync(&ui.get_diagram_edges(), diagram_edges, |m| {
            ui.set_diagram_edges(m);
        });

        // 3. Selected node metadata for Diagram inspector & legacy bindings.
        let selected_pair = s
            .graph
            .nodes
            .iter()
            .enumerate()
            .find(|(_, n)| n.id == s.selected);
        ui.set_selected(sv(selected_pair.map_or("", |(_, n)| n.id.as_str())));
        ui.set_selected_idx(selected_pair.map_or(-1, |(i, _)| i32::try_from(i).unwrap_or(-1)));
        ui.set_selected_name(sv(&selected_pair
            .map(|(_, n)| node_name(n))
            .unwrap_or_default()));
        ui.set_selected_role(selected_pair.map_or(1, |(_, n)| role_int(n.role)));
        ui.set_selected_headline(sv(&selected_pair
            .map(|(_, n)| super::layout::headline_for(&n.instructions, n.role))
            .unwrap_or_default()));
        ui.set_selected_has_links(!links.is_empty());
        let instructions = selected_pair.map_or("", |(_, n)| n.instructions.as_str());
        if ui.get_instructions().as_str() != instructions {
            ui.set_instructions(sv(instructions));
        }

        // 4. M3 Modal Side Sheet state.
        ui.set_sheet_open(s.sheet.open);
        ui.set_sheet_mode(sv(&s.sheet.mode));
        ui.set_sheet_node_idx(s.sheet.node_idx);
        ui.set_sheet_parent_id(sv(&s.sheet.parent_id));
        let parent_name = find(&s.sheet.parent_id).map(node_name).unwrap_or_default();
        ui.set_sheet_parent_name(sv(&parent_name));
        ui.set_sheet_agent(sv(&s.sheet.agent));
        ui.set_sheet_agent_name(sv(&if s.sheet.agent.is_empty() {
            String::new()
        } else {
            name_of(&s.sheet.agent)
        }));
        ui.set_sheet_agent_model(sv(models.get(&s.sheet.agent).map_or("", String::as_str)));
        let (sheet_models, sheet_model_label) = card_models(&w, &s.sheet.agent, &s.sheet.model);
        ui.set_sheet_models(sheet_models);
        ui.set_sheet_model(sv(&s.sheet.model));
        ui.set_sheet_model_label(sv(if s.sheet.model.is_empty() {
            ""
        } else {
            &sheet_model_label
        }));
        ui.set_sheet_role(s.sheet.role);
        if ui.get_sheet_name().as_str() != s.sheet.name {
            ui.set_sheet_name(sv(&s.sheet.name));
        }
        ui.set_sheet_avatar(sv(&s.sheet.avatar));
        if ui.get_sheet_instructions().as_str() != s.sheet.instructions {
            ui.set_sheet_instructions(sv(&s.sheet.instructions));
        }
        ui.set_sheet_confirm_remove(s.sheet.confirm_remove);
        let sheet_options = if s.sheet.mode == "leader" {
            all
        } else {
            addable.clone()
        };
        sync(&ui.get_sheet_agent_options(), sheet_options, |m| {
            ui.set_sheet_agent_options(m);
        });

        // 5. Legacy bounding box + models.
        let (mut x0, mut y0, mut x1, mut y1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
        for n in &s.graph.nodes {
            x0 = x0.min(n.x);
            y0 = y0.min(n.y);
            x1 = x1.max(n.x + NODE_W);
            y1 = y1.max(n.y + NODE_H);
        }
        if s.graph.nodes.is_empty() {
            (x0, y0, x1, y1) = (0.0, 0.0, NODE_W, NODE_H);
        }
        ui.set_bx(x0);
        ui.set_by(y0);
        ui.set_bw(x1 - x0);
        ui.set_bh(y1 - y0);
        sync(&ui.get_nodes(), nodes, |m| ui.set_nodes(m));
        sync(&ui.get_edges(), edges, |m| ui.set_edges(m));
        sync(&ui.get_links(), links, |m| ui.set_links(m));
        sync(&ui.get_addable(), addable, |m| ui.set_addable(m));
    });

    // If AgentsUi.cards hasn't been loaded yet, refresh it once in the background so model labels appear.
    if need_agent_models {
        slint::Timer::single_shot(std::time::Duration::ZERO, || {
            if let Some(w) = window() {
                w.global::<AgentsUi>().invoke_refresh();
            }
        });
    }
}
