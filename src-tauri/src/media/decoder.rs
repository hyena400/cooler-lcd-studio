use std::fs::File;
use std::io::{BufReader, Cursor};
use std::path::Path;
use std::process::Command;

use image::codecs::gif::GifDecoder;
use image::codecs::jpeg::JpegEncoder;
use image::imageops::FilterType;
use image::{AnimationDecoder, DynamicImage, RgbaImage};

use crate::error::{AppError, AppResult};
use crate::media::trcc_import::load_theme_zt;

const CACHE_JPEG_QUALITY: u8 = 88;

/// A memory-efficient background frame stored as compressed JPEG (~30 KB instead of ~1.5 MB RGBA).
#[derive(Debug, Clone)]
pub struct MediaFrame {
    pub jpeg_bytes: Vec<u8>,
    pub width: u32,
    pub height: u32,
    pub duration_ms: u32,
}

impl MediaFrame {
    pub fn from_rgba(image: &RgbaImage, duration_ms: u32) -> AppResult<Self> {
        let width = image.width();
        let height = image.height();
        let rgb = DynamicImage::ImageRgba8(image.clone()).to_rgb8();
        let mut jpeg_bytes = Vec::with_capacity(32 * 1024);
        let mut enc =
            JpegEncoder::new_with_quality(Cursor::new(&mut jpeg_bytes), CACHE_JPEG_QUALITY);
        enc.encode_image(&rgb)
            .map_err(|e| AppError::Media(format!("failed encoding cached frame JPEG: {e}")))?;
        Ok(Self {
            jpeg_bytes,
            width,
            height,
            duration_ms,
        })
    }

    pub fn decode_rgba(&self) -> AppResult<RgbaImage> {
        image::load_from_memory(&self.jpeg_bytes)
            .map(|img| img.to_rgba8())
            .map_err(|e| AppError::Media(format!("failed decoding cached frame JPEG: {e}")))
    }
}

/// Decoded sequence of compressed frames (1 frame for static images, N frames for GIF/video/Theme.zt).
#[derive(Debug, Clone)]
pub struct DecodedMedia {
    pub frames: Vec<MediaFrame>,
}

impl DecodedMedia {
    pub fn solid(width: u32, height: u32, rgba: [u8; 4]) -> Self {
        let img = RgbaImage::from_pixel(width, height, image::Rgba(rgba));
        let frame = MediaFrame::from_rgba(&img, 1000).unwrap_or(MediaFrame {
            jpeg_bytes: Vec::new(),
            width,
            height,
            duration_ms: 1000,
        });
        Self {
            frames: vec![frame],
        }
    }

    pub fn is_animated(&self) -> bool {
        self.frames.len() > 1
    }
}

/// Computes proportional dimensions preserving exact aspect ratio without cropping or distortion.
fn cover_dimensions(src_w: u32, src_h: u32, target_w: u32, target_h: u32) -> (u32, u32) {
    if src_w == 0 || src_h == 0 {
        return (target_w, target_h);
    }
    let scale_x = target_w as f32 / src_w as f32;
    let scale_y = target_h as f32 / src_h as f32;
    let mut scale = scale_x.max(scale_y);

    let max_dim = (target_w.max(target_h) * 2).max(1280) as f32;
    let longest = (src_w.max(src_h) as f32) * scale;
    if longest > max_dim {
        scale *= max_dim / longest;
    }

    let mut out_w = ((src_w as f32 * scale).round() as u32).max(2);
    let mut out_h = ((src_h as f32 * scale).round() as u32).max(2);
    if !out_w.is_multiple_of(2) {
        out_w += 1;
    }
    if !out_h.is_multiple_of(2) {
        out_h += 1;
    }
    (out_w, out_h)
}

/// Loads an image, GIF, TRCC `Theme.zt`, or video (via FFmpeg) into compressed JPEG frames.
pub fn load_media(
    path: &Path,
    width: u32,
    height: u32,
    target_fps: u32,
) -> AppResult<DecodedMedia> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();

    match ext.as_str() {
        "zt" => load_trcc_zt(path),
        "gif" => load_gif(path, width, height),
        "mp4" | "webm" | "mov" | "mkv" | "avi" => {
            load_video_ffmpeg(path, width, height, target_fps)
        }
        "png" | "jpg" | "jpeg" | "webp" | "bmp" => load_static_image(path, width, height),
        other => Err(AppError::Media(format!(
            "unsupported media extension: .{other}"
        ))),
    }
}

fn fit_cover_uncropped(img: DynamicImage, target_w: u32, target_h: u32) -> RgbaImage {
    let (out_w, out_h) = cover_dimensions(img.width(), img.height(), target_w, target_h);
    img.resize_exact(out_w, out_h, FilterType::Triangle)
        .to_rgba8()
}

fn load_static_image(path: &Path, width: u32, height: u32) -> AppResult<DecodedMedia> {
    let img = image::open(path)
        .map_err(|e| AppError::Media(format!("failed to decode image {}: {e}", path.display())))?;
    let rgba = fit_cover_uncropped(img, width, height);
    Ok(DecodedMedia {
        frames: vec![MediaFrame::from_rgba(&rgba, 1000)?],
    })
}

fn load_gif(path: &Path, width: u32, height: u32) -> AppResult<DecodedMedia> {
    let file = File::open(path)?;
    let decoder = GifDecoder::new(BufReader::new(file))
        .map_err(|e| AppError::Media(format!("invalid GIF {}: {e}", path.display())))?;
    let mut frames = Vec::new();
    const MAX_GIF_FRAMES: usize = 180;
    for frame in decoder.into_frames() {
        let f = match frame {
            Ok(f) => f,
            Err(_) if !frames.is_empty() => break,
            Err(e) => return Err(AppError::Media(format!("failed decoding GIF frame: {e}"))),
        };
        let (num, den) = f.delay().numer_denom_ms();
        let delay = num.checked_div(den).unwrap_or(42).max(16);
        let rgba = fit_cover_uncropped(DynamicImage::ImageRgba8(f.into_buffer()), width, height);
        frames.push(MediaFrame::from_rgba(&rgba, delay)?);
        if frames.len() >= MAX_GIF_FRAMES {
            break;
        }
    }

    if frames.is_empty() {
        return Err(AppError::Media("GIF contains 0 frames".into()));
    }
    Ok(DecodedMedia { frames })
}

fn load_trcc_zt(path: &Path) -> AppResult<DecodedMedia> {
    let trcc_frames = load_theme_zt(path)?;
    let mut frames = Vec::with_capacity(trcc_frames.len());
    for tf in trcc_frames {
        // Keep original JPEG bytes directly (zero extra re-encoding & minimal RAM!)
        let dims = image::load_from_memory(&tf.jpeg_bytes)
            .map(|d| (d.width(), d.height()))
            .map_err(|e| AppError::Media(format!("Invalid TRCC frame: {e}")))?;
        frames.push(MediaFrame {
            jpeg_bytes: tf.jpeg_bytes,
            width: dims.0,
            height: dims.1,
            duration_ms: tf.duration_ms.max(16),
        });
    }
    Ok(DecodedMedia { frames })
}

fn probe_video_dimensions(path: &Path) -> Option<(u32, u32)> {
    let mut cmd = ffmpeg_command("ffprobe");
    cmd.args([
        "-v",
        "error",
        "-select_streams",
        "v:0",
        "-show_entries",
        "stream=width,height",
        "-of",
        "csv=s=x:p=0",
        &path.to_string_lossy(),
    ]);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    let output = cmd.output().ok()?;
    if !output.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&output.stdout);
    let mut parts = text.trim().split('x');
    let w = parts.next()?.parse::<u32>().ok()?;
    let h = parts.next()?.parse::<u32>().ok()?;
    Some((w, h))
}

/// Extracts MJPEG frames directly from FFmpeg so RAM stays ~3–5 MB even for long videos.
fn load_video_ffmpeg(
    path: &Path,
    target_w: u32,
    target_h: u32,
    target_fps: u32,
) -> AppResult<DecodedMedia> {
    let fps = target_fps.clamp(1, 30);
    let (out_w, out_h) = match probe_video_dimensions(path) {
        Some((sw, sh)) => cover_dimensions(sw, sh, target_w, target_h),
        None => (target_w, target_h),
    };

    let vf = format!("fps={fps},scale={out_w}:{out_h}");
    let mut cmd = ffmpeg_command("ffmpeg");
    cmd.args([
        "-v",
        "error",
        "-i",
        &path.to_string_lossy(),
        "-t",
        "300",
        "-vf",
        &vf,
        "-q:v",
        "4",
        "-f",
        "image2pipe",
        "-vcodec",
        "mjpeg",
        "pipe:1",
    ]);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    let output = cmd.output().map_err(|e| {
        AppError::Media(format!(
            "failed to run ffmpeg (repair the installation or put ffmpeg on PATH): {e}"
        ))
    })?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(AppError::Media(format!("ffmpeg failed: {stderr}")));
    }

    let jpegs = split_mjpeg_stream(&output.stdout);
    if jpegs.is_empty() {
        return Err(AppError::Media("ffmpeg produced 0 video frames".into()));
    }

    let duration_ms = (1000 / fps).max(16);
    let frames = jpegs
        .into_iter()
        .map(|jpeg_bytes| MediaFrame {
            jpeg_bytes,
            width: out_w,
            height: out_h,
            duration_ms,
        })
        .collect();

    Ok(DecodedMedia { frames })
}

fn ffmpeg_command(tool: &str) -> Command {
    #[cfg(windows)]
    if let Some(executable) = crate::installed_file(format!("cooler-lcd-runtime/ffmpeg/{tool}.exe"))
    {
        return Command::new(executable);
    }
    Command::new(tool)
}

/// Splits a concatenated FFmpeg MJPEG stream into individual SOI (`FF D8`)..EOI (`FF D9`) JPEGs.
fn split_mjpeg_stream(data: &[u8]) -> Vec<Vec<u8>> {
    let mut frames = Vec::new();
    let mut i = 0usize;
    while i + 1 < data.len() {
        if data[i] == 0xFF && data[i + 1] == 0xD8 {
            let start = i;
            i += 2;
            while i + 1 < data.len() {
                if data[i] == 0xFF && data[i + 1] == 0xD9 {
                    let end = i + 2;
                    frames.push(data[start..end].to_vec());
                    i = end;
                    break;
                }
                i += 1;
            }
        } else {
            i += 1;
        }
    }
    frames
}
