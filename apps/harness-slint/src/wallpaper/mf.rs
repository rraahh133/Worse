//! Windows video wallpaper decoder: Media Foundation, the way native wallpaper engines play video. The GPU's
//! video decoder (DXVA, through a Direct3D 11 device) decodes the original file, and the source reader's video
//! processor scales it to the wallpaper size and converts it to RGB32 on the GPU. Only the finished frame, at
//! wallpaper size, is copied out: no ffmpeg process, no cached copy, the original (4K too) plays directly.
//! Everything runs on the calling (worker) thread; the reader never crosses threads.
#![allow(unsafe_code)]

use std::mem::ManuallyDrop;
use std::path::Path;

use image::RgbaImage;
use windows::core::{Interface, HSTRING};
use windows::Win32::Foundation::HMODULE;
use windows::Win32::Graphics::Direct3D::{D3D_DRIVER_TYPE_HARDWARE, D3D_FEATURE_LEVEL_11_0};
use windows::Win32::Graphics::Direct3D11::{
    D3D11CreateDevice, ID3D11Device, ID3D11Multithread, D3D11_CREATE_DEVICE_BGRA_SUPPORT,
    D3D11_CREATE_DEVICE_VIDEO_SUPPORT, D3D11_SDK_VERSION,
};
use windows::Win32::Media::MediaFoundation::{
    IMF2DBuffer, IMFAttributes, IMFDXGIDeviceManager, IMFSourceReader, MFCreateAttributes,
    MFCreateDXGIDeviceManager, MFCreateMediaType, MFCreateSourceReaderFromURL, MFMediaType_Video,
    MFStartup, MFVideoFormat_RGB32, MFSTARTUP_LITE, MF_MT_FRAME_RATE, MF_MT_FRAME_SIZE,
    MF_MT_MAJOR_TYPE, MF_MT_SUBTYPE, MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS,
    MF_SOURCE_READERF_ENDOFSTREAM, MF_SOURCE_READER_ALL_STREAMS, MF_SOURCE_READER_D3D_MANAGER,
    MF_SOURCE_READER_ENABLE_ADVANCED_VIDEO_PROCESSING, MF_SOURCE_READER_FIRST_VIDEO_STREAM,
    MF_VERSION,
};
use windows::Win32::System::Com::StructuredStorage::{
    PROPVARIANT, PROPVARIANT_0, PROPVARIANT_0_0, PROPVARIANT_0_0_0,
};
use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};
use windows::Win32::System::Variant::VT_I8;

#[allow(clippy::cast_sign_loss)]
const VIDEO: u32 = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;
#[allow(clippy::cast_sign_loss)]
const ALL: u32 = MF_SOURCE_READER_ALL_STREAMS.0 as u32;
/// Media Foundation time unit (100 ns) per millisecond.
const TICKS_PER_MS: i64 = 10_000;

/// An open video: frames come out already scaled to `width` x `height`.
pub(super) struct Source {
    reader: IMFSourceReader,
    _device: ID3D11Device,
    _manager: IMFDXGIDeviceManager,
    pub width: u32,
    pub height: u32,
    /// Time between two frames handed out, in ms (the source rate, capped).
    pub interval_ms: u32,
    next_due: i64,
    wrapped: bool,
}

fn err(context: &str, e: &windows::core::Error) -> String {
    format!("{context}: {}", e.message())
}

/// A Direct3D 11 device with video support and the device manager the source reader decodes through.
fn device() -> Result<(ID3D11Device, IMFDXGIDeviceManager), String> {
    let mut device = None;
    // SAFETY: plain COM factory calls with valid out pointers; results are checked.
    unsafe {
        D3D11CreateDevice(
            None,
            D3D_DRIVER_TYPE_HARDWARE,
            HMODULE::default(),
            D3D11_CREATE_DEVICE_VIDEO_SUPPORT | D3D11_CREATE_DEVICE_BGRA_SUPPORT,
            Some(&[D3D_FEATURE_LEVEL_11_0]),
            D3D11_SDK_VERSION,
            Some(&mut device),
            None,
            None,
        )
        .map_err(|e| err("no Direct3D 11 video device", &e))?;
        let device = device.ok_or("no Direct3D 11 device")?;
        // The decoder uses the device from its own threads.
        if let Ok(mt) = device.cast::<ID3D11Multithread>() {
            let _ = mt.SetMultithreadProtected(true);
        }
        let mut token = 0u32;
        let mut manager = None;
        MFCreateDXGIDeviceManager(&mut token, &mut manager)
            .map_err(|e| err("no DXGI device manager", &e))?;
        let manager = manager.ok_or("no DXGI device manager")?;
        manager
            .ResetDevice(&device, token)
            .map_err(|e| err("device manager", &e))?;
        Ok((device, manager))
    }
}

/// `width` x `height` fitted into a `max` wide box (never enlarged), both even.
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn fit((width, height): (u32, u32), max: u32) -> (u32, u32) {
    let (fw, fh) = (f64::from(width.max(1)), f64::from(height.max(1)));
    let scale = (f64::from(max) / fw).min(f64::from(max) / fh).min(1.0);
    let even = |v: f64| ((v.round() as u32) / 2 * 2).max(2);
    (even(fw * scale), even(fh * scale))
}

impl Source {
    /// Opens `path` with hardware decoding; frames at most `max_w` wide and `max_fps` a second.
    pub(super) fn open(path: &Path, max_w: u32, max_fps: u32) -> Result<Source, String> {
        // SAFETY: COM/MF calls on this thread with valid arguments; every result is checked, and the objects
        // are owned by `Source` (released on drop by the `windows` wrappers).
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            MFStartup(MF_VERSION, MFSTARTUP_LITE).map_err(|e| err("Media Foundation", &e))?;
            let (device, manager) = device()?;
            let mut attrs: Option<IMFAttributes> = None;
            MFCreateAttributes(&mut attrs, 3).map_err(|e| err("attributes", &e))?;
            let attrs = attrs.ok_or("attributes")?;
            attrs
                .SetUINT32(&MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS, 1)
                .map_err(|e| err("attributes", &e))?;
            attrs
                .SetUINT32(&MF_SOURCE_READER_ENABLE_ADVANCED_VIDEO_PROCESSING, 1)
                .map_err(|e| err("attributes", &e))?;
            attrs
                .SetUnknown(&MF_SOURCE_READER_D3D_MANAGER, &manager)
                .map_err(|e| err("attributes", &e))?;
            let url = HSTRING::from(path.as_os_str());
            let reader = MFCreateSourceReaderFromURL(&url, &attrs)
                .map_err(|e| err("Windows cannot open this video", &e))?;
            let _ = reader.SetStreamSelection(ALL, false);
            reader
                .SetStreamSelection(VIDEO, true)
                .map_err(|e| err("no video stream", &e))?;
            let native = reader
                .GetNativeMediaType(VIDEO, 0)
                .map_err(|e| err("no video stream", &e))?;
            let size = native
                .GetUINT64(&MF_MT_FRAME_SIZE)
                .map_err(|e| err("frame size", &e))?;
            #[allow(clippy::cast_possible_truncation)]
            let native_size = ((size >> 32) as u32, size as u32);
            #[allow(clippy::cast_possible_truncation)]
            let rate = native
                .GetUINT64(&MF_MT_FRAME_RATE)
                .map_or((30, 1), |r| ((r >> 32) as u32, (r as u32).max(1)));
            let (width, height) = fit(native_size, max_w);
            let out = MFCreateMediaType().map_err(|e| err("media type", &e))?;
            out.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)
                .map_err(|e| err("media type", &e))?;
            out.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_RGB32)
                .map_err(|e| err("media type", &e))?;
            out.SetUINT64(
                &MF_MT_FRAME_SIZE,
                (u64::from(width) << 32) | u64::from(height),
            )
            .map_err(|e| err("media type", &e))?;
            reader
                .SetCurrentMediaType(VIDEO, None, &out)
                .map_err(|e| err("Windows cannot convert this video", &e))?;
            let fps = (rate.0 / rate.1).clamp(1, max_fps.max(1));
            Ok(Source {
                reader,
                _device: device,
                _manager: manager,
                width,
                height,
                interval_ms: 1000 / fps,
                next_due: 0,
                wrapped: false,
            })
        }
    }

    /// Back to the start of the file (the wallpaper loops).
    fn rewind(&mut self) -> Result<(), String> {
        let start = PROPVARIANT {
            Anonymous: PROPVARIANT_0 {
                Anonymous: ManuallyDrop::new(PROPVARIANT_0_0 {
                    vt: VT_I8,
                    wReserved1: 0,
                    wReserved2: 0,
                    wReserved3: 0,
                    Anonymous: PROPVARIANT_0_0_0 { hVal: 0 },
                }),
            },
        };
        // SAFETY: a VT_I8 position (100 ns units) with the default (null) time format, as documented.
        unsafe {
            self.reader
                .SetCurrentPosition(&windows::core::GUID::zeroed(), &start)
                .map_err(|e| err("rewind", &e))?;
        }
        self.next_due = 0;
        Ok(())
    }

    /// The next frame due (frames above the rate cap are skipped), looping at the end of the file.
    pub(super) fn next(&mut self) -> Result<RgbaImage, String> {
        let step = i64::from(self.interval_ms) * TICKS_PER_MS;
        loop {
            let mut flags = 0u32;
            let mut time = 0i64;
            let mut sample = None;
            // SAFETY: synchronous ReadSample with valid out pointers.
            unsafe {
                self.reader
                    .ReadSample(
                        VIDEO,
                        0,
                        None,
                        Some(&mut flags),
                        Some(&mut time),
                        Some(&mut sample),
                    )
                    .map_err(|e| err("decode", &e))?;
            }
            #[allow(clippy::cast_sign_loss)]
            if flags & (MF_SOURCE_READERF_ENDOFSTREAM.0 as u32) != 0 {
                // An empty file would loop forever.
                if self.wrapped {
                    return Err("the video has no frames".to_owned());
                }
                self.wrapped = true;
                self.rewind()?;
                continue;
            }
            let Some(sample) = sample else { continue };
            if time + step / 2 < self.next_due {
                continue;
            }
            self.next_due = time.max(self.next_due) + step;
            self.wrapped = false;
            return self.copy(&sample);
        }
    }

    /// The RGB32 (BGRX) sample as an RGBA image.
    fn copy(
        &self,
        sample: &windows::Win32::Media::MediaFoundation::IMFSample,
    ) -> Result<RgbaImage, String> {
        let (w, h) = (self.width as usize, self.height as usize);
        let mut out = vec![0u8; w * h * 4];
        // SAFETY: the buffer is locked while read; rows are read within `pitch` x `h` as Media Foundation
        // reports, and unlocked before returning.
        unsafe {
            let buffer = sample.GetBufferByIndex(0).map_err(|e| err("frame", &e))?;
            let buffer2d: IMF2DBuffer = buffer.cast().map_err(|e| err("frame", &e))?;
            let mut base = std::ptr::null_mut();
            let mut pitch = 0i32;
            buffer2d
                .Lock2D(&mut base, &mut pitch)
                .map_err(|e| err("frame", &e))?;
            for y in 0..h {
                let row = base.offset(isize::try_from(y).unwrap_or(0) * pitch as isize);
                let src = std::slice::from_raw_parts(row, w * 4);
                let dst = &mut out[y * w * 4..(y + 1) * w * 4];
                for (d, s) in dst.chunks_exact_mut(4).zip(src.chunks_exact(4)) {
                    d[0] = s[2];
                    d[1] = s[1];
                    d[2] = s[0];
                    d[3] = 255;
                }
            }
            let _ = buffer2d.Unlock2D();
        }
        RgbaImage::from_raw(self.width, self.height, out).ok_or_else(|| "bad frame size".to_owned())
    }
}

/// Plays `path` natively: returns the first frame (with the frosted copy) and the stream of the next ones,
/// decoded on a worker thread that owns the reader. Fails (so ffmpeg is used) when Windows cannot decode it.
pub(super) fn play(
    path: &Path,
    blur: u16,
    max_w: u32,
    max_fps: u32,
) -> Result<(super::Frame, super::video::Stream), String> {
    let (first_tx, first_rx) = std::sync::mpsc::sync_channel(1);
    let (tx, rx) = std::sync::mpsc::sync_channel(1);
    let path = path.to_path_buf();
    std::thread::spawn(move || {
        let opened = Source::open(&path, max_w, max_fps).and_then(|mut source| {
            let first = source.next()?;
            Ok((source, first))
        });
        let mut source = match opened {
            Ok((source, first)) => {
                let _ = first_tx.send(Ok((first, source.interval_ms)));
                source
            }
            Err(error) => {
                let _ = first_tx.send(Err(error));
                return;
            }
        };
        while let Ok(image) = source.next() {
            if tx.send(super::video::prepare(image)).is_err() {
                break;
            }
        }
    });
    let (first, interval_ms) = first_rx
        .recv()
        .map_err(|_| "the decoder stopped".to_owned())??;
    let first = super::decode::compose(&first, first.width(), blur, interval_ms);
    Ok((
        first,
        super::video::Stream {
            child: None,
            frames: rx,
            interval_ms,
        },
    ))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    /// Manual check: `HARNESS_MF_VIDEO=<file> cargo test -p harness-slint mf -- --ignored --nocapture`.
    #[test]
    #[ignore = "needs a video file and a GPU"]
    fn plays_a_video_natively() {
        let path = std::env::var("HARNESS_MF_VIDEO").expect("HARNESS_MF_VIDEO");
        let mut source = super::Source::open(std::path::Path::new(&path), 1920, 30).unwrap();
        let start = std::time::Instant::now();
        let mut frames = 0u32;
        while start.elapsed().as_secs() < 10 {
            let frame = source.next().unwrap();
            assert_eq!(frame.dimensions(), (source.width, source.height));
            frames += 1;
            std::thread::sleep(std::time::Duration::from_millis(u64::from(
                source.interval_ms,
            )));
        }
        println!(
            "{}x{} every {} ms: {frames} frames in 10 s",
            source.width, source.height, source.interval_ms
        );
    }
}
