//! CPU renderer: the wallpaper and its frosted copy are scaled once to the window's pixel size, so every
//! repaint (a scroll repaints the whole chat) copies them 1:1 instead of enlarging a small picture again.
//! With a GPU renderer the GPU scales for free and nothing here runs.
//!
//! While the user scrolls, a video wallpaper holds its frame (`scrolling`), so the scroll does not have to
//! share the CPU with full-window repaints.

use std::cell::Cell;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use image::imageops::{self, FilterType};
use image::RgbaImage;
use slint::{ComponentHandle, Image, Rgba8Pixel, SharedPixelBuffer, Timer, TimerMode};

use super::STATE;
use crate::ui::{AppWindow, Look};

/// The window's size in pixels (`w << 32 | h`); 0 = not known or a GPU renderer.
static TARGET: AtomicU64 = AtomicU64::new(0);
/// Newest refit; an older worker drops its result.
static FIT: AtomicU64 = AtomicU64::new(0);
/// How long after the last wheel event a video still holds its frame.
const SCROLL_HOLD: Duration = Duration::from_millis(350);
/// Wait after the last resize before scaling again.
const RESIZE_SETTLE: Duration = Duration::from_millis(200);

thread_local! {
    static SCROLLED: Cell<Option<Instant>> = const { Cell::new(None) };
    static SETTLE: Timer = Timer::default();
}

/// Pixel size to scale to, or `None` with a GPU renderer.
pub(super) fn target() -> Option<(u32, u32)> {
    let packed = TARGET.load(Ordering::Relaxed);
    #[allow(clippy::cast_possible_truncation)]
    let (w, h) = ((packed >> 32) as u32, packed as u32);
    (w > 0 && h > 0).then_some((w, h))
}

fn set_target(window: &AppWindow) {
    let size = window.window().size();
    let packed = if crate::gpu_rendering() || size.width == 0 || size.height == 0 {
        0
    } else {
        (u64::from(size.width) << 32) | u64::from(size.height)
    };
    TARGET.store(packed, Ordering::Relaxed);
}

/// `src` cropped to the shape of `(w, h)` around its centre and scaled to it (`image-fit: cover`).
#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_precision_loss
)]
pub(super) fn cover(src: &RgbaImage, (w, h): (u32, u32)) -> SharedPixelBuffer<Rgba8Pixel> {
    let (sw, sh) = src.dimensions();
    let scale = (w as f32 / sw.max(1) as f32).max(h as f32 / sh.max(1) as f32);
    let cw = ((w as f32 / scale).round() as u32).clamp(1, sw.max(1));
    let ch = ((h as f32 / scale).round() as u32).clamp(1, sh.max(1));
    let cropped = imageops::crop_imm(src, (sw - cw) / 2, (sh - ch) / 2, cw, ch).to_image();
    let out = imageops::resize(&cropped, w, h, FilterType::Triangle);
    SharedPixelBuffer::clone_from_slice(out.as_raw(), w, h)
}

fn image_of(buffer: &SharedPixelBuffer<Rgba8Pixel>) -> Option<RgbaImage> {
    RgbaImage::from_raw(buffer.width(), buffer.height(), buffer.as_bytes().to_vec())
}

/// Scales the still wallpaper and its frosted copy to the window in the background (CPU renderer only).
pub(super) fn refit(window: &AppWindow) {
    set_target(window);
    let generation = FIT.fetch_add(1, Ordering::SeqCst) + 1;
    let Some(size) = target() else { return };
    let source = STATE.with(|cell| {
        let s = cell.borrow();
        if s.frames.len() != 1 {
            return None;
        }
        let frame = s.frames.first()?;
        Some((frame.wall.clone(), frame.frost.clone()))
    });
    let Some((wall, frost)) = source else { return };
    let weak = window.as_weak();
    std::thread::spawn(move || {
        let (Some(wall), Some(frost)) = (image_of(&wall), image_of(&frost)) else {
            return;
        };
        let (wall, frost) = (cover(&wall, size), cover(&frost, size));
        let _ = slint::invoke_from_event_loop(move || {
            if FIT.load(Ordering::SeqCst) != generation {
                return;
            }
            if let Some(window) = weak.upgrade() {
                let look = window.global::<Look>();
                if look.get_has_wallpaper() && !look.get_wallpaper_animated() {
                    look.set_wallpaper(Image::from_rgba8(wall));
                    look.set_frost(Image::from_rgba8(frost));
                }
            }
        });
    });
}

/// A new wallpaper or none: results of earlier refits are dropped.
pub(super) fn reset(window: &AppWindow) {
    FIT.fetch_add(1, Ordering::SeqCst);
    set_target(window);
}

/// The window changed size: scale again once it settles.
pub(crate) fn resized(window: &AppWindow) {
    let weak = window.as_weak();
    SETTLE.with(|timer| {
        timer.start(TimerMode::SingleShot, RESIZE_SETTLE, move || {
            if let Some(window) = weak.upgrade() {
                refit(&window);
            }
        });
    });
}

/// A wheel or touchpad scroll happened.
pub(crate) fn scrolled() {
    SCROLLED.with(|cell| cell.set(Some(Instant::now())));
}

/// The user scrolled a moment ago.
pub(super) fn scrolling() -> bool {
    SCROLLED.with(|cell| cell.get().is_some_and(|at| at.elapsed() < SCROLL_HOLD))
}

#[cfg(test)]
mod tests {
    use super::cover;
    use image::RgbaImage;

    #[test]
    fn cover_fills_the_target() {
        let wide = RgbaImage::from_pixel(640, 360, image::Rgba([10, 20, 30, 255]));
        let out = cover(&wide, (900, 900));
        assert_eq!((out.width(), out.height()), (900, 900));
        let out = cover(&wide, (1920, 1080));
        assert_eq!((out.width(), out.height()), (1920, 1080));
        assert_eq!(out.as_slice()[0].b, 30);
    }
}
