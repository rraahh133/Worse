use std::collections::{HashMap, HashSet};
use std::fmt::Write as _;

use harness_core_api::{Orchestra, OrchestraNode, OrchestraRole};

use super::role_int;

/// Column x of each tier; `ui/settings/orchestra/diagram.slint` places the column titles at the same x.
pub const TIER_LEAD_X: f32 = 28.0;
pub const TIER_DIRECT_X: f32 = 288.0;
pub const TIER_NESTED_X: f32 = 560.0;
pub const LEAD_W: f32 = 216.0;
pub const LEAD_H: f32 = 148.0;
pub const HELPER_W: f32 = 228.0;
pub const HELPER_H: f32 = 140.0;
pub const NESTED_W: f32 = 204.0;
pub const NODE_GAP_Y: f32 = 24.0;
pub const TOP_PAD_Y: f32 = 28.0;

#[derive(Debug, Clone, PartialEq)]
pub struct TeamItem {
    pub idx: usize,
    pub id: String,
    pub agent: String,
    pub name: String,
    pub model_label: String,
    pub headline: String,
    pub instructions: String,
    pub role: i32,
    pub running: i32,
    pub sub_count: i32,
    pub parent_id: String,
    pub parent_name: String,
    pub depth: i32,
    pub muted: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct DiagramNodeLayout {
    pub item: TeamItem,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct DiagramEdgeLayout {
    pub commands: String,
    pub active: bool,
    pub from_x: f32,
    pub from_y: f32,
    pub to_x: f32,
    pub to_y: f32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TeamLayout {
    pub leaders: Vec<TeamItem>,
    pub helpers: Vec<TeamItem>,
    pub any_running: bool,
    pub diagram_nodes: Vec<DiagramNodeLayout>,
    pub diagram_edges: Vec<DiagramEdgeLayout>,
    pub diagram_w: f32,
    pub diagram_h: f32,
}

/// Derives the primary "use it for" headline from a node's instructions or a plain-language role fallback.
pub fn headline_for(instructions: &str, role: OrchestraRole) -> String {
    if let Some(first) = instructions
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
    {
        let stripped = first.trim_start_matches(['-', '*', '#', ' ']).trim();
        let src = if stripped.is_empty() { first } else { stripped };
        let short = src.split(". ").next().unwrap_or(src).trim_end_matches('.');
        if !short.is_empty() {
            return truncate_chars(short, 64);
        }
    }
    match role {
        OrchestraRole::Orchestrator => "Leads your chats".to_owned(),
        OrchestraRole::Reviewer => "Code review and checks".to_owned(),
        OrchestraRole::Planner => "Planning and research".to_owned(),
        OrchestraRole::Subagent => "General delegated tasks".to_owned(),
    }
}

fn truncate_chars(s: &str, max_chars: usize) -> String {
    if s.chars().count() <= max_chars {
        return s.to_owned();
    }
    let mut out: String = s.chars().take(max_chars.saturating_sub(1)).collect();
    out.push('…');
    out
}

/// Computes the structured Overview tree and auto-arranged 3-tier Diagram layout from the Orchestra graph.
#[allow(clippy::too_many_lines)]
pub fn compute_layout(
    graph: &Orchestra,
    agents: &[(String, String, bool)],
    models: &HashMap<String, String>,
    running: &HashMap<String, i32>,
) -> TeamLayout {
    let name_of = |agent: &str| -> String {
        agents
            .iter()
            .find(|a| a.0 == agent)
            .map_or_else(|| format!("{agent} (missing)"), |a| a.1.clone())
    };
    let node_name = |n: &OrchestraNode| {
        if n.name.is_empty() {
            name_of(n.agent.as_str())
        } else {
            n.name.clone()
        }
    };
    let usable_of = |agent: &str| -> bool { agents.iter().any(|a| a.0 == agent && a.2) };
    let node_by_id: HashMap<&str, &OrchestraNode> =
        graph.nodes.iter().map(|n| (n.id.as_str(), n)).collect();

    // Outgoing child counts per node and first incoming parent per node.
    let mut sub_counts: HashMap<&str, i32> = HashMap::new();
    let mut parent_of: HashMap<&str, &str> = HashMap::new();
    for edge in &graph.edges {
        if node_by_id.contains_key(edge.from.as_str()) && node_by_id.contains_key(edge.to.as_str())
        {
            *sub_counts.entry(edge.from.as_str()).or_insert(0) += 1;
            parent_of
                .entry(edge.to.as_str())
                .or_insert(edge.from.as_str());
        }
    }

    // BFS depth from all Orchestrator nodes (0 = Leader, 1 = Direct helper, 2+ = Nested helper).
    let mut depth_of: HashMap<&str, i32> = HashMap::new();
    let mut queue: Vec<&str> = Vec::new();
    for node in &graph.nodes {
        if node.role == OrchestraRole::Orchestrator {
            depth_of.insert(node.id.as_str(), 0);
            queue.push(node.id.as_str());
        }
    }
    let mut head = 0;
    while head < queue.len() {
        let cur = queue[head];
        head += 1;
        let cur_depth = depth_of.get(cur).copied().unwrap_or(0);
        for edge in &graph.edges {
            if edge.from == cur && !depth_of.contains_key(edge.to.as_str()) {
                if let Some(target) = node_by_id.get(edge.to.as_str()) {
                    if target.role != OrchestraRole::Orchestrator {
                        depth_of.insert(edge.to.as_str(), cur_depth + 1);
                        queue.push(edge.to.as_str());
                    }
                }
            }
        }
    }

    let mut leaders = Vec::new();
    let mut helpers = Vec::new();
    for (idx, node) in graph.nodes.iter().enumerate() {
        let name = node_name(node);
        let parent_id = parent_of
            .get(node.id.as_str())
            .copied()
            .unwrap_or_default()
            .to_owned();
        let parent_name = node_by_id
            .get(parent_id.as_str())
            .map(|p| node_name(p))
            .unwrap_or_default();
        let depth = if node.role == OrchestraRole::Orchestrator {
            0
        } else {
            depth_of.get(node.id.as_str()).copied().unwrap_or(1)
        };
        let item = TeamItem {
            idx,
            id: node.id.clone(),
            agent: node.agent.as_str().to_owned(),
            name,
            model_label: if node.model.is_empty() {
                models.get(node.agent.as_str()).cloned().unwrap_or_default()
            } else {
                node.model.clone()
            },
            headline: headline_for(&node.instructions, node.role),
            instructions: node.instructions.clone(),
            role: role_int(node.role),
            running: running.get(node.agent.as_str()).copied().unwrap_or(0),
            sub_count: sub_counts.get(node.id.as_str()).copied().unwrap_or(0),
            parent_id,
            parent_name,
            depth,
            muted: !usable_of(node.agent.as_str()),
        };
        if node.role == OrchestraRole::Orchestrator {
            leaders.push(item);
        } else {
            helpers.push(item);
        }
    }
    helpers.sort_by_key(|h| (h.depth, h.idx));
    let any_running = helpers.iter().any(|h| h.running > 0);

    // Tier columns for auto-arranged Diagram: Tier 0 Leaders, Tier 1 Direct helpers, Tier 2+ Nested helpers.
    let direct: Vec<&TeamItem> = helpers.iter().filter(|h| h.depth <= 1).collect();
    let nested: Vec<&TeamItem> = helpers.iter().filter(|h| h.depth >= 2).collect();

    let col_height = |count: usize, h: f32| -> f32 {
        if count == 0 {
            0.0
        } else {
            let n = u16::try_from(count).map_or(1.0, f32::from);
            n * h + (n - 1.0) * NODE_GAP_Y
        }
    };
    let h0 = col_height(leaders.len(), LEAD_H);
    let h1 = col_height(direct.len(), HELPER_H);
    let h2 = col_height(nested.len(), HELPER_H);
    let max_h = h0.max(h1).max(h2).max(HELPER_H);

    let mut diagram_nodes = Vec::with_capacity(graph.nodes.len());
    let place = |out: &mut Vec<DiagramNodeLayout>, items: &[&TeamItem], x: f32, w: f32, h: f32| {
        let total = col_height(items.len(), h);
        let y0 = TOP_PAD_Y + ((max_h - total) / 2.0).max(0.0);
        for (i, item) in items.iter().enumerate() {
            let row = u16::try_from(i).map_or(0.0, f32::from);
            out.push(DiagramNodeLayout {
                item: (*item).clone(),
                x,
                y: y0 + row * (h + NODE_GAP_Y),
                w,
                h,
            });
        }
    };
    let leader_refs: Vec<&TeamItem> = leaders.iter().collect();
    place(
        &mut diagram_nodes,
        &leader_refs,
        TIER_LEAD_X,
        LEAD_W,
        LEAD_H,
    );
    place(
        &mut diagram_nodes,
        &direct,
        TIER_DIRECT_X,
        HELPER_W,
        HELPER_H,
    );
    place(
        &mut diagram_nodes,
        &nested,
        TIER_NESTED_X,
        NESTED_W,
        HELPER_H,
    );

    let pos_by_id: HashMap<&str, &DiagramNodeLayout> = diagram_nodes
        .iter()
        .map(|n| (n.item.id.as_str(), n))
        .collect();
    let mut seen_edges: HashSet<(&str, &str)> = HashSet::new();
    let mut diagram_edges = Vec::new();
    for edge in &graph.edges {
        if !seen_edges.insert((edge.from.as_str(), edge.to.as_str())) {
            continue;
        }
        let (Some(a), Some(b)) = (
            pos_by_id.get(edge.from.as_str()),
            pos_by_id.get(edge.to.as_str()),
        ) else {
            continue;
        };
        let (from_x, from_y, to_x, to_y) = if a.x <= b.x {
            (a.x + a.w, a.y + a.h / 2.0, b.x, b.y + b.h / 2.0)
        } else {
            (a.x, a.y + a.h / 2.0, b.x + b.w, b.y + b.h / 2.0)
        };
        let mid_x = (from_x + to_x) / 2.0;
        let mut commands = String::new();
        let _ = write!(
            commands,
            "M {from_x} {from_y} L {mid_x} {from_y} L {mid_x} {to_y} L {to_x} {to_y}"
        );
        diagram_edges.push(DiagramEdgeLayout {
            commands,
            active: b.item.running > 0,
            from_x,
            from_y,
            to_x,
            to_y,
        });
    }

    let diagram_w = if nested.is_empty() {
        (TIER_DIRECT_X + HELPER_W + 40.0).max(760.0)
    } else {
        (TIER_NESTED_X + NESTED_W + 32.0).max(796.0)
    };
    let diagram_h = (TOP_PAD_Y * 2.0 + max_h).max(400.0);

    TeamLayout {
        leaders,
        helpers,
        any_running,
        diagram_nodes,
        diagram_edges,
        diagram_w,
        diagram_h,
    }
}

#[cfg(test)]
mod tests;
