use std::fs::File;
use std::io::{BufReader, Read};
use std::path::Path;

use crate::error::{AppError, AppResult};

const TRCC_ZT_MAGIC: u8 = 0xDC;
const DEFAULT_FRAME_DELAY_MS: u32 = 42; // ~24 fps fallback
const MAX_FRAMES: usize = 9_000; // ~5 min at 30 fps

/// A single decoded JPEG frame extracted from a TRCC `Theme.zt` animation file.
#[derive(Debug, Clone)]
pub struct TrccFrame {
    pub jpeg_bytes: Vec<u8>,
    pub duration_ms: u32,
}

/// Parses a TRCC `Theme.zt` binary file into timed JPEG frames.
///
/// Format:
/// - `u8`: magic `0xDC`
/// - `i32 LE`: frame count `n`
/// - `i32 LE * n`: cumulative timestamps in milliseconds
/// - `n` records of (`i32 LE` length + raw JPEG bytes)
pub fn load_theme_zt(path: &Path) -> AppResult<Vec<TrccFrame>> {
    let file = File::open(path)?;
    let mut reader = BufReader::new(file);
    parse_theme_zt(&mut reader)
}

pub fn parse_theme_zt<R: Read>(reader: &mut R) -> AppResult<Vec<TrccFrame>> {
    let mut magic = [0u8; 1];
    reader
        .read_exact(&mut magic)
        .map_err(|e| AppError::Media(format!("failed to read Theme.zt magic: {e}")))?;

    if magic[0] != TRCC_ZT_MAGIC {
        return Err(AppError::Media(format!(
            "invalid Theme.zt magic: 0x{:02X} (expected 0xDC)",
            magic[0]
        )));
    }

    let count_raw = read_i32_le(reader, "frame count")?;
    if count_raw <= 0 || (count_raw as usize) > MAX_FRAMES {
        return Err(AppError::Media(format!(
            "invalid Theme.zt frame count: {count_raw}"
        )));
    }
    let count = count_raw as usize;

    let mut timestamps = Vec::with_capacity(count);
    for idx in 0..count {
        let ts = read_i32_le(reader, &format!("timestamp[{idx}]"))?;
        timestamps.push(ts.max(0) as u32);
    }

    let mut frames = Vec::with_capacity(count);
    for idx in 0..count {
        let len_raw = read_i32_le(reader, &format!("frame[{idx}] length"))?;
        if len_raw <= 0 || len_raw > 16 * 1024 * 1024 {
            return Err(AppError::Media(format!(
                "invalid Theme.zt frame[{idx}] length: {len_raw}"
            )));
        }
        let mut jpeg_bytes = vec![0u8; len_raw as usize];
        reader
            .read_exact(&mut jpeg_bytes)
            .map_err(|e| AppError::Media(format!("truncated Theme.zt frame[{idx}]: {e}")))?;

        let duration_ms = if idx == 0 {
            timestamps
                .get(1)
                .and_then(|&next| next.checked_sub(timestamps[0]))
                .filter(|&d| d > 0)
                .unwrap_or(DEFAULT_FRAME_DELAY_MS)
        } else {
            timestamps[idx]
                .checked_sub(timestamps[idx - 1])
                .filter(|&d| d > 0)
                .unwrap_or(DEFAULT_FRAME_DELAY_MS)
        };

        frames.push(TrccFrame {
            jpeg_bytes,
            duration_ms,
        });
    }

    Ok(frames)
}

fn read_i32_le<R: Read>(reader: &mut R, label: &str) -> AppResult<i32> {
    let mut buf = [0u8; 4];
    reader
        .read_exact(&mut buf)
        .map_err(|e| AppError::Media(format!("failed to read Theme.zt {label}: {e}")))?;
    Ok(i32::from_le_bytes(buf))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    #[test]
    fn parses_valid_theme_zt_stream() {
        let mut data = Vec::new();
        data.push(0xDC);
        data.extend_from_slice(&2i32.to_le_bytes()); // 2 frames
        data.extend_from_slice(&0i32.to_le_bytes()); // t0 = 0ms
        data.extend_from_slice(&40i32.to_le_bytes()); // t1 = 40ms
        data.extend_from_slice(&3i32.to_le_bytes());
        data.extend_from_slice(&[0xFF, 0xD8, 0xFF]);
        data.extend_from_slice(&4i32.to_le_bytes());
        data.extend_from_slice(&[0xFF, 0xD8, 0xFF, 0xD9]);

        let frames = parse_theme_zt(&mut Cursor::new(data)).expect("valid zt");
        assert_eq!(frames.len(), 2);
        assert_eq!(frames[0].duration_ms, 40);
        assert_eq!(frames[1].duration_ms, 40);
        assert_eq!(frames[0].jpeg_bytes, vec![0xFF, 0xD8, 0xFF]);
        assert_eq!(frames[1].jpeg_bytes, vec![0xFF, 0xD8, 0xFF, 0xD9]);
    }

    #[test]
    fn rejects_wrong_magic() {
        let data = vec![0x00, 0x01, 0x00, 0x00, 0x00];
        assert!(parse_theme_zt(&mut Cursor::new(data)).is_err());
    }
}
