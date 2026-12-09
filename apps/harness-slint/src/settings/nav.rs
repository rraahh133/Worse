//! Settings sidebar navigation table and instant keyword filtering (Settings redesign v2).

use super::{model, sv, NavEntry, SettingsUi, State};
use slint::ComponentHandle;

/// One navigation entry: `(page_id, group_index, display_label, search_keywords)`.
pub(super) const NAV_SPEC: &[(&str, i32, &str, &str)] = &[
    (
        "general",
        0,
        "General",
        "language send key startup update channel notifications sound tray awake gpu rendering proxy terminal archive reset storage data directory",
    ),
    (
        "appearance",
        0,
        "Appearance",
        "theme dark light system accent color colour font size zoom density wallpaper blur dim clear motion layout glass",
    ),
    (
        "agents",
        0,
        "Agents",
        "claude codex antigravity agy api providers fallback order model mode permission accounts login failover store",
    ),
    (
        "orchestra",
        0,
        "Orchestra",
        "subagents helpers team delegation diagram routing decision router concurrent nested",
    ),
    (
        "usage",
        0,
        "Usage",
        "tokens cost plan quota limits billing",
    ),
    (
        "inbox",
        0,
        "Inbox",
        "sources feeds triggers alerts notifications",
    ),
    (
        "remote",
        0,
        "Remote",
        "phone mobile pairing qr relay tunnel cloudflare",
    ),
    (
        "shortcuts",
        0,
        "Shortcuts",
        "keyboard keybindings hotkeys keys ctrl",
    ),
    (
        "instructions",
        1,
        "Instructions",
        "claude.md agents.md gemini.md system prompt rules",
    ),
    (
        "memory",
        1,
        "Memory",
        "memory.md recall graph notes knowledge",
    ),
    (
        "subagent",
        1,
        "Subagents",
        "custom subagent definitions agents tools model prompt",
    ),
    (
        "mcp",
        1,
        "MCP",
        "mcp servers model context protocol stdio http tools overlay",
    ),
    (
        "skill",
        1,
        "Skills",
        "skill.md catalog install browse health",
    ),
    (
        "command",
        1,
        "Commands",
        "slash commands prompts templates markdown",
    ),
    (
        "plugins",
        1,
        "Plugins",
        "marketplace extensions hooks",
    ),
    // Hooks page stays built but is hidden from the nav (user request); add ("hook", 1, …) back to show it.
    (
        "projects",
        2,
        "Projects",
        "workspaces folders repositories sessions",
    ),
    (
        "archive",
        2,
        "Archive",
        "archived sessions history unarchive delete",
    ),
    (
        "import",
        2,
        "Import",
        "zcode claude code history migrate sessions",
    ),
    (
        "performance",
        2,
        "Performance",
        "cpu memory profiler fps",
    ),
    (
        "debug",
        2,
        "Debug",
        "logs diagnostics verbose",
    ),
];

/// Returns matching `(id, group)` pairs for a sidebar search query.
pub(super) fn filter_nav(query: &str) -> Vec<(&'static str, i32)> {
    let trimmed = query.trim().to_ascii_lowercase();
    if trimmed.is_empty() {
        return NAV_SPEC.iter().map(|(id, g, _, _)| (*id, *g)).collect();
    }
    let terms: Vec<&str> = trimmed.split_whitespace().collect();
    NAV_SPEC
        .iter()
        .filter(|(id, _, label, keywords)| {
            let label_low = label.to_ascii_lowercase();
            terms
                .iter()
                .all(|t| id.contains(t) || label_low.contains(t) || keywords.contains(t))
        })
        .map(|(id, g, _, _)| (*id, *g))
        .collect()
}

pub(super) fn nav_entries(query: &str) -> Vec<NavEntry> {
    filter_nav(query)
        .into_iter()
        .map(|(id, group)| NavEntry { id: sv(id), group })
        .collect()
}

impl State {
    pub(super) fn search_nav(&self, query: &str) {
        let ui = self.window.global::<SettingsUi>();
        ui.set_nav_query(sv(query));
        ui.set_nav(model(nav_entries(query)));
    }

    pub(super) fn open_first_nav(&mut self) {
        let query = self.window.global::<SettingsUi>().get_nav_query();
        if let Some((first_id, _)) = filter_nav(query.as_str()).into_iter().next() {
            self.open_page(first_id);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{filter_nav, NAV_SPEC};

    #[test]
    fn empty_query_returns_all_entries() {
        assert_eq!(filter_nav("").len(), NAV_SPEC.len());
        assert_eq!(filter_nav("   ").len(), NAV_SPEC.len());
    }

    #[test]
    fn keyword_matches_expected_pages() {
        let wp = filter_nav("wallpaper");
        assert_eq!(wp, vec![("appearance", 0)]);

        let proxy = filter_nav("proxy");
        assert_eq!(proxy, vec![("general", 0)]);

        let mcp = filter_nav("stdio");
        assert_eq!(mcp, vec![("mcp", 1)]);

        let phone = filter_nav("phone");
        assert_eq!(phone, vec![("remote", 0)]);
    }

    #[test]
    fn multi_term_query_narrows_results() {
        let hits = filter_nav("dark theme");
        assert_eq!(hits, vec![("appearance", 0)]);
    }

    #[test]
    fn unknown_query_returns_empty() {
        assert_eq!(filter_nav("zzzz-nonexistent"), Vec::<(&str, i32)>::new());
    }
}
