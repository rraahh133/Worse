//! Set-of-marks: `elements` numbers the controls it lists, `click`/`actions` take `mark: N` instead of x/y,
//! and with `image: true` the screenshot shows a numbered box on every control. A small model then picks
//! a number instead of estimating pixels, and a model without image input can still click by number.

use image::{Rgba, RgbaImage};
use serde_json::{json, Value};

use super::Frame;

/// Most boxes drawn on one image (more turns it into noise).
pub(super) const MAX_DRAWN: usize = 150;

/// One numbered control, in pixels of the image it was listed for.
#[derive(Clone, Copy)]
pub(super) struct Mark {
    pub left: f64,
    pub top: f64,
    pub right: f64,
    pub bottom: f64,
}

impl Mark {
    pub(super) fn centre(&self) -> (f64, f64) {
        (
            (self.left + self.right) / 2.0,
            (self.top + self.bottom) / 2.0,
        )
    }
}

/// The marks of the last `elements` call and the frame their pixels belong to.
#[derive(Default)]
pub(super) struct Marks {
    list: Vec<Mark>,
    frame: Option<Frame>,
}

impl Marks {
    pub(super) fn set(&mut self, list: Vec<Mark>, frame: Frame) {
        self.list = list;
        self.frame = Some(frame);
    }

    /// Replaces `mark` with the x/y of that control, in `args` and in every step of `args.steps`.
    pub(super) fn resolve(&self, args: &mut Value, current: Option<Frame>) -> Result<(), String> {
        self.resolve_one(args, current)?;
        if let Some(steps) = args.get_mut("steps").and_then(Value::as_array_mut) {
            for (i, step) in steps.iter_mut().enumerate() {
                self.resolve_one(step, current)
                    .map_err(|e| format!("step {}: {e}", i + 1))?;
            }
        }
        Ok(())
    }

    fn resolve_one(&self, args: &mut Value, current: Option<Frame>) -> Result<(), String> {
        let Some(n) = args.get("mark").and_then(Value::as_u64) else {
            return Ok(());
        };
        let (Some(frame), Some(current)) = (self.frame, current) else {
            return Err("no marks yet: call elements first".to_owned());
        };
        if !same(frame, current) {
            return Err("the marks belong to an older image size; call elements again".to_owned());
        }
        let index = usize::try_from(n).unwrap_or(usize::MAX);
        let mark = index
            .checked_sub(1)
            .and_then(|i| self.list.get(i))
            .ok_or_else(|| {
                format!(
                    "no mark {n}; the last elements call listed {}",
                    self.list.len()
                )
            })?;
        let (x, y) = mark.centre();
        args["x"] = json!(x.round());
        args["y"] = json!(y.round());
        Ok(())
    }
}

fn same(a: Frame, b: Frame) -> bool {
    a.x == b.x && a.y == b.y && (a.scale - b.scale).abs() < 1e-9
}

const BOX: Rgba<u8> = Rgba([255, 0, 170, 255]);
const LABEL_BG: Rgba<u8> = Rgba([255, 0, 170, 255]);
const LABEL_FG: Rgba<u8> = Rgba([255, 255, 255, 255]);
/// Pixel size of one font dot.
const DOT: u32 = 2;

/// 3x5 digits, one row per byte (bit 2 = left column).
const DIGITS: [[u8; 5]; 10] = [
    [7, 5, 5, 5, 7],
    [2, 6, 2, 2, 7],
    [7, 1, 7, 4, 7],
    [7, 1, 7, 1, 7],
    [5, 5, 7, 1, 1],
    [7, 4, 7, 1, 7],
    [7, 4, 7, 5, 7],
    [7, 1, 1, 1, 1],
    [7, 5, 7, 5, 7],
    [7, 5, 7, 1, 7],
];

/// Draws a box and its number on `image` for the first [`MAX_DRAWN`] marks (numbered from 1).
pub(super) fn draw(image: &mut RgbaImage, marks: &[Mark]) {
    for (i, mark) in marks.iter().take(MAX_DRAWN).enumerate() {
        let (l, t) = (mark.left.max(0.0) as u32, mark.top.max(0.0) as u32);
        let (r, b) = (mark.right.max(0.0) as u32, mark.bottom.max(0.0) as u32);
        outline(image, l, t, r, b);
        label(image, l, t, i + 1);
    }
}

fn put(image: &mut RgbaImage, x: u32, y: u32, color: Rgba<u8>) {
    if x < image.width() && y < image.height() {
        image.put_pixel(x, y, color);
    }
}

fn outline(image: &mut RgbaImage, l: u32, t: u32, r: u32, b: u32) {
    for x in l..=r {
        put(image, x, t, BOX);
        put(image, x, b, BOX);
    }
    for y in t..=b {
        put(image, l, y, BOX);
        put(image, r, y, BOX);
    }
}

fn label(image: &mut RgbaImage, x: u32, y: u32, number: usize) {
    let digits: Vec<usize> = number
        .to_string()
        .bytes()
        .map(|d| usize::from(d - b'0'))
        .collect();
    let count = u32::try_from(digits.len()).unwrap_or(1);
    let (width, height) = (count * 4 * DOT + DOT, 7 * DOT);
    for dy in 0..height {
        for dx in 0..width {
            put(image, x + dx, y + dy, LABEL_BG);
        }
    }
    for (i, digit) in digits.iter().enumerate() {
        let left = x + DOT + u32::try_from(i).unwrap_or(0) * 4 * DOT;
        for (row, bits) in DIGITS[*digit].iter().enumerate() {
            for col in 0..3u32 {
                if bits & (4 >> col) != 0 {
                    let top = y + DOT + u32::try_from(row).unwrap_or(0) * DOT;
                    for py in 0..DOT {
                        for px in 0..DOT {
                            put(image, left + col * DOT + px, top + py, LABEL_FG);
                        }
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    fn frame() -> Frame {
        Frame {
            x: 0,
            y: 0,
            scale: 0.5,
        }
    }

    fn marks() -> Marks {
        let mut m = Marks::default();
        m.set(
            vec![Mark {
                left: 10.0,
                top: 20.0,
                right: 30.0,
                bottom: 40.0,
            }],
            frame(),
        );
        m
    }

    #[test]
    fn mark_becomes_the_centre_of_its_control() {
        let mut args = json!({"mark": 1});
        marks().resolve(&mut args, Some(frame())).unwrap();
        assert_eq!(
            (args["x"].as_f64(), args["y"].as_f64()),
            (Some(20.0), Some(30.0))
        );
        let mut batch = json!({"steps": [{"do": "click", "mark": 1}]});
        marks().resolve(&mut batch, Some(frame())).unwrap();
        assert_eq!(batch["steps"][0]["x"].as_f64(), Some(20.0));
    }

    #[test]
    fn unknown_or_stale_marks_are_refused() {
        assert!(marks()
            .resolve(&mut json!({"mark": 2}), Some(frame()))
            .is_err());
        assert!(marks()
            .resolve(&mut json!({"mark": 0}), Some(frame()))
            .is_err());
        let other = Frame {
            x: 0,
            y: 0,
            scale: 0.6,
        };
        assert!(marks()
            .resolve(&mut json!({"mark": 1}), Some(other))
            .is_err());
        assert!(Marks::default()
            .resolve(&mut json!({"mark": 1}), Some(frame()))
            .is_err());
    }

    #[test]
    fn drawing_stays_inside_the_image() {
        let mut image = RgbaImage::new(20, 20);
        let edge = Mark {
            left: 15.0,
            top: 15.0,
            right: 40.0,
            bottom: 40.0,
        };
        draw(&mut image, &[edge; 12]);
        assert_eq!(*image.get_pixel(15, 15), LABEL_BG);
    }
}
