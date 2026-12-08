//! Video wallpaper (MP4, `WebM`, MOV, MKV, AVI, M4V). The first time a video is chosen, the user's ffmpeg
//! turns it into a pack (`pack.rs`): small frames, already slowed to the wallpaper frame rate and blurred,
//! stored as JPEGs. Playback reads one frame per tick from that file and decodes it in Harness, so no ffmpeg
//! runs while the wallpaper plays and memory stays at about one frame. While the window is hidden or unfocused
//! the timer does nothing.

use std::fmt::Write as _;
use std::hash::{Hash, Hasher};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use slint::{ComponentHandle, Image, Rgba8Pixel, SharedPixelBuffer, TimerMode};

use super::decode::compose;
use super::pack::{Pack, Writer};
use super::{Frame, BLUR_BASE, STATE};
use crate::media::probe;
use crate::ui::{AppWindow, ArtClock, Look, Theme};

/// Widest frame and frames a second, with the GPU renderer and with the CPU one. The picture is blurred and
/// stretched over the window, so a small frame is enough.
const GPU_WIDTH: u32 = 640;
const CPU_WIDTH: u32 = 480;
const GPU_FPS: u32 = 15;
const CPU_FPS: u32 = 10;
/// Longest part of a video kept in the loop, in seconds.
const MAX_SECS: u32 = 60;
/// Changes when the pack layout or its encoding does, so old packs are rebuilt.
const PACK_VERSION: u32 = 1;

/// Whether `path` is a video by its extension.
pub(super) fn is_video(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| crate::media::VIDEO_EXT.contains(&e.to_ascii_lowercase().as_str()))
}

/// A playing video wallpaper: the open pack and the next frame to show.
pub(super) struct Stream {
    pack: Pack,
    next: usize,
}

/// `width` x `height` fitted into a `max` x `max` box (never enlarged), both even.
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn out_size(width: u32, height: u32, max: u32) -> (u32, u32) {
    let (fw, fh) = (f64::from(width.max(1)), f64::from(height.max(1)));
    let scale = (f64::from(max) / fw).min(f64::from(max) / fh).min(1.0);
    let even = |v: f64| ((v.round() as u32) / 2 * 2).max(2);
    (even(fw * scale), even(fh * scale))
}

/// The ffmpeg filter chain: frame rate, size and the configured blur.
#[allow(clippy::cast_precision_loss)]
fn filter(fps: u32, (w, h): (u32, u32), blur: u16) -> String {
    let mut chain = format!("fps={fps},scale={w}:{h}");
    let sigma = f32::from(blur) * w as f32 / BLUR_BASE;
    if sigma >= 0.3 {
        let _ = write!(chain, ",gblur=sigma={sigma:.2}");
    }
    chain
}

/// Where the pack of `path` at this size, rate and blur lives; changes when the file does.
fn pack_path(path: &Path, size: (u32, u32), fps: u32, blur: u16) -> Result<PathBuf, String> {
    let meta = std::fs::metadata(path).map_err(|e| e.to_string())?;
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    (PACK_VERSION, path, meta.len(), meta.modified().ok()).hash(&mut hasher);
    (size, fps, blur).hash(&mut hasher);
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
    blur: u16,
) -> Result<(), String> {
    let ffmpeg = probe::tool("ffmpeg")
        .ok_or_else(|| "video wallpapers need ffmpeg installed (on PATH)".to_owned())?;
    let secs = MAX_SECS.to_string();
    let mut child = probe::command(ffmpeg)
        .args(["-v", "error", "-threads", "2", "-t", &secs, "-i"])
        .arg(source)
        .args(["-an", "-sn", "-vf", &filter(fps, (w, h), blur)])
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
pub(super) fn open(path: &Path, blur: u16) -> Result<(Frame, Stream), String> {
    let info = probe::info(path).ok_or_else(|| "not a video ffmpeg can read".to_owned())?;
    let (max_w, max_fps) = if crate::gpu_rendering() {
        (GPU_WIDTH, GPU_FPS)
    } else {
        (CPU_WIDTH, CPU_FPS)
    };
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let fps = (info.fps.round() as u32).clamp(1, max_fps);
    let size = out_size(info.width, info.height, max_w);
    let target = pack_path(path, size, fps, blur)?;
    // 修复：原来 ffmpeg 一直循环解码视频（4K 原片约 1 GB，小副本也要约 70 MB）。现在只在第一次用 ffmpeg
    // 生成帧包，播放时由 Harness 自己解码小 JPEG，不再常驻 ffmpeg 进程。
    if !target.is_file() {
        build(path, &target, size, fps, blur)?;
        prune(&target);
    }
    let mut pack = Pack::open(&target)?;
    let first = pack
        .frame(0)
        .ok_or_else(|| "the wallpaper pack is damaged".to_owned())?;
    let first = compose(&first, pack.width, 0, pack.interval_ms);
    Ok((first, Stream { pack, next: 1 }))
}

/// Shows the first frame and plays the stream (UI thread).
pub(super) fn show(window: &AppWindow, first: &Frame, stream: Stream) {
    let look = window.global::<Look>();
    let animated = stream.pack.len() > 1;
    look.set_wallpaper_animated(animated);
    look.set_wallpaper(Image::from_rgba8(first.wall.clone()));
    look.set_frost(Image::from_rgba8(first.frost.clone()));
    look.set_has_wallpaper(true);
    look.set_wallpaper_note(slint::SharedString::new());
    let interval = Duration::from_millis(u64::from(stream.pack.interval_ms));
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

/// Shows the next frame, unless the window is hidden, unfocused or motion is reduced.
fn tick(window: &AppWindow) {
    let clock = window.global::<ArtClock>();
    if !clock.get_visible() || !clock.get_focused() || window.global::<Theme>().get_reduce_motion()
    {
        return;
    }
    let frame = STATE.with(|cell| {
        let mut s = cell.borrow_mut();
        let stream = s.video.as_mut()?;
        let n = stream.next;
        stream.next = (n + 1) % stream.pack.len();
        let image = stream.pack.frame(n)?;
        Some(SharedPixelBuffer::<Rgba8Pixel>::clone_from_slice(
            image.as_raw(),
            image.width(),
            image.height(),
        ))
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
        assert_eq!(filter(15, (640, 360), 0), "fps=15,scale=640:360");
        assert!(filter(15, (640, 360), 12).contains("gblur=sigma="));
    }

    #[test]
    fn video_by_extension() {
        assert!(is_video(Path::new("C:/w/loop.MP4")));
        assert!(is_video(Path::new("a.webm")));
        assert!(!is_video(Path::new("cat.png")));
    }
}
