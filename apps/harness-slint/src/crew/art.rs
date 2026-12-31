//! The pictures of the characters: drawings in `art/*.png` made solid by `voxel.rs`. Clawd has a clip for every
//! motion (`clawd.rs`), the others six poses side by side. A view is drawn once and kept for a while.
#![allow(
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    clippy::cast_sign_loss
)]

use super::clawd;
use super::motion::{Motion, RATE};
use super::outfit::Outfit;
use super::voxel::{Solid, PITCH};
use image::RgbaImage;
use slint::{Image, Rgba8Pixel, SharedPixelBuffer};
use std::collections::{HashMap, HashSet};
use std::f32::consts::TAU;

/// Views around a full turn.
const TURNS: i32 = 40;
/// Kept views; a clip is 32 at most.
const KEEP: usize = 320;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Kind {
    Claude,
    Codex,
    Antigravity,
    Other,
}

impl Kind {
    /// By the display name of an agent, like `AgentLogo.key` in the UI.
    pub fn of(agent: &str) -> Self {
        let name = agent.to_lowercase();
        if name.starts_with("claude") || name == "anthropic" {
            Self::Claude
        } else if name.starts_with("codex") {
            Self::Codex
        } else if name.starts_with("agy") || name.starts_with("antigravity") {
            Self::Antigravity
        } else {
            Self::Other
        }
    }

    /// Window units of a cell at size 1: the drawing of Codex is three times as fine.
    fn cell(self) -> f32 {
        match self {
            Self::Codex => 1.0 / 3.0,
            Self::Claude => 1.2,
            _ => 1.0,
        }
    }
}

/// Column of a pose in the pictures.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum Pose {
    Rest,
    Step,
    Work,
    Call,
    Sleep,
    Fail,
}

/// Width and height of a character and the ground below its middle, in window units.
#[derive(Clone, Copy)]
pub(super) struct Size {
    pub w: f32,
    pub h: f32,
    pub feet: f32,
}

/// A view: its size against that of the character, whose middle is `up` below the middle of the picture.
#[derive(Clone, Default)]
pub(super) struct Picture {
    pub image: Image,
    pub w: f32,
    pub h: f32,
    pub up: f32,
}

/// Which drawing: the picture of a clip, or the pose.
type Cell = (Kind, u8, u8);

#[derive(Default)]
pub(super) struct Gallery {
    sheets: HashMap<Kind, Option<RgbaImage>>,
    solids: HashMap<Cell, Option<Solid>>,
    views: HashMap<(Cell, i32), Image>,
    /// Pets worn instead of the drawings, and their pictures by row and column.
    worn: HashMap<Kind, Outfit>,
    flat: HashMap<(Kind, (u8, u8)), Image>,
    /// Drawings the user removed: without a pet to wear there is no such character.
    gone: HashSet<Kind>,
    /// Points per window unit of the kept views.
    scale: f32,
}

fn sheet(kind: Kind) -> Option<RgbaImage> {
    let bytes: &[u8] = match kind {
        Kind::Claude => include_bytes!("art/clawd.png"),
        Kind::Codex => include_bytes!("art/codex.png"),
        Kind::Antigravity => include_bytes!("art/antigravity.png"),
        Kind::Other => include_bytes!("art/other.png"),
    };
    let sheet = image::load_from_memory_with_format(bytes, image::ImageFormat::Png);
    Some(sheet.ok()?.to_rgba8())
}

/// Middle to ground of a view `h` cells high.
fn feet(h: f32) -> f32 {
    h / 2.0 * PITCH.cos()
}

impl Gallery {
    fn solid(&mut self, cell: Cell) -> Option<&Solid> {
        let (kind, column, row) = cell;
        let sheet = self.sheets.entry(kind).or_insert_with(|| sheet(kind));
        self.solids
            .entry(cell)
            .or_insert_with(|| {
                let sheet = sheet.as_ref()?;
                let (w, h) = if kind == Kind::Claude {
                    clawd::CELLS
                } else {
                    (sheet.width() as usize / 6, sheet.height() as usize)
                };
                let (left, top) = (usize::from(column) * w, usize::from(row) * h);
                let cells: Vec<[u8; 4]> = (0..w * h)
                    .map(|i| {
                        sheet
                            .get_pixel_checked((left + i % w) as u32, (top + i / w) as u32)
                            .map_or([0; 4], |p| p.0)
                    })
                    .collect();
                Some(match kind {
                    Kind::Claude => clawd::solid(cells),
                    Kind::Codex => Solid::new(w, h, cells, 3),
                    Kind::Antigravity => Solid::new(w, h, cells, 1),
                    Kind::Other => Solid::new(w, h, cells, 0),
                })
            })
            .as_ref()
    }

    /// Puts a pet on, or takes it off.
    pub fn dress(&mut self, kind: Kind, outfit: Option<Outfit>) {
        self.flat.retain(|(k, _), _| *k != kind);
        match outfit {
            Some(outfit) => self.worn.insert(kind, outfit),
            None => self.worn.remove(&kind),
        };
    }

    pub fn keep(&mut self, kind: Kind, keep: bool) {
        if keep {
            self.gone.remove(&kind);
        } else {
            self.gone.insert(kind);
        }
    }

    pub fn shown(&self, kind: Kind) -> bool {
        self.worn.contains_key(&kind) || !self.gone.contains(&kind)
    }

    /// Whether every motion of it is a clip.
    pub fn clips(&self, kind: Kind) -> bool {
        kind == Kind::Claude || self.worn.contains_key(&kind)
    }

    /// `unit`: window units per cell.
    pub fn size(&mut self, kind: Kind, unit: f32) -> Size {
        if let Some(outfit) = self.worn.get(&kind) {
            return outfit.size(unit);
        }
        let cell = unit * kind.cell();
        let (w, h, down) = if kind == Kind::Claude {
            let (w, h) = clawd::BODY;
            (w + 3.0, h + 3.0, feet(h))
        } else {
            self.solid((kind, 0, 0)).map_or((1.0, 1.0, 0.0), |s| {
                let (w, h) = s.frame();
                (w, h, s.feet())
            })
        };
        Size {
            w: w * cell,
            h: h * cell,
            feet: down * cell,
        }
    }

    /// `beat`: seconds since the motion began; `scale`: screen points per cell at size 1.
    pub fn view(&mut self, kind: Kind, motion: Motion, beat: f32, yaw: f32, scale: f32) -> Picture {
        if (self.scale - scale).abs() > 0.01 || self.views.len() > KEEP {
            self.views.clear();
            self.flat.clear();
            self.scale = scale;
        }
        if let Some(outfit) = self.worn.get(&kind) {
            let frame = outfit.frame(motion, beat, yaw);
            let image = self.flat.entry((kind, frame));
            let image = image.or_insert_with(|| outfit.draw(frame, scale)).clone();
            return outfit.picture(image);
        }
        let cell = if kind == Kind::Claude {
            let at = (beat * RATE) as u32 % u32::from(motion.length());
            (kind, at as u8, motion as u8)
        } else {
            (kind, motion.pose(beat) as u8, 0)
        };
        let turn = ((yaw / TAU * TURNS as f32).round() as i32).rem_euclid(TURNS);
        let size = self.size(kind, 1.0);
        let kept = self.views.get(&(cell, turn)).cloned();
        let Some(solid) = self.solid(cell) else {
            return Picture::default();
        };
        let (w, h) = solid.frame();
        let per = kind.cell();
        let (w, h, up) = (
            w * per / size.w,
            h * per / size.h,
            (solid.feet() * per - size.feet) / size.h,
        );
        if let Some(image) = kept {
            return Picture { image, w, h, up };
        }
        let angle = turn as f32 / TURNS as f32 * TAU;
        let view = solid.view(angle, scale * per);
        let image = Image::from_rgba8(SharedPixelBuffer::<Rgba8Pixel>::clone_from_slice(
            &view.rgba,
            view.side as u32,
            view.tall as u32,
        ));
        self.views.insert((cell, turn), image.clone());
        Picture { image, w, h, up }
    }
}

#[cfg(test)]
mod tests {
    use super::{Gallery, Kind};
    use crate::crew::motion::{Motion, RATE};

    #[test]
    fn every_motion_of_every_character_can_be_drawn() {
        let mut art = Gallery::default();
        for kind in [Kind::Claude, Kind::Codex, Kind::Antigravity, Kind::Other] {
            for motion in [Motion::Rest, Motion::Type, Motion::Sleep, Motion::Lift] {
                let last = f32::from(motion.length() - 1) / RATE;
                for beat in [0.0, last] {
                    let view = art.view(kind, motion, beat, 0.6, 2.0);
                    assert!(view.image.size().width > 20, "{kind:?} {motion:?}");
                    let buffer = view.image.to_rgba8();
                    assert!(
                        buffer.is_some_and(|b| b.as_slice().iter().any(|p| p.a > 0)),
                        "{kind:?} {motion:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn a_removed_drawing_is_gone_for_its_kind_only() {
        let mut art = Gallery::default();
        art.keep(Kind::Codex, false);
        assert!(!art.shown(Kind::Codex) && art.shown(Kind::Claude));
        art.keep(Kind::Codex, true);
        assert!(art.shown(Kind::Codex));
    }

    #[test]
    fn agents_get_their_own_character() {
        assert_eq!(Kind::of("Claude Code"), Kind::Claude);
        assert_eq!(Kind::of("Codex"), Kind::Codex);
        assert_eq!(Kind::of("agy 2"), Kind::Antigravity);
        assert_eq!(Kind::of("DeepSeek"), Kind::Other);
    }
}
