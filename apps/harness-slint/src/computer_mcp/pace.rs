//! Pointer and typing pace of computer use: `general.pointerSpeed` in `<HARNESS_HOME>/settings.json`
//! (read-only here; `harness-settings` stays its only writer). Re-read when the file changes, so a new choice
//! applies to the next action without a new session. `HARNESS_MACHINE_GLIDE=0` forces `instant`.

use std::path::Path;
use std::sync::atomic::{AtomicU8, Ordering};
use std::time::{Duration, SystemTime};

use super::Value;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Speed {
    Watch,
    Fast,
    Instant,
}

static CURRENT: AtomicU8 = AtomicU8::new(1);

impl Speed {
    fn parse(value: &str) -> Self {
        match value {
            "watch" => Self::Watch,
            "instant" => Self::Instant,
            _ => Self::Fast,
        }
    }

    /// Speed of the action running now.
    pub(super) fn current() -> Self {
        match CURRENT.load(Ordering::Relaxed) {
            0 => Self::Watch,
            2 => Self::Instant,
            _ => Self::Fast,
        }
    }

    fn set(self) {
        CURRENT.store(
            match self {
                Self::Watch => 0,
                Self::Fast => 1,
                Self::Instant => 2,
            },
            Ordering::Relaxed,
        );
    }

    /// Pause between pointing and pressing, so hover and focus register.
    pub(super) fn pause(self) -> Duration {
        Duration::from_millis(match self {
            Self::Watch => 60,
            Self::Fast => 20,
            Self::Instant => 15,
        })
    }

    /// Total glide time over `distance` pixels (`None` = jump).
    pub(super) fn glide_ms(self, distance: f64) -> Option<f64> {
        match self {
            Self::Watch => Some((120.0 + distance * 0.2).clamp(120.0, 360.0)),
            Self::Fast => Some((40.0 + distance * 0.06).clamp(40.0, 120.0)),
            Self::Instant => None,
        }
    }

    /// Range of the pause after each typed character (`None` = type at once).
    pub(super) fn keystroke_ms(self) -> Option<(u64, u64)> {
        (self == Self::Watch).then_some((30, 80))
    }
}

/// Settings file modification time and the speed read from it.
#[derive(Default)]
pub(super) struct Cache(Option<(SystemTime, Speed)>);

/// Reads the speed for the next action and makes it [`Speed::current`].
pub(super) fn refresh(home: &Path, cache: &mut Cache) {
    if std::env::var("HARNESS_MACHINE_GLIDE")
        .is_ok_and(|v| v == "0" || v.eq_ignore_ascii_case("false"))
    {
        Speed::Instant.set();
        return;
    }
    let path = home.join("settings.json");
    let modified = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
    if let (Some(at), Some((seen, speed))) = (modified, cache.0) {
        if at == seen {
            speed.set();
            return;
        }
    }
    let speed = std::fs::read_to_string(&path)
        .ok()
        .and_then(|text| serde_json::from_str::<Value>(&text).ok())
        .and_then(|v| v["general"]["pointerSpeed"].as_str().map(Speed::parse))
        .unwrap_or(Speed::Fast);
    cache.0 = modified.map(|at| (at, speed));
    speed.set();
}

/// Cheap jitter for typing at a person's pace (not for anything that needs real randomness).
pub(super) fn jitter(lo: u64, hi: u64, seed: &mut u64) -> Duration {
    *seed ^= *seed << 13;
    *seed ^= *seed >> 7;
    *seed ^= *seed << 17;
    Duration::from_millis(lo + *seed % (hi - lo + 1))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]
    use super::*;

    #[test]
    fn speeds_bound_glides_and_pauses() {
        assert!(Speed::Instant.glide_ms(500.0).is_none());
        let fast = Speed::Fast.glide_ms(4000.0).unwrap();
        let watch = Speed::Watch.glide_ms(4000.0).unwrap();
        assert!(fast <= 120.0 && watch <= 360.0 && fast < watch);
        assert!(Speed::Fast.pause() < Speed::Watch.pause());
        assert_eq!(Speed::Watch.keystroke_ms(), Some((30, 80)));
        assert_eq!(Speed::Fast.keystroke_ms(), None);
    }

    #[test]
    fn reads_the_setting_and_follows_changes() {
        let dir = std::env::temp_dir().join(format!("harness-pace-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut cache = Cache::default();
        refresh(&dir, &mut cache);
        assert_eq!(Speed::current(), Speed::Fast, "missing file = fast");
        std::fs::write(
            dir.join("settings.json"),
            r#"{"general":{"pointerSpeed":"watch"}}"#,
        )
        .unwrap();
        refresh(&dir, &mut cache);
        assert_eq!(Speed::current(), Speed::Watch);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn jitter_stays_in_range() {
        let mut seed = 0x9E37_79B9_7F4A_7C15;
        for _ in 0..200 {
            let d = jitter(30, 80, &mut seed).as_millis();
            assert!((30..=80).contains(&d), "{d}");
        }
    }
}
