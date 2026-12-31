//! A pet worn instead of the drawing of a character (`crate::pets`): flat frames cut from a sheet in the layout Codex
//! uses for its pets, one motion per row.
#![allow(
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    clippy::cast_sign_loss
)]

use super::art::{Picture, Size};
use super::motion::Motion;
use image::{imageops, Rgba, RgbaImage};
use slint::{Image, Rgba8Pixel, SharedPixelBuffer};

/// Rows of the sheet that are shown, and the pictures in each.
const FRAMES: [u32; 9] = [6, 8, 8, 4, 5, 8, 6, 6, 6];
/// Window units at size 1: how tall one stands, and the widest it gets.
const TALL: f32 = 21.0;
const WIDE: f32 = 30.0;

/// A part of a cell: left, top, right, bottom.
type Part = (u32, u32, u32, u32);

pub(crate) struct Outfit {
    /// By row, all cut to the same part of the cell.
    rows: Vec<Vec<RgbaImage>>,
    /// Width and height of the pet at rest, in points of the sheet.
    body: (f32, f32),
    /// The ground below the middle of the cut part.
    ground: f32,
}

fn seen(picture: &RgbaImage) -> Option<Part> {
    let mut part: Option<Part> = None;
    for (x, y, p) in picture.enumerate_pixels() {
        if p.0[3] > 24 {
            let (l, t, r, b) = part.unwrap_or((x, y, x + 1, y + 1));
            part = Some((l.min(x), t.min(y), r.max(x + 1), b.max(y + 1)));
        }
    }
    part
}

/// Row and pictures per second. `right`: the way it looks.
fn row(motion: Motion, right: bool) -> (usize, f32) {
    match motion {
        Motion::Walk if right => (1, 10.0),
        Motion::Walk => (2, 10.0),
        Motion::Wave | Motion::Done => (3, 5.0),
        Motion::Startled | Motion::Dance | Motion::Juggle | Motion::Lift => (4, 6.0),
        Motion::Dizzy => (5, 6.0),
        Motion::Ask => (6, 4.0),
        Motion::Read | Motion::Search | Motion::Test | Motion::Think | Motion::Plan => (8, 5.0),
        Motion::Rest | Motion::Sleep | Motion::Coffee | Motion::Music | Motion::Yoga => (0, 4.0),
        _ => (7, 7.0),
    }
}

impl Outfit {
    /// Cuts a sheet with cells of this size; `None` when the pet at rest is empty.
    pub fn cut(sheet: &RgbaImage, cell: (u32, u32)) -> Option<Self> {
        let (w, h) = cell;
        let cells: Vec<Vec<RgbaImage>> = (0u32..)
            .zip(FRAMES)
            .map(|(row, count)| {
                (0..count)
                    .map(|i| imageops::crop_imm(sheet, i * w, row * h, w, h).to_image())
                    .collect()
            })
            .collect();
        let (left, top, right, bottom) = seen(cells.first()?.first()?)?;
        let all = cells.iter().flatten().filter_map(seen);
        let around = all.reduce(|a, b| (a.0.min(b.0), a.1.min(b.1), a.2.max(b.2), a.3.max(b.3)))?;
        // The middle of the pet at rest stays the middle of the cut part.
        let middle = (left + right) / 2;
        let half = (middle.saturating_sub(around.0))
            .max(around.2.saturating_sub(middle))
            .max(1);
        let from = middle.saturating_sub(half);
        let part = (
            from,
            around.1,
            (middle + half).min(w) - from,
            around.3 - around.1,
        );
        let rows = cells
            .iter()
            .map(|row| {
                row.iter()
                    .map(|c| imageops::crop_imm(c, part.0, part.1, part.2, part.3).to_image())
                    .collect()
            })
            .collect();
        Some(Self {
            rows,
            body: ((right - left) as f32, (bottom - top) as f32),
            ground: bottom as f32 - (around.1 + around.3) as f32 / 2.0,
        })
    }

    /// Window units per point of the sheet at size 1.
    fn per(&self) -> f32 {
        (TALL / self.body.1).min(WIDE / self.body.0)
    }

    pub(super) fn size(&self, unit: f32) -> Size {
        let per = unit * self.per();
        let h = self.body.1 * per;
        Size {
            w: self.body.0 * per,
            h,
            feet: h / 2.0,
        }
    }

    /// Row and column to show; a row without pictures shows the pet at rest.
    pub(super) fn frame(&self, motion: Motion, beat: f32, yaw: f32) -> (u8, u8) {
        let (row, pace) = row(motion, yaw >= 0.0);
        let count = self.rows[row].len();
        let column = (beat.max(0.0) * pace) as usize % count;
        if self.rows[row][column].pixels().all(|p| p.0[3] == 0) {
            return (0, 0);
        }
        (row as u8, column as u8)
    }

    /// `scale`: screen points per window unit.
    pub(super) fn draw(&self, frame: (u8, u8), scale: f32) -> Image {
        let mut picture = self.rows[usize::from(frame.0)][usize::from(frame.1)].clone();
        // 修复：直接缩小时透明像素的颜色会混进边缘，先乘上透明度再缩放。
        for Rgba([r, g, b, a]) in picture.pixels_mut() {
            for c in [r, g, b] {
                *c = (u16::from(*c) * u16::from(*a) / 255) as u8;
            }
        }
        let per = self.per() * scale;
        let side = |points: u32| ((points as f32 * per).round() as u32).max(1);
        let (w, h) = (side(picture.width()), side(picture.height()));
        let small = imageops::resize(&picture, w, h, imageops::FilterType::Triangle);
        Image::from_rgba8_premultiplied(SharedPixelBuffer::<Rgba8Pixel>::clone_from_slice(
            small.as_raw(),
            w,
            h,
        ))
    }

    pub(super) fn picture(&self, image: Image) -> Picture {
        let (w, h) = self.rows[0][0].dimensions();
        Picture {
            image,
            w: w as f32 / self.body.0,
            h: h as f32 / self.body.1,
            up: self.ground / self.body.1 - 0.5,
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::{Motion, Outfit, FRAMES};
    use image::{Rgba, RgbaImage};

    /// Cells of 20x30 with a body of 8x10 whose feet are at 25; the jump is higher.
    fn sheet() -> RgbaImage {
        let mut sheet = RgbaImage::new(160, 270);
        for (row, count) in (0u32..).zip(FRAMES) {
            for i in 0..count {
                let up = if row == 4 { 10 } else { 0 };
                for y in 15 - up..25 - up {
                    for x in 6..14 {
                        sheet.put_pixel(i * 20 + x, row * 30 + y, Rgba([200, 90, 30, 255]));
                    }
                }
            }
        }
        sheet
    }

    #[test]
    fn a_pet_keeps_its_ground_and_its_shape() {
        let outfit = Outfit::cut(&sheet(), (20, 30)).unwrap();
        let size = outfit.size(3.0);
        assert!((size.h - 63.0).abs() < 0.01 && (size.w - 50.4).abs() < 0.01);
        assert!((size.feet * 2.0 - size.h).abs() < 0.01);
        let image = outfit.draw((0, 0), 6.0);
        let view = outfit.picture(image);
        // The cut part reaches from the top of the jump to the ground.
        assert!((view.h - 2.0).abs() < 0.01 && (view.up - 0.5).abs() < 0.01);
        assert_eq!(view.image.size().height, 252);
    }

    #[test]
    fn motions_have_their_row() {
        let outfit = Outfit::cut(&sheet(), (20, 30)).unwrap();
        assert_eq!(outfit.frame(Motion::Walk, 0.0, 0.7).0, 1);
        assert_eq!(outfit.frame(Motion::Walk, 0.0, -0.7).0, 2);
        assert_eq!(outfit.frame(Motion::Type, 0.2, 0.0), (7, 1));
        assert_eq!(outfit.frame(Motion::Rest, 100.0, 0.0).0, 0);
        assert!(Outfit::cut(&RgbaImage::new(160, 270), (20, 30)).is_none());
    }
}
