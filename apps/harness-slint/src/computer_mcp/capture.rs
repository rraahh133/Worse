//! Screen capture for `harness-computer`: one monitor, downscaled to `MAX_SIDE`, plus a small grayscale copy
//! used to tell whether the screen changed and when it stopped changing after an action.

use std::fmt::Write as _;
use std::time::{Duration, Instant};

use image::{GrayImage, RgbaImage};

use super::{Frame, MAX_SIDE};

/// Width of the change-detection copy.
const THUMB_WIDTH: u32 = 160;
/// A thumbnail pixel counts as changed when its gray value moves by more than this.
const PIXEL_DELTA: u8 = 12;
/// Two frames in a row closer than this (share of pixels) mean the screen settled.
const STILL: f32 = 0.002;

pub(super) struct Shot {
    pub image: RgbaImage,
    pub thumb: GrayImage,
    pub frame: Frame,
    pub monitor: usize,
}

/// Capture monitor `monitor` (the primary one when `None`), downscaled to `MAX_SIDE`.
pub(super) fn grab(monitor: Option<usize>) -> Result<Shot, String> {
    grab_at(monitor, MAX_SIDE)
}

/// [`grab`] with its own longest side (`HIGH_SIDE` for small text).
pub(super) fn grab_at(monitor: Option<usize>, max_side: u32) -> Result<Shot, String> {
    let monitors = xcap::Monitor::all().map_err(|e| e.to_string())?;
    let index = match monitor {
        Some(i) => i,
        None => monitors
            .iter()
            .position(|m| m.is_primary().unwrap_or(false))
            .unwrap_or(0),
    };
    let chosen = monitors
        .get(index)
        .ok_or_else(|| "no such monitor".to_owned())?;
    let raw = chosen.capture_image().map_err(|e| e.to_string())?;
    let (w, h) = raw.dimensions();
    let long = w.max(h).max(1);
    let scale = if long > max_side {
        f64::from(max_side) / f64::from(long)
    } else {
        1.0
    };
    let image = if scale < 1.0 {
        image::imageops::resize(
            &raw,
            ((f64::from(w) * scale).round() as u32).max(1),
            ((f64::from(h) * scale).round() as u32).max(1),
            image::imageops::FilterType::Triangle,
        )
    } else {
        raw
    };
    Ok(Shot {
        thumb: thumb(&image),
        frame: Frame {
            x: chosen.x().map_err(|e| e.to_string())?,
            y: chosen.y().map_err(|e| e.to_string())?,
            scale,
        },
        image,
        monitor: index,
    })
}

/// One line per monitor, for the screenshot text.
pub(super) fn monitors() -> String {
    let mut info = String::new();
    for (i, m) in xcap::Monitor::all().unwrap_or_default().iter().enumerate() {
        let _ = write!(
            info,
            "\n{i}: {} {}x{} at {},{}{}",
            m.name().unwrap_or_default(),
            m.width().unwrap_or_default(),
            m.height().unwrap_or_default(),
            m.x().unwrap_or_default(),
            m.y().unwrap_or_default(),
            if m.is_primary().unwrap_or(false) {
                " (primary)"
            } else {
                ""
            }
        );
    }
    info
}

pub(super) fn png(image: &RgbaImage) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    image
        .write_to(&mut std::io::Cursor::new(&mut out), image::ImageFormat::Png)
        .map_err(|e| e.to_string())?;
    Ok(out)
}

/// JPEG: a fraction of the PNG bytes, so the image reaches the model sooner.
pub(super) fn jpeg(image: &RgbaImage, quality: u8) -> Result<Vec<u8>, String> {
    let rgb = image::DynamicImage::ImageRgba8(image.clone()).into_rgb8();
    let mut out = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, quality)
        .encode_image(&rgb)
        .map_err(|e| e.to_string())?;
    Ok(out)
}

pub(super) fn thumb(image: &RgbaImage) -> GrayImage {
    let (w, h) = image.dimensions();
    let tw = THUMB_WIDTH.min(w).max(1);
    let th = ((u64::from(h) * u64::from(tw) / u64::from(w.max(1))) as u32).max(1);
    image::DynamicImage::ImageRgba8(image::imageops::thumbnail(image, tw, th)).into_luma8()
}

/// Share of thumbnail pixels that differ (1.0 when the sizes differ).
pub(super) fn changed(a: &GrayImage, b: &GrayImage) -> f32 {
    if a.dimensions() != b.dimensions() {
        return 1.0;
    }
    let total = a.as_raw().len().max(1);
    let moved = a
        .as_raw()
        .iter()
        .zip(b.as_raw())
        .filter(|(x, y)| x.abs_diff(**y) > PIXEL_DELTA)
        .count();
    moved as f32 / total as f32
}

/// Timing of [`settle`].
#[derive(Clone, Copy)]
pub(super) struct Pace {
    /// Wait before the first frame (the app gets time to react).
    pub first: Duration,
    /// Wait between frames.
    pub every: Duration,
    /// While the screen still looks like `seen`, keep waiting at least this long (slow apps react late).
    pub quiet: Duration,
    /// Give up waiting after this; the last frame is used.
    pub max: Duration,
}

impl Pace {
    pub(super) fn with_max(max: Duration) -> Self {
        Self {
            first: Duration::from_millis(60),
            every: Duration::from_millis(50),
            quiet: Duration::from_millis(350).min(max),
            max,
        }
    }
}

/// Captures until two frames in a row look the same (and the screen moved away from `seen`, or `quiet`
/// passed), or `max` runs out. Returns the last frame and the milliseconds it took.
pub(super) fn settle(
    mut grab: impl FnMut() -> Result<Shot, String>,
    seen: Option<&GrayImage>,
    pace: Pace,
) -> Result<(Shot, u64), String> {
    let start = Instant::now();
    std::thread::sleep(pace.first);
    let mut last = grab()?;
    while start.elapsed() < pace.max {
        std::thread::sleep(pace.every);
        let next = grab()?;
        let still = changed(&last.thumb, &next.thumb) < STILL;
        let reacted = seen.map_or(true, |seen| changed(seen, &next.thumb) >= STILL);
        last = next;
        if still && (reacted || start.elapsed() >= pace.quiet) {
            break;
        }
    }
    let ms = u64::try_from(start.elapsed().as_millis()).unwrap_or(u64::MAX);
    Ok((last, ms))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]
    use super::*;

    fn shot(value: u8) -> Shot {
        let image = RgbaImage::from_pixel(32, 20, image::Rgba([value, value, value, 255]));
        Shot {
            thumb: thumb(&image),
            image,
            frame: Frame {
                x: 0,
                y: 0,
                scale: 1.0,
            },
            monitor: 0,
        }
    }

    fn pace(max_ms: u64, quiet_ms: u64) -> Pace {
        Pace {
            first: Duration::ZERO,
            every: Duration::from_millis(1),
            quiet: Duration::from_millis(quiet_ms),
            max: Duration::from_millis(max_ms),
        }
    }

    #[test]
    fn change_counts_moved_pixels() {
        let (a, b) = (shot(10).thumb, shot(200).thumb);
        assert!(changed(&a, &a) < f32::EPSILON);
        assert!((changed(&a, &b) - 1.0).abs() < f32::EPSILON);
        assert!(
            (changed(&a, &shot(20).thumb)).abs() < f32::EPSILON,
            "small shifts are noise"
        );
        let other = GrayImage::new(3, 3);
        assert!((changed(&a, &other) - 1.0).abs() < f32::EPSILON);
    }

    #[test]
    fn settles_once_the_screen_reacted_and_stopped() {
        let seen = shot(0).thumb;
        let mut frames = [0u8, 100, 200, 200, 200, 50].into_iter();
        let mut taken = 0;
        let (last, _) = settle(
            || {
                taken += 1;
                Ok(shot(frames.next().unwrap()))
            },
            Some(&seen),
            pace(5_000, 5_000),
        )
        .unwrap();
        assert_eq!(taken, 4);
        assert_eq!(last.image.get_pixel(0, 0).0[0], 200);
    }

    #[test]
    fn unchanged_screen_waits_for_quiet_then_gives_up() {
        let seen = shot(0).thumb;
        let start = Instant::now();
        let (last, _) = settle(|| Ok(shot(0)), Some(&seen), pace(1_000, 40)).unwrap();
        assert!(start.elapsed() >= Duration::from_millis(40));
        assert!(start.elapsed() < Duration::from_millis(900));
        assert_eq!(last.image.get_pixel(0, 0).0[0], 0);
    }

    #[test]
    fn jpeg_decodes() {
        let bytes = jpeg(&shot(90).image, 80).unwrap();
        let back = image::load_from_memory(&bytes).unwrap();
        assert_eq!((back.width(), back.height()), (32, 20));
    }
}
