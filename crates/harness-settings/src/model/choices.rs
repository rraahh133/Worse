//! Small choice enums of the settings tree (language, theme, composer keys, computer-use pace).

use super::{Deserialize, Serialize};

/// UI language. `System` follows the OS locale.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Language {
    #[default]
    #[serde(rename = "system")]
    System,
    #[serde(rename = "en-US")]
    EnUs,
    #[serde(rename = "zh-CN")]
    ZhCn,
}

impl Language {
    /// Parses a stored tag (`system`, `en-US`, `zh-CN`, case-insensitive; `en`/`zh` prefixes accepted).
    #[must_use]
    pub fn from_tag(tag: &str) -> Option<Self> {
        let lower = tag.trim().to_ascii_lowercase();
        match lower.as_str() {
            "system" | "" => Some(Self::System),
            t if t.starts_with("zh") => Some(Self::ZhCn),
            t if t.starts_with("en") => Some(Self::EnUs),
            _ => None,
        }
    }
}

/// Colour theme.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ThemePref {
    #[default]
    System,
    Light,
    Dark,
}

/// Follow-up message while a turn runs.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum FollowUp {
    /// Queue it for after the turn.
    #[default]
    Queue,
    /// Steer the running turn (called guide in the old app).
    #[serde(alias = "guide")]
    Steer,
}

/// Composer send key.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ComposerSend {
    #[default]
    Enter,
    ModEnter,
}

/// How fast computer use (Machine mode) moves the pointer and types.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PointerSpeed {
    /// Eased glides and typing at a person's pace, easy to follow on screen.
    Watch,
    #[default]
    Fast,
    /// Jumps and types at once.
    Instant,
}
