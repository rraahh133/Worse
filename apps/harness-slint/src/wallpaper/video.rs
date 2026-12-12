//! Video wallpaper (MP4, `WebM`, MOV, MKV, AVI, M4V), played the way desktop wallpaper engines do: one ffmpeg
//! decodes the whole file in an endless loop on the GPU's video decoder (`-hwaccel auto`, software when there is
//! none) at the video's own frame rate (capped), already scaled, into a pipe. A worker thread applies the blur
//! (`soften`, so the slider never restarts ffmpeg) and, with the CPU renderer, scales to the window (`fit.rs`),
//! then hands frames over a one-slot channel; the UI timer takes one per tick. While the window is hidden or
//! unfocused, or the user is scrolling with the CPU renderer, the timer takes nothing: the channel fills, the
//! worker blocks and ffmpeg blocks on its pipe, so a paused video costs nothing.

use std::io::Read;
use std::path::Path;
use std::process::{Child, Stdio};
use std::sync::atomic::{AtomicU16, Ordering};
use std::sync::mpsc::{sync_channel, Receiver, TryRecvError};
use std::time::Duration;

use image::RgbaImage;
use slint::{ComponentHandle, Image, Rgba8Pixel, SharedPixelBuffer, TimerMode};

use super::decode::compose;
use super::{Frame, BLUR_BASE, STATE};
use crate::media::probe;
use crate::ui::{AppWindow, ArtClock, Look, Theme};

// 修复：帧包方案（预先存 JPEG、每帧在 CPU 上解码、最多 15 fps、只循环前 60 秒）帧率很低还有各种问题。
// 改回像 Wallpaper Engine 那样直接播放：ffmpeg 用显卡硬解整段视频，按原帧率（有上限）送帧。
/// Widest frame and highest frame rate, with the GPU renderer and with the CPU one.
const GPU_WIDTH: u32 = 1920;
const GPU_FPS: u32 = 30;
const CPU_WIDTH: u32 = 960;
const CPU_FPS: u32 = 10;

/// Blur of the playing video (the setting); read by the frame worker for every frame.
static BLUR: AtomicU16 = AtomicU16::new(0);

/// Changes the blur of the playing video without reopening it.
pub(super) fn set_blur(blur: u16) {
    BLUR.store(blur, Ordering::Relaxed);
}

/// `image` blurred by the setting `blur` (pixels of a `BLUR_BASE` wide window). The blur runs on a copy
/// scaled down until its sigma is about 2 px, which costs a few ms; the renderer stretches it back smoothly.
#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_precision_loss
)]
fn soften(image: image::RgbaImage, blur: u16) -> image::RgbaImage {
    let (w, h) = image.dimensions();
    let sigma = f32::from(blur) * w as f32 / BLUR_BASE;
    if sigma < 0.3 || w == 0 || h == 0 {
        return image;
    }
    let factor = (sigma / 2.0).max(1.0);
    let small_w = ((w as f32 / factor) as u32).clamp(16, w);
    let small_h = ((h as f32 / factor) as u32).clamp(9, h);
    let small = if small_w < w {
        image::imageops::thumbnail(&image, small_w, small_h)
    } else {
        image
    };
    let sigma = sigma * small_w as f32 / w as f32;
    image::imageops::fast_blur(&small, sigma.max(0.3))
}

/// Whether `path` is a video by its extension.
pub(super) fn is_video(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| crate::media::VIDEO_EXT.contains(&e.to_ascii_lowercase().as_str()))
}

/// A playing video wallpaper: the frames its worker prepares (dropping it ends the worker).
pub(super) struct Stream {
    child: Child,
    frames: Receiver<SharedPixelBuffer<Rgba8Pixel>>,
    interval_ms: u32,
}

impl Drop for Stream {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// `width` x `height` fitted into a `max` x `max` box (never enlarged), both even.
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn out_size(width: u32, height: u32, max: u32) -> (u32, u32) {
    let (fw, fh) = (f64::from(width.max(1)), f64::from(height.max(1)));
    let scale = (f64::from(max) / fw).min(f64::from(max) / fh).min(1.0);
    let even = |v: f64| ((v.round() as u32) / 2 * 2).max(2);
    (even(fw * scale), even(fh * scale))
}

/// The ffmpeg filter chain: frame rate and size (the blur is applied while playing).
fn filter(fps: u32, (w, h): (u32, u32)) -> String {
    format!("fps={fps},scale={w}:{h}")
}

/// Removes the frame packs and copies earlier builds cached (they are no longer used).
fn prune_cache() {
    let dir = crate::startup::harness_home()
        .join("cache")
        .join("wallpaper");
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().is_some_and(|e| e == "hwp" || e == "mp4") && path.is_file() {
            let _ = std::fs::remove_file(path);
        }
    }
}

/// Starts the video; returns its first frame (with the frosted copy) and the stream of the next ones.
pub(super) fn open(path: &Path, blur: u16) -> Result<(Frame, Stream), String> {
    let ffmpeg = probe::tool("ffmpeg")
        .ok_or_else(|| "video wallpapers need ffmpeg installed (on PATH)".to_owned())?;
    let info = probe::info(path).ok_or_else(|| "not a video ffmpeg can read".to_owned())?;
    let gpu = crate::gpu_rendering();
    let (max_w, max_fps) = if gpu {
        (GPU_WIDTH, GPU_FPS)
    } else {
        (CPU_WIDTH, CPU_FPS)
    };
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let fps = (info.fps.round() as u32).clamp(1, max_fps);
    let (w, h) = out_size(info.width, info.height, max_w);
    std::thread::spawn(prune_cache);
    let mut child = probe::command(ffmpeg)
        .args([
            "-v",
            "error",
            "-hwaccel",
            "auto",
            "-threads",
            "2",
            "-stream_loop",
            "-1",
            "-i",
        ])
        .arg(path)
        .args(["-an", "-sn", "-vf", &filter(fps, (w, h))])
        .args(["-f", "rawvideo", "-pix_fmt", "rgba", "pipe:1"])
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("ffmpeg could not start: {e}"))?;
    let Some(mut stdout) = child.stdout.take() else {
        let _ = child.kill();
        let _ = child.wait();
        return Err("ffmpeg has no output".to_owned());
    };
    let mut buf = vec![0u8; (w as usize) * (h as usize) * 4];
    if stdout.read_exact(&mut buf).is_err() {
        let _ = child.kill();
        let _ = child.wait();
        return Err("ffmpeg could not decode the video".to_owned());
    }
    let interval_ms = 1000 / fps;
    let first =
        RgbaImage::from_raw(w, h, buf.clone()).ok_or_else(|| "bad frame size".to_owned())?;
    set_blur(blur);
    let first = compose(&first, w, blur, interval_ms);
    let (tx, rx) = sync_channel(1);
    std::thread::spawn(move || {
        while stdout.read_exact(&mut buf).is_ok() {
            let Some(image) = RgbaImage::from_raw(w, h, buf.clone()) else {
                break;
            };
            let image = soften(image, BLUR.load(Ordering::Relaxed));
            let frame = match super::fit::target() {
                Some(size) => super::fit::cover(&image, size),
                None => SharedPixelBuffer::<Rgba8Pixel>::clone_from_slice(
                    image.as_raw(),
                    image.width(),
                    image.height(),
                ),
            };
            if tx.send(frame).is_err() {
                break;
            }
        }
    });
    Ok((
        first,
        Stream {
            child,
            frames: rx,
            interval_ms,
        },
    ))
}

/// Shows the first frame and plays the stream (UI thread).
pub(super) fn show(window: &AppWindow, first: &Frame, stream: Stream) {
    super::fit::reset(window);
    let look = window.global::<Look>();
    let animated = true;
    look.set_wallpaper_animated(animated);
    look.set_wallpaper(Image::from_rgba8(first.wall.clone()));
    look.set_frost(Image::from_rgba8(first.frost.clone()));
    look.set_has_wallpaper(true);
    look.set_wallpaper_note(slint::SharedString::new());
    let interval = Duration::from_millis(u64::from(stream.interval_ms.max(15)));
    let weak = window.as_weak();
    STATE.with(|cell| {
        let mut s = cell.borrow_mut();
        s.timer.stop();
        s.frames.clear();
        s.ends.clear();
        s.started = None;
        s.video = Some(stream);
        if animated {
            s.timer.start(TimerMode::Repeated, interval, move || {
                if let Some(window) = weak.upgrade() {
                    tick(&window);
                }
            });
        }
    });
}

/// Shows the next frame, unless the window is hidden, unfocused, motion is reduced or the user is scrolling
/// with the CPU renderer.
fn tick(window: &AppWindow) {
    let clock = window.global::<ArtClock>();
    if !clock.get_visible() || !clock.get_focused() || window.global::<Theme>().get_reduce_motion()
    {
        return;
    }
    if !crate::gpu_rendering() && super::fit::scrolling() {
        return;
    }
    let frame = STATE.with(|cell| {
        let s = cell.borrow();
        let stream = s.video.as_ref()?;
        match stream.frames.try_recv() {
            Ok(frame) => Some(Some(frame)),
            Err(TryRecvError::Empty) => Some(None),
            Err(TryRecvError::Disconnected) => None,
        }
    });
    match frame {
        Some(Some(frame)) => window
            .global::<Look>()
            .set_wallpaper(Image::from_rgba8(frame)),
        Some(None) => {}
        // ffmpeg stopped: keep the last frame on screen.
        None => STATE.with(|cell| cell.borrow().timer.stop()),
    }
}

#[cfg(test)]
mod tests {
    use super::{filter, is_video, out_size};
    use std::path::Path;

    #[test]
    fn sizes_fit_and_stay_even() {
        assert_eq!(out_size(1920, 1080, 640), (640, 360));
        assert_eq!(out_size(1080, 1920, 480), (270, 480));
        assert_eq!(out_size(321, 241, 640), (320, 240));
    }

    #[test]
    fn blur_only_when_visible() {
        assert_eq!(filter(15, (640, 360)), "fps=15,scale=640:360");
        let sharp = image::RgbaImage::new(640, 360);
        assert_eq!(super::soften(sharp.clone(), 0).dimensions(), (640, 360));
        assert!(super::soften(sharp, 30).width() < 640);
    }

    #[test]
    fn video_by_extension() {
        assert!(is_video(Path::new("C:/w/loop.MP4")));
        assert!(is_video(Path::new("a.webm")));
        assert!(!is_video(Path::new("cat.png")));
    }
}
