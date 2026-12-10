//! Video wallpaper (MP4, `WebM`, MOV, MKV, AVI, M4V). The first time a video is chosen, the user's ffmpeg
//! turns it into a pack (`pack.rs`): frames of at most Full HD, already slowed to the wallpaper frame rate, stored as
//! JPEGs. The blur is not baked in: the worker applies it per frame (`soften`), so moving the blur slider
//! never runs ffmpeg again. One pack serves both renderers. A worker thread reads and decodes the frames (and, with
//! the CPU renderer, scales them to the window, see `fit.rs`) into a one-slot channel; the UI timer takes one
//! per tick. No ffmpeg runs while the wallpaper plays. While the window is hidden or unfocused, or the user is
//! scrolling, the timer takes nothing: the worker then waits on the full channel.

use std::hash::{Hash, Hasher};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicU16, Ordering};
use std::sync::mpsc::{sync_channel, Receiver};
use std::time::Duration;

use slint::{ComponentHandle, Image, Rgba8Pixel, SharedPixelBuffer, TimerMode};

use super::decode::compose;
use super::pack::{Pack, Writer};
use super::{Frame, BLUR_BASE, GENERATION, STATE};
use crate::media::probe;
use crate::ui::{AppWindow, ArtClock, Look, Theme};

/// Widest frame and frames a second of a pack. Full HD, so a sharp (unblurred) wallpaper still looks sharp;
/// the frames stay on disk and only one is decoded at a time.
// 修复：原来帧包只有 640 宽（假设总会模糊），模糊设为 0 时 4K 视频看起来像 480p。
const PACK_WIDTH: u32 = 1920;
const PACK_FPS: u32 = 15;
/// Shortest time between two frames on screen with the CPU renderer (it repaints the whole window per frame).
const CPU_FRAME_MS: u32 = 100;
/// Longest part of a video kept in the loop, in seconds.
const MAX_SECS: u32 = 60;
/// Changes when the pack layout or its encoding does, so old packs are rebuilt.
const PACK_VERSION: u32 = 2;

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
    frames: Receiver<SharedPixelBuffer<Rgba8Pixel>>,
    len: usize,
    interval_ms: u32,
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

/// Where the pack of `path` at this size and rate lives; changes when the file does.
fn pack_path(path: &Path, size: (u32, u32), fps: u32) -> Result<PathBuf, String> {
    let meta = std::fs::metadata(path).map_err(|e| e.to_string())?;
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    (PACK_VERSION, path, meta.len(), meta.modified().ok()).hash(&mut hasher);
    (size, fps).hash(&mut hasher);
    Ok(cache_dir().join(format!("{:016x}.hwp", hasher.finish())))
}

fn cache_dir() -> PathBuf {
    crate::startup::harness_home()
        .join("cache")
        .join("wallpaper")
}

/// Keeps only `keep` in the cache (older packs and the copies of earlier builds go).
fn prune(keep: &Path) {
    let Ok(entries) = std::fs::read_dir(cache_dir()) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let old = path.extension().is_some_and(|e| e == "hwp" || e == "mp4");
        if path != keep && old && path.is_file() {
            let _ = std::fs::remove_file(path);
        }
    }
}

/// Runs ffmpeg once over the first `MAX_SECS` of `source` and writes the pack to `target`.
fn build(
    source: &Path,
    target: &Path,
    (w, h): (u32, u32),
    fps: u32,
    generation: u64,
) -> Result<(), String> {
    let ffmpeg = probe::tool("ffmpeg")
        .ok_or_else(|| "video wallpapers need ffmpeg installed (on PATH)".to_owned())?;
    let secs = MAX_SECS.to_string();
    let mut child = probe::command(ffmpeg)
        .args(["-v", "error", "-threads", "2", "-t", &secs, "-i"])
        .arg(source)
        .args(["-an", "-sn", "-vf", &filter(fps, (w, h))])
        .args(["-f", "rawvideo", "-pix_fmt", "rgb24", "pipe:1"])
        .stdout(Stdio::piped())
        .spawn()
        .map_err(|e| format!("ffmpeg could not start: {e}"))?;
    let Some(mut stdout) = child.stdout.take() else {
        let _ = child.kill();
        let _ = child.wait();
        return Err("ffmpeg has no output".to_owned());
    };
    let mut writer = match Writer::create(target, w, h, 1000 / fps) {
        Ok(writer) => writer,
        Err(error) => {
            let _ = child.kill();
            let _ = child.wait();
            return Err(error);
        }
    };
    let mut buf = vec![0u8; (w as usize) * (h as usize) * 3];
    let mut failed = None;
    while stdout.read_exact(&mut buf).is_ok() {
        // 修复：换了壁纸后旧的 ffmpeg 仍在跑，多个同时运行导致 CPU 100% 甚至崩溃；过时的构建立即停止。
        if GENERATION.load(Ordering::SeqCst) != generation {
            failed = Some("cancelled".to_owned());
            break;
        }
        if let Err(error) = writer.push(&buf) {
            failed = Some(error);
            break;
        }
    }
    drop(stdout);
    let _ = child.kill();
    let _ = child.wait();
    if let Some(error) = failed {
        writer.abort();
        return Err(error);
    }
    writer
        .finish(target)
        .map_err(|e| format!("ffmpeg could not decode the video ({e})"))
}

/// Opens the video's pack (made first if missing); returns its first frame (with the frosted copy) and the
/// stream of the next ones.
pub(super) fn open(path: &Path, blur: u16, generation: u64) -> Result<(Frame, Stream), String> {
    let info = probe::info(path).ok_or_else(|| "not a video ffmpeg can read".to_owned())?;
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let fps = (info.fps.round() as u32).clamp(1, PACK_FPS);
    // 修复：原来包的尺寸/帧率随 GPU/CPU 渲染器不同，切换 GPU 渲染后会重新跑 ffmpeg 生成新包；现在两者共用一个包。
    let size = out_size(info.width, info.height, PACK_WIDTH);
    // 修复：模糊不再烘进帧包；拖动模糊滑块不会每次都重新运行 ffmpeg（原来会同时跑很多个，CPU 100%）。
    let target = pack_path(path, size, fps)?;
    // 修复：原来 ffmpeg 一直循环解码视频（4K 原片约 1 GB，小副本也要约 70 MB）。现在只在第一次用 ffmpeg
    // 生成帧包，播放时由 Harness 自己解码小 JPEG，不再常驻 ffmpeg 进程。
    if !target.is_file() {
        build(path, &target, size, fps, generation)?;
        prune(&target);
    }
    let mut pack = Pack::open(&target)?;
    let first = pack
        .frame(0)
        .ok_or_else(|| "the wallpaper pack is damaged".to_owned())?;
    set_blur(blur);
    let first = compose(&first, pack.width, blur, pack.interval_ms);
    let interval_ms = if crate::gpu_rendering() {
        pack.interval_ms
    } else {
        pack.interval_ms.max(CPU_FRAME_MS)
    };
    let step = usize::try_from(interval_ms.div_ceil(pack.interval_ms.max(1))).unwrap_or(1);
    let len = pack.len();
    let (tx, rx) = sync_channel(1);
    std::thread::spawn(move || {
        let mut n = 0;
        loop {
            n = (n + step) % len;
            let Some(image) = pack.frame(n) else { break };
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
            frames: rx,
            len,
            interval_ms,
        },
    ))
}

/// Shows the first frame and plays the stream (UI thread).
pub(super) fn show(window: &AppWindow, first: &Frame, stream: Stream) {
    super::fit::reset(window);
    let look = window.global::<Look>();
    let animated = stream.len > 1;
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
        s.video.as_ref()?.frames.try_recv().ok()
    });
    if let Some(frame) = frame {
        window
            .global::<Look>()
            .set_wallpaper(Image::from_rgba8(frame));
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
