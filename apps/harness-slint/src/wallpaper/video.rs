//! Video wallpaper (MP4, `WebM`, MOV, MKV, AVI, M4V). The user's ffmpeg decodes the file in an endless loop,
//! already scaled, blurred and slowed to the wallpaper frame rate, into a pipe. A reader thread hands frames
//! over a two-slot channel and the UI timer takes one per tick. While the window is hidden or unfocused the UI
//! stops taking frames: the channel fills, the reader blocks and ffmpeg blocks on its pipe, so a paused video
//! costs nothing. Memory stays at a few frames whatever the length of the video.
//!
//! Decoding a 4K source every frame costs ffmpeg hundreds of MB of decoder buffers, so the first play also
//! writes a small copy (already scaled and slowed) to `<HARNESS_HOME>/cache/wallpaper/`; later plays loop that.

use std::fmt::Write as _;
use std::hash::{Hash, Hasher};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Child, Stdio};
use std::sync::mpsc::{sync_channel, Receiver, TryRecvError};
use std::time::Duration;

use image::RgbaImage;
use slint::{ComponentHandle, Image, Rgba8Pixel, SharedPixelBuffer, TimerMode};

use super::decode::compose;
use super::{Frame, BLUR_BASE, STATE};
use crate::media::probe;
use crate::ui::{AppWindow, ArtClock, Look, Theme};

/// Widest decoded frame and frames a second, with the GPU renderer and with the CPU one.
const GPU_WIDTH: u32 = 1280;
const CPU_WIDTH: u32 = 960;
const GPU_FPS: u32 = 24;
const CPU_FPS: u32 = 10;

/// Whether `path` is a video by its extension.
pub(super) fn is_video(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| crate::media::VIDEO_EXT.contains(&e.to_ascii_lowercase().as_str()))
}

/// A running decode; dropping it ends ffmpeg (and with it the reader thread).
pub(super) struct Stream {
    child: Child,
    pub frames: Receiver<SharedPixelBuffer<Rgba8Pixel>>,
    /// Time between two frames on screen.
    pub interval_ms: u32,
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

/// The small copy of `path` at `(w, h)` and `fps`; changes when the file does.
fn cached_copy(path: &Path, (w, h): (u32, u32), fps: u32) -> Option<PathBuf> {
    let meta = std::fs::metadata(path).ok()?;
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    (path, meta.len(), meta.modified().ok(), w, h, fps).hash(&mut hasher);
    Some(
        crate::startup::harness_home()
            .join("cache")
            .join("wallpaper")
            .join(format!("{:016x}.mp4", hasher.finish())),
    )
}

/// Writes the small copy in the background (two decoder threads, low memory); a failure leaves no file.
fn make_copy(
    ffmpeg: &'static Path,
    source: PathBuf,
    target: PathBuf,
    fps: u32,
    (w, h): (u32, u32),
) {
    std::thread::spawn(move || {
        let Some(dir) = target.parent() else { return };
        if std::fs::create_dir_all(dir).is_err() {
            return;
        }
        let tmp = target.with_extension("part.mp4");
        let ok = probe::command(ffmpeg)
            .args(["-v", "error", "-y", "-threads", "2", "-i"])
            .arg(&source)
            .args(["-an", "-sn", "-vf", &format!("fps={fps},scale={w}:{h}")])
            .args([
                "-c:v", "libx264", "-preset", "veryfast", "-crf", "24", "-threads", "2",
            ])
            .args(["-pix_fmt", "yuv420p", "-movflags", "+faststart"])
            .arg(&tmp)
            .stdout(Stdio::null())
            .status()
            .is_ok_and(|s| s.success());
        if ok {
            let _ = std::fs::rename(&tmp, &target);
        } else {
            let _ = std::fs::remove_file(&tmp);
        }
    });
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
    // 修复：每帧都解码 4K 原片，ffmpeg 占用约 1 GB（解码线程各持有整帧缓冲）。现在限制为两个解码线程，
    // 并在后台生成小尺寸副本，之后循环播放副本。
    let copy = cached_copy(path, (w, h), fps);
    let source = match &copy {
        Some(copy) if copy.is_file() => copy.clone(),
        Some(copy) => {
            make_copy(ffmpeg, path.to_path_buf(), copy.clone(), fps, (w, h));
            path.to_path_buf()
        }
        None => path.to_path_buf(),
    };
    let mut child = probe::command(ffmpeg)
        .args(["-v", "error", "-threads", "2", "-stream_loop", "-1", "-i"])
        .arg(&source)
        .args(["-an", "-sn", "-vf", &filter(fps, (w, h), blur)])
        .args(["-f", "rawvideo", "-pix_fmt", "rgba", "pipe:1"])
        .stdout(Stdio::piped())
        .spawn()
        .map_err(|e| format!("ffmpeg could not start: {e}"))?;
    let mut stdout = child
        .stdout
        .take()
        .ok_or_else(|| "ffmpeg has no output".to_owned())?;
    let len = (w as usize) * (h as usize) * 4;
    let mut buf = vec![0u8; len];
    if stdout.read_exact(&mut buf).is_err() {
        let _ = child.kill();
        let _ = child.wait();
        return Err("ffmpeg could not decode the video".to_owned());
    }
    let interval_ms = 1000 / fps;
    let first =
        RgbaImage::from_raw(w, h, buf.clone()).ok_or_else(|| "bad frame size".to_owned())?;
    // Already scaled and blurred by ffmpeg: compose only adds the frosted copy.
    let first = compose(&first, w, 0, interval_ms);
    let (tx, rx) = sync_channel(2);
    std::thread::spawn(move || {
        while stdout.read_exact(&mut buf).is_ok() {
            let frame = SharedPixelBuffer::<Rgba8Pixel>::clone_from_slice(&buf, w, h);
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
    let look = window.global::<Look>();
    look.set_wallpaper_animated(true);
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
        s.timer.start(TimerMode::Repeated, interval, move || {
            if let Some(window) = weak.upgrade() {
                tick(&window);
            }
        });
    });
}

/// Takes the next frame, unless the window is hidden, unfocused or motion is reduced (then ffmpeg waits).
fn tick(window: &AppWindow) {
    let clock = window.global::<ArtClock>();
    if !clock.get_visible() || !clock.get_focused() || window.global::<Theme>().get_reduce_motion()
    {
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
        assert_eq!(out_size(1920, 1080, 1280), (1280, 720));
        assert_eq!(out_size(1080, 1920, 960), (540, 960));
        assert_eq!(out_size(321, 241, 1280), (320, 240));
    }

    #[test]
    fn blur_only_when_visible() {
        assert_eq!(filter(24, (1280, 720), 0), "fps=24,scale=1280:720");
        assert!(filter(24, (1280, 720), 12).contains("gblur=sigma="));
    }

    #[test]
    fn video_by_extension() {
        assert!(is_video(Path::new("C:/w/loop.MP4")));
        assert!(is_video(Path::new("a.webm")));
        assert!(!is_video(Path::new("cat.png")));
    }
}
