//! Video wallpaper pack: the frames of a video wallpaper, already scaled, slowed and blurred, stored as small
//! JPEGs in one file under `<HARNESS_HOME>/cache/wallpaper/`. ffmpeg writes it once; playback decodes one
//! JPEG per tick in Harness, so no decoder process runs while the wallpaper plays.
//!
//! Layout: `HWP1`, width, height, frame interval in ms (u32 LE each), then per frame its byte length (u32 LE)
//! and the JPEG bytes.

use std::fs::File;
use std::io::{BufReader, BufWriter, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

use image::codecs::jpeg::JpegEncoder;
use image::{ExtendedColorType, ImageFormat, RgbaImage};

const MAGIC: &[u8; 4] = b"HWP1";
/// JPEG quality: high enough that an unblurred wallpaper shows no artefacts.
const QUALITY: u8 = 90;

/// A pack being written; nothing appears at the target until `finish`.
pub(super) struct Writer {
    out: BufWriter<File>,
    tmp: PathBuf,
    width: u32,
    height: u32,
    count: usize,
}

impl Writer {
    pub(super) fn create(
        target: &Path,
        width: u32,
        height: u32,
        interval_ms: u32,
    ) -> Result<Self, String> {
        let dir = target.parent().ok_or("bad cache path")?;
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.subsec_nanos());
        let tmp = target.with_extension(format!("{}-{nanos}.part", std::process::id()));
        let mut out = BufWriter::new(File::create(&tmp).map_err(|e| e.to_string())?);
        let header = [width, height, interval_ms];
        let written = out.write_all(MAGIC).and_then(|()| {
            header
                .iter()
                .try_for_each(|v| out.write_all(&v.to_le_bytes()))
        });
        if let Err(error) = written {
            let _ = std::fs::remove_file(&tmp);
            return Err(error.to_string());
        }
        Ok(Self {
            out,
            tmp,
            width,
            height,
            count: 0,
        })
    }

    /// Adds one RGB frame (`width * height * 3` bytes).
    pub(super) fn push(&mut self, rgb: &[u8]) -> Result<(), String> {
        let mut jpeg = Vec::new();
        JpegEncoder::new_with_quality(&mut jpeg, QUALITY)
            .encode(rgb, self.width, self.height, ExtendedColorType::Rgb8)
            .map_err(|e| e.to_string())?;
        let len = u32::try_from(jpeg.len()).map_err(|e| e.to_string())?;
        self.out
            .write_all(&len.to_le_bytes())
            .and_then(|()| self.out.write_all(&jpeg))
            .map_err(|e| e.to_string())?;
        self.count += 1;
        Ok(())
    }

    /// Moves the finished pack to `target`; a pack without frames is dropped.
    pub(super) fn finish(mut self, target: &Path) -> Result<(), String> {
        let flushed = self.out.flush();
        drop(self.out);
        let result = if self.count == 0 {
            Err("the video has no frames".to_owned())
        } else {
            flushed
                .and_then(|()| std::fs::rename(&self.tmp, target))
                .map_err(|e| e.to_string())
        };
        if result.is_err() {
            let _ = std::fs::remove_file(&self.tmp);
        }
        result
    }

    pub(super) fn abort(self) {
        drop(self.out);
        let _ = std::fs::remove_file(&self.tmp);
    }
}

/// An open pack: the file and where each frame starts.
pub(super) struct Pack {
    file: BufReader<File>,
    pub width: u32,
    pub interval_ms: u32,
    index: Vec<(u64, u32)>,
}

fn read_u32(input: &mut impl Read) -> std::io::Result<u32> {
    let mut bytes = [0u8; 4];
    input.read_exact(&mut bytes)?;
    Ok(u32::from_le_bytes(bytes))
}

impl Pack {
    pub(super) fn open(path: &Path) -> Result<Self, String> {
        let mut file = BufReader::new(File::open(path).map_err(|e| e.to_string())?);
        let mut magic = [0u8; 4];
        file.read_exact(&mut magic).map_err(|e| e.to_string())?;
        if &magic != MAGIC {
            return Err("not a wallpaper pack".to_owned());
        }
        let width = read_u32(&mut file).map_err(|e| e.to_string())?;
        let height = read_u32(&mut file).map_err(|e| e.to_string())?;
        let interval_ms = read_u32(&mut file).map_err(|e| e.to_string())?;
        let end = file.get_ref().metadata().map_err(|e| e.to_string())?.len();
        let mut index = Vec::new();
        let mut at = 16u64;
        while at + 4 <= end {
            let len = read_u32(&mut file).map_err(|e| e.to_string())?;
            let start = at + 4;
            if start + u64::from(len) > end {
                break;
            }
            index.push((start, len));
            at = start + u64::from(len);
            file.seek(SeekFrom::Start(at)).map_err(|e| e.to_string())?;
        }
        if index.is_empty() || width == 0 || height == 0 {
            return Err("empty wallpaper pack".to_owned());
        }
        Ok(Self {
            file,
            width,
            interval_ms: interval_ms.max(15),
            index,
        })
    }

    pub(super) fn len(&self) -> usize {
        self.index.len()
    }

    /// Frame `n` decoded; `None` when it cannot be read.
    pub(super) fn frame(&mut self, n: usize) -> Option<RgbaImage> {
        let (start, len) = *self.index.get(n)?;
        self.file.seek(SeekFrom::Start(start)).ok()?;
        let mut jpeg = vec![0u8; usize::try_from(len).ok()?];
        self.file.read_exact(&mut jpeg).ok()?;
        Some(
            image::load_from_memory_with_format(&jpeg, ImageFormat::Jpeg)
                .ok()?
                .to_rgba8(),
        )
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::{Pack, Writer};

    #[test]
    fn frames_round_trip() {
        let dir = std::env::temp_dir().join(format!("hwp-test-{}", std::process::id()));
        let target = dir.join("a.hwp");
        let mut writer = Writer::create(&target, 8, 6, 66).unwrap();
        for shade in [0u8, 128, 255] {
            writer.push(&[shade; 8 * 6 * 3]).unwrap();
        }
        writer.finish(&target).unwrap();
        let mut pack = Pack::open(&target).unwrap();
        assert_eq!((pack.width, pack.interval_ms), (8, 66));
        assert_eq!(pack.len(), 3);
        let frame = pack.frame(2).unwrap();
        assert_eq!(frame.dimensions(), (8, 6));
        assert!(frame.get_pixel(3, 3)[0] > 200);
        assert!(pack.frame(3).is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
