//! Typed settings (spec §9.1.1). Every field has a serde default, so a missing or partial file yields defaults.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

mod choices;
mod sections;

pub use choices::{CompactAt, ComposerSend, FollowUp, Language, PointerSpeed, ThemePref};
pub use sections::{
    AgentPrefs, MemorySettings, NotificationSettings, OrchestraSettings, RemoteSettings,
    SecuritySettings, SetupSettings, UpdateSettings,
};

/// Schema version this build reads and writes.
pub const SCHEMA_VERSION: u64 = 1;

/// Current sidebar design (`appearance.sidebarDesign`).
const SIDEBAR_DESIGN: u16 = 1;

/// Root of `settings.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Settings {
    pub schema_version: u64,
    pub general: GeneralSettings,
    pub appearance: AppearanceSettings,
    pub notifications: NotificationSettings,
    pub updates: UpdateSettings,
    /// Keyboard shortcut overrides: command id → bindings (verbatim strings). Defaults live in the UI keymap.
    pub shortcuts: BTreeMap<String, Vec<String>>,
    /// Per agent id preferences.
    pub agents: BTreeMap<String, AgentPrefs>,
    pub memory: MemorySettings,
    /// First-run setup (phase-9-parity.md §9.10).
    pub setup: SetupSettings,
    /// Phone access (phase-12-remote-phone.md): local HTTP server + tunnel.
    pub remote: RemoteSettings,
    /// Orchestra page: delegation defaults (settings redesign S3).
    #[serde(default)]
    pub orchestra: OrchestraSettings,
    /// Security page (security-panel.md §5): dependency audit and commit gate.
    #[serde(default)]
    pub security: SecuritySettings,
    #[serde(default)]
    pub research: ResearchSettings,
    /// Skill trigger health check (skill-health.md): the opt-in live check only.
    #[serde(default)]
    pub skill_health: SkillHealthSettings,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct ResearchSettings {
    pub fact_check: bool,
}

impl Default for ResearchSettings {
    fn default() -> Self {
        Self { fact_check: true }
    }
}

/// Skill trigger health check (skill-health.md): the live check spends the user's quota, so it is off by default.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct SkillHealthSettings {
    /// Run skill-reach against a real CLI. Harness only builds the command; the user starts it.
    pub live_check: bool,
    /// skill-reach binary, resolved on `PATH` unless this is an absolute path.
    pub binary: String,
}

impl Default for SkillHealthSettings {
    fn default() -> Self {
        Self {
            live_check: false,
            binary: "reach".into(),
        }
    }
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            schema_version: SCHEMA_VERSION,
            general: GeneralSettings::default(),
            appearance: AppearanceSettings::default(),
            notifications: NotificationSettings::default(),
            updates: UpdateSettings::default(),
            shortcuts: BTreeMap::new(),
            agents: BTreeMap::new(),
            memory: MemorySettings::default(),
            setup: SetupSettings::default(),
            remote: RemoteSettings::default(),
            orchestra: OrchestraSettings::default(),
            security: SecuritySettings::default(),
            research: ResearchSettings::default(),
            skill_health: SkillHealthSettings::default(),
        }
    }
}

impl Settings {
    /// Copy with every bounded field clamped to its range (applied on load and on every patch).
    #[must_use]
    pub fn normalized(mut self) -> Self {
        let a = &mut self.appearance;
        a.ui_font_size = a.ui_font_size.clamp(12, 20);
        a.code_font_size = a.code_font_size.clamp(10, 24);
        a.zoom_percent = a.zoom_percent.clamp(80, 150);
        let t = &mut self.general.terminal;
        t.font_size = t.font_size.clamp(8, 32);
        self.general.auto_archive_days = self.general.auto_archive_days.clamp(1, 3650);
        self.orchestra.max_concurrent = self.orchestra.max_concurrent.max(1);
        self.orchestra.max_nested_per_subagent = self.orchestra.max_nested_per_subagent.max(1);
        self.orchestra.canvas_zoom = self.orchestra.canvas_zoom.clamp(40, 200);
        // A privileged or zero port cannot be bound by an unprivileged process: fall back to the default.
        if self.remote.port < 1024 {
            self.remote.port = RemoteSettings::default().port;
        }
        self.schema_version = SCHEMA_VERSION;
        self
    }

    /// Preferences of `agent_id` (defaults when not set).
    #[must_use]
    pub fn agent(&self, agent_id: &str) -> AgentPrefs {
        self.agents.get(agent_id).cloned().unwrap_or_default()
    }
}
/// General page.
#[allow(clippy::struct_excessive_bools)]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct GeneralSettings {
    pub language: Language,
    pub terminal: TerminalSettings,
    pub proxy: ProxySettings,
    /// Legacy switch that was never read (it defaulted to on while the app drew on the CPU); kept so old
    /// settings files load. `gpu_rendering` is the real one.
    pub hardware_acceleration: bool,
    /// Draw with the GPU (Skia on OpenGL / Direct3D / Metal) instead of the CPU. Smoother on very large
    /// screens and with animated wallpapers, at about 170 MB more memory. On by default. Takes effect after restart.
    pub gpu_rendering: bool,
    pub follow_up: FollowUp,
    pub composer_send: ComposerSend,
    pub show_reasoning: bool,
    pub show_todos: bool,
    pub group_exploration: bool,
    pub group_terminal: bool,
    pub group_file_changes: bool,
    pub auto_archive: bool,
    pub auto_archive_days: u32,
    pub auto_compact: bool,
    /// How early auto-compact runs.
    pub compact_at: CompactAt,
    /// Memory hooks of the PLUR CLI (`npx @plur-ai/cli hook-*`) in the Claude Code accounts Harness runs.
    /// Off moves them aside (`<account>/harness-disabled-hooks.json`) so no extra turns or injections happen.
    pub plur_hooks: bool,
    pub last_workspace: Option<String>,
    /// Open Harness when the user signs in (settings S1 "Launch at startup").
    pub launch_at_startup: bool,
    /// Debug mode: record every message Harness sends to agents (prompts with Harness's injected context,
    /// session setup, MCP servers, token usage) to `<home>/logs/debug/`, viewable in Settings › Debug.
    pub debug_mode: bool,
    /// Computer use pointer and typing speed (read by the `--computer-mcp` helper).
    pub pointer_speed: PointerSpeed,
}

impl Default for GeneralSettings {
    fn default() -> Self {
        Self {
            language: Language::System,
            terminal: TerminalSettings::default(),
            proxy: ProxySettings::default(),
            hardware_acceleration: true,
            gpu_rendering: true,
            follow_up: FollowUp::Queue,
            composer_send: ComposerSend::Enter,
            show_reasoning: true,
            show_todos: true,
            group_exploration: true,
            group_terminal: true,
            group_file_changes: true,
            auto_archive: false,
            auto_archive_days: 30,
            auto_compact: true,
            compact_at: CompactAt::Balanced,
            plur_hooks: true,
            last_workspace: None,
            launch_at_startup: false,
            debug_mode: false,
            pointer_speed: PointerSpeed::Fast,
        }
    }
}

/// Integrated terminal.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct TerminalSettings {
    pub inherit_system_profile: bool,
    pub font_family: Option<String>,
    pub font_size: u16,
    pub shell: Option<String>,
}

impl Default for TerminalSettings {
    fn default() -> Self {
        Self {
            inherit_system_profile: true,
            font_family: None,
            font_size: 13,
            shell: None,
        }
    }
}

/// Network proxy passed to agent CLIs (env) in 9.5.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct ProxySettings {
    pub http_proxy: Option<String>,
    pub no_proxy: Option<String>,
    pub ca_cert_path: Option<String>,
}

/// Appearance page.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
#[allow(clippy::struct_excessive_bools)]
pub struct AppearanceSettings {
    pub theme: ThemePref,
    /// "geist" | "nunito" | "jakarta" | "inter" | "system".
    pub ui_font: String,
    pub home_glass: String,
    pub ui_font_size: u16,
    pub zoom_percent: u16,
    pub code_theme_light: String,
    pub code_theme_dark: String,
    pub line_numbers: bool,
    pub wrap_lines: bool,
    pub code_font_size: u16,
    /// Use the OS window frame (Windows title bar + native resize / snap) instead of the custom
    /// borderless chrome. Applied at startup: winit cannot switch decorations on a live window.
    pub native_frame: bool,
    /// Accent colour "#RRGGBB" (settings S2 swatches).
    pub accent_color: String,
    /// "compact" | "comfortable".
    pub density: String,
    pub reduce_motion: bool,
    /// Context-use ring next to each session in the sidebar.
    pub show_token_usage: bool,
    /// Unicode animation beside "Thinking…": "scan" | "bars" | "pulse" | "quads" | "charge" | "moon" |
    /// "cipher" | "chevrons" | "bunny" | "shuffle" (a different one every turn).
    pub thinking_style: String,
    /// Words beside it: "plain" ("Thinking…") | "playful" (a rotating set).
    pub status_words: String,
    /// Generation speed ("tok/s") beside the working line and under each finished answer.
    pub show_token_speed: bool,
    /// Unicode field at the window edges: "dither" | "rain" | "stars" | "circuit" | "none".
    pub backdrop_field: String,
    /// When the field moves: "home" (empty chat only) | "always" | "off".
    pub backdrop_motion: String,
    /// Wallpaper behind the window: path of an image or an animated GIF / WebP ("" = none).
    pub wallpaper_path: String,
    /// Blur of the wallpaper, 0..=40 (pixels of a 1440 px wide window).
    pub wallpaper_blur: u16,
    /// How much of the canvas colour lies over the wallpaper, percent 0..=95.
    pub wallpaper_dim: u16,
    /// See-through window: the desktop shows behind Harness instead of the canvas or a wallpaper, under a
    /// veil of `wallpaper_dim`. Needs a GPU renderer; takes effect after restart.
    pub window_clear: bool,
    /// Sidebar card: "glass" | "solid" | "clear".
    pub sidebar_style: String,
    /// Colour wash over the sidebar card, "#RRGGBB" ("" = theme default).
    pub sidebar_tint: String,
    /// Prompt box: "glass" | "solid".
    pub composer_style: String,
    /// Side panel (files, git, terminal) and grid widgets: "glass" | "solid" | "clear".
    pub pane_style: String,
    /// Colour wash over the side panel, "#RRGGBB" ("" = theme default).
    pub pane_tint: String,
    /// Top bar above the chat: "clear" (floats on the backdrop) | "glass" | "solid".
    pub topbar_style: String,
    /// Card corners: "square" | "soft" | "round".
    pub corners: String,
    /// Line under each sidebar session title: "full" (agent · time) | "time" | "none".
    pub session_meta: String,
    /// Agent-colour dot before each sidebar session.
    pub agent_dot: bool,
    /// Account card (workspace, plan usage, settings) at the bottom of the sidebar.
    pub account_card: bool,
    /// The sessions as small characters that live in the window.
    pub crew: bool,
    /// Their size: "small" | "medium" | "large".
    pub crew_size: String,
    /// The most of them at once.
    pub crew_count: u32,
    /// They go all over the window; off = only at the bottom of the sidebar.
    pub crew_roam: bool,
    /// Their speech bubbles: the step a session is on, or what it needs.
    pub crew_talk: bool,
    /// Pets they wear: `claude=<pet>` (a folder in `<HARNESS_HOME>/pets`); `-codex`: its default pet is removed.
    pub crew_pets: String,
    /// "On work" card at the bottom of the sidebar: sessions whose turn is running.
    pub on_work: bool,
    /// Top of the sidebar: "button" (large New session button + search box) | "list" | "icons".
    pub sidebar_actions: String,
    /// Sidebar title row: "full" (mascot + name) | "logo" | "none".
    pub brand: String,
    /// Back / forward arrows in the sidebar title row.
    pub nav_arrows: bool,
    /// The "Sessions" header (with its New group button) above the list.
    pub section_labels: bool,
    /// Snap layout: "classic" | "mirror" (sessions right) | "focus" (no sidebar) | "ide" | "studio" |
    /// "code" (editor + chat) | "grid" (the user's own widget grid, `grid_layout`).
    pub arrangement: String,
    /// Which sidebar design the options above were chosen for; a file from before the redesign has none.
    pub sidebar_design: u16,
    /// Widgets of the "grid" arrangement: `id:col,row,w,h` joined by `;` on a 12×12 grid ("" = default).
    pub grid_layout: String,
}

impl AppearanceSettings {
    /// Puts the parts of the sidebar back to the defaults of the current design; every other choice stays.
    pub(crate) fn adopt_sidebar_design(&mut self) {
        let design = Self::default();
        self.session_meta = design.session_meta;
        self.agent_dot = design.agent_dot;
        self.account_card = design.account_card;
        self.sidebar_actions = design.sidebar_actions;
        self.brand = design.brand;
        self.nav_arrows = design.nav_arrows;
        self.section_labels = design.section_labels;
        self.sidebar_design = SIDEBAR_DESIGN;
    }
}

impl Default for AppearanceSettings {
    fn default() -> Self {
        Self {
            theme: ThemePref::System,
            ui_font: "geist".into(),
            home_glass: "hour".into(),
            ui_font_size: 14,
            zoom_percent: 100,
            code_theme_light: "github-light".into(),
            code_theme_dark: "github-dark".into(),
            line_numbers: true,
            wrap_lines: false,
            code_font_size: 13,
            native_frame: true,
            accent_color: "#FF8F2B".into(),
            density: "comfortable".into(),
            reduce_motion: false,
            show_token_usage: true,
            thinking_style: "scan".into(),
            status_words: "plain".into(),
            show_token_speed: true,
            backdrop_field: "dither".into(),
            backdrop_motion: "home".into(),
            wallpaper_path: String::new(),
            wallpaper_blur: 8,
            wallpaper_dim: 55,
            window_clear: false,
            sidebar_style: "glass".into(),
            sidebar_tint: String::new(),
            composer_style: "solid".into(),
            pane_style: "glass".into(),
            pane_tint: String::new(),
            topbar_style: "clear".into(),
            corners: "soft".into(),
            session_meta: "none".into(),
            agent_dot: true,
            account_card: true,
            crew: true,
            crew_size: "medium".into(),
            crew_count: 3,
            crew_roam: true,
            crew_talk: true,
            crew_pets: String::new(),
            on_work: true,
            sidebar_actions: "button".into(),
            brand: "full".into(),
            nav_arrows: false,
            section_labels: true,
            arrangement: "classic".into(),
            sidebar_design: SIDEBAR_DESIGN,
            grid_layout: String::new(),
        }
    }
}

#[cfg(test)]
mod tests;
