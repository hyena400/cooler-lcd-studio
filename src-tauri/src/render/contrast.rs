use image::RgbaImage;
use serde::{Deserialize, Serialize};

/// WCAG 2.2 AA minimum contrast ratio for normal text.
pub const WCAG_AA_THRESHOLD: f32 = 4.5;

/// Contrast diagnostic for a single text/sensor layer.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ContrastReport {
    pub layer_id: String,
    pub ratio: f32,
    pub passes_aa: bool,
}

/// Parses `#RRGGBB` or `#RRGGBBAA` into `[r, g, b, a]`.
pub fn parse_hex_color(hex: &str) -> [u8; 4] {
    let trimmed = hex.trim().trim_start_matches('#');
    if !trimmed.bytes().all(|b| b.is_ascii_hexdigit()) {
        return [244, 239, 230, 255];
    }
    let parse_pair = |i: usize| u8::from_str_radix(&trimmed[i..i + 2], 16).unwrap_or(255);
    match trimmed.len() {
        6 => [parse_pair(0), parse_pair(2), parse_pair(4), 255],
        8 => [parse_pair(0), parse_pair(2), parse_pair(4), parse_pair(6)],
        _ => [244, 239, 230, 255], // fallback warm off-white
    }
}

/// Computes WCAG 2.2 relative luminance for an sRGB color.
pub fn relative_luminance(rgb: [u8; 3]) -> f32 {
    let channel = |v: u8| {
        let s = (v as f32) / 255.0;
        if s <= 0.04045 {
            s / 12.92
        } else {
            ((s + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * channel(rgb[0]) + 0.7152 * channel(rgb[1]) + 0.0722 * channel(rgb[2])
}

/// Computes the WCAG contrast ratio (1.0 .. 21.0) between two sRGB colors.
pub fn contrast_ratio(fg: [u8; 3], bg: [u8; 3]) -> f32 {
    let l1 = relative_luminance(fg);
    let l2 = relative_luminance(bg);
    let (lighter, darker) = if l1 >= l2 { (l1, l2) } else { (l2, l1) };
    (lighter + 0.05) / (darker + 0.05)
}

/// Evaluates worst-case contrast of `fg_hex` against a rectangular region across background frames.
pub fn evaluate_region_contrast(
    layer_id: &str,
    fg_hex: &str,
    frames: &[RgbaImage],
    cx: f32,
    cy: f32,
    radius: u32,
) -> ContrastReport {
    let fg_rgba = parse_hex_color(fg_hex);
    let fg = [fg_rgba[0], fg_rgba[1], fg_rgba[2]];

    let mut worst_ratio = 21.0f32;
    for frame in frames {
        let w = frame.width();
        let h = frame.height();
        if w == 0 || h == 0 {
            continue;
        }
        let x0 = (cx as i32 - radius as i32).clamp(0, w as i32 - 1) as u32;
        let x1 = (cx as i32 + radius as i32).clamp(0, w as i32 - 1) as u32;
        let y0 = (cy as i32 - radius as i32).clamp(0, h as i32 - 1) as u32;
        let y1 = (cy as i32 + radius as i32).clamp(0, h as i32 - 1) as u32;

        let mut r_sum = 0u64;
        let mut g_sum = 0u64;
        let mut b_sum = 0u64;
        let mut count = 0u64;

        for y in (y0..=y1).step_by(4) {
            for x in (x0..=x1).step_by(4) {
                let p = frame.get_pixel(x, y);
                r_sum += p[0] as u64;
                g_sum += p[1] as u64;
                b_sum += p[2] as u64;
                count += 1;
            }
        }

        if let Some(count) = std::num::NonZeroU64::new(count) {
            let avg_bg = [
                (r_sum / count) as u8,
                (g_sum / count) as u8,
                (b_sum / count) as u8,
            ];
            let ratio = contrast_ratio(fg, avg_bg);
            worst_ratio = worst_ratio.min(ratio);
        }
    }

    ContrastReport {
        layer_id: layer_id.to_string(),
        ratio: (worst_ratio * 10.0).round() / 10.0,
        passes_aa: worst_ratio >= WCAG_AA_THRESHOLD,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn black_on_white_has_21_to_1_contrast() {
        let ratio = contrast_ratio([0, 0, 0], [255, 255, 255]);
        assert!((ratio - 21.0).abs() < 0.01);
    }

    #[test]
    fn identical_colors_have_1_to_1_contrast() {
        let ratio = contrast_ratio([120, 120, 120], [120, 120, 120]);
        assert!((ratio - 1.0).abs() < 0.01);
    }

    #[test]
    fn detects_low_contrast_on_bright_background() {
        let white_frame = RgbaImage::from_pixel(100, 100, image::Rgba([245, 245, 245, 255]));
        let report = evaluate_region_contrast("cpu", "#F4EFE6", &[white_frame], 50.0, 50.0, 20);
        assert!(!report.passes_aa);
        assert!(report.ratio < 1.5);
    }
}

#[test]
fn invalid_color_cannot_split_a_utf8_character() {
    assert_eq!(parse_hex_color("#1€23"), [244, 239, 230, 255]);
}
