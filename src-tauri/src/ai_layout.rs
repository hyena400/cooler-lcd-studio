use std::io::Cursor;
use std::path::Path;

use base64::Engine;
use image::codecs::jpeg::JpegEncoder;
use image::{DynamicImage, RgbaImage};
use serde::{Deserialize, Serialize};

use crate::error::{AppError, AppResult};
use crate::media::decoder::load_media;
use crate::render::canvas::compose_frame;
use crate::sensors::{SensorSnapshot, CLOCK_SENSOR_ID};
use crate::theme::{BackgroundSource, Layer, QuotaShape, Theme};

const FALLBACK_MODELS: &[&str] = &[
    "nvidia/nemotron-3.5-super-vl:free",
    "nvidia/nemotron-3-nano-omni-30b-a3b-reasoning:free",
    "openrouter/free",
    "google/gemma-4-26b-a4b-it:free",
    "google/gemma-4-31b-it:free",
];

#[derive(Debug, Serialize)]
pub struct AiLayoutResult {
    pub layers: Vec<Layer>,
    pub model: String,
}

#[derive(Debug, Clone, Deserialize)]
struct VisionSceneAnalysis {
    /// Normalized [x_min, y_min, x_max, y_max] in 0.0..1.0 of main focal subject (character, face, logo).
    subject_box: [f32; 4],
    #[serde(default)]
    primary_color: Option<String>,
    #[serde(default)]
    secondary_color: Option<String>,
    #[serde(default)]
    backdrop: Option<bool>,
}

fn valid_hex(s: &str) -> Option<String> {
    let trimmed = s.trim();
    if trimmed.len() == 7
        && trimmed.starts_with('#')
        && trimmed[1..].chars().all(|c| c.is_ascii_hexdigit())
    {
        Some(trimmed.to_uppercase())
    } else {
        None
    }
}

/// Renders the exact transformed background (respecting `offset_x`, `offset_y`, `scale`, `fit`)
/// so the Vision model sees the real frame as displayed on the AIO LCD.
fn render_transformed_background(
    theme: &Theme,
    width: u32,
    height: u32,
) -> AppResult<(RgbaImage, Vec<u8>)> {
    let raw_rgba = match &theme.background {
        BackgroundSource::Solid { color } => {
            let hex = color.trim_start_matches('#');
            let r = u8::from_str_radix(hex.get(0..2).unwrap_or("12"), 16).unwrap_or(18);
            let g = u8::from_str_radix(hex.get(2..4).unwrap_or("15"), 16).unwrap_or(21);
            let b = u8::from_str_radix(hex.get(4..6).unwrap_or("1C"), 16).unwrap_or(28);
            RgbaImage::from_pixel(width, height, image::Rgba([r, g, b, 255]))
        }
        BackgroundSource::Media { path } | BackgroundSource::TrccZt { path } => {
            let media = load_media(Path::new(path), width, height, 6)?;
            media
                .frames
                .get(media.frames.len() / 2)
                .ok_or_else(|| AppError::Media("Нет кадров фона".into()))?
                .decode_rgba()?
        }
    };

    let mut bg_only = theme.clone();
    bg_only.layers.clear();
    let composed = compose_frame(
        &raw_rgba,
        width,
        height,
        &bg_only,
        &SensorSnapshot::default(),
    )?;

    let rgb = DynamicImage::ImageRgba8(composed.clone()).to_rgb8();
    let mut jpeg_bytes = Vec::with_capacity(24 * 1024);
    let mut enc = JpegEncoder::new_with_quality(Cursor::new(&mut jpeg_bytes), 84);
    enc.encode_image(&rgb)
        .map_err(|err| AppError::Render(err.to_string()))?;
    Ok((composed, jpeg_bytes))
}

fn extract_json_object(raw: &str) -> Option<VisionSceneAnalysis> {
    let start = raw.find('{')?;
    let end = raw.rfind('}')?;
    if end <= start {
        return None;
    }
    serde_json::from_str::<VisionSceneAnalysis>(&raw[start..=end]).ok()
}

fn sanitize_subject_box(raw: [f32; 4]) -> [f32; 4] {
    let mut x1 = raw[0].clamp(0.0, 1.0);
    let mut y1 = raw[1].clamp(0.0, 1.0);
    let mut x2 = raw[2].clamp(0.0, 1.0);
    let mut y2 = raw[3].clamp(0.0, 1.0);
    if x1 > x2 {
        std::mem::swap(&mut x1, &mut x2);
    }
    if y1 > y2 {
        std::mem::swap(&mut y1, &mut y2);
    }
    // If model reported the entire canvas [0..1] as subject, narrow to core center focal region
    if (x2 - x1) > 0.88 {
        x1 = 0.26;
        x2 = 0.74;
    }
    if (y2 - y1) > 0.92 {
        y1 = 0.08;
        y2 = 0.88;
    }
    if (x2 - x1) < 0.12 {
        let mid = (x1 + x2) * 0.5;
        x1 = (mid - 0.16).clamp(0.0, 1.0);
        x2 = (mid + 0.16).clamp(0.0, 1.0);
    }
    [x1, y1, x2, y2]
}

fn query_vision_scene(
    jpeg_bytes: &[u8],
    api_key: &str,
    preferred_model: &str,
) -> AppResult<(VisionSceneAnalysis, String)> {
    let key = api_key.trim();
    if key.is_empty() || !key.bytes().all(|b| b.is_ascii_graphic()) {
        return Err(AppError::Theme(
            "Укажите OpenRouter API-ключ в Настройках".into(),
        ));
    }
    let b64 = base64::engine::general_purpose::STANDARD.encode(jpeg_bytes);

    let prompt = "Analyze this PC AIO cooler LCD background image.\n\
        1) Find the bounding box of the MAIN FOCAL SUBJECT (character's face & upper body, person, mascot, or central logo) in normalized 0.0..1.0 coordinates [x_min, y_min, x_max, y_max] where (0,0) is top-left and (1,1) is bottom-right. Make the box tight around the important character/face so HUD widgets can be placed in the remaining margin space without covering the face/subject!\n\
        2) Pick 2 vibrant, high-contrast HUD accent hex colors (#RRGGBB) that harmonize with the artwork.\n\
        3) Set \"backdrop\": true if the background has bright or detailed textures.\n\
        Return ONLY raw JSON (no markdown, no explanation): {\"subject_box\":[0.35,0.06,0.86,0.92],\"primary_color\":\"#FF6B9D\",\"secondary_color\":\"#7AD3FF\",\"backdrop\":true}";

    let mut models: Vec<String> = Vec::new();
    let pref = preferred_model.trim();
    if !pref.is_empty() {
        models.push(pref.to_string());
    }
    for &m in FALLBACK_MODELS {
        if !models.iter().any(|x| x == m) {
            models.push(m.to_string());
        }
    }

    let mut last_err = String::from("Все бесплатные модели OpenRouter сейчас заняты");

    for model in &models {
        let payload = serde_json::json!({
            "model": model,
            "temperature": 0.1,
            "max_tokens": 500,
            "reasoning": { "enabled": false },
            "messages": [
                {
                    "role": "user",
                    "content": [
                        { "type": "text", "text": prompt },
                        { "type": "image_url", "image_url": { "url": format!("data:image/jpeg;base64,{b64}") } }
                    ]
                }
            ]
        });

        // curl reads the auth header from stdin, never from the process command line.
        use std::io::Write;
        use std::process::{Command, Stdio};
        let mut tmp_file = tempfile::NamedTempFile::new()?;
        tmp_file.write_all(payload.to_string().as_bytes())?;
        let mut data = std::ffi::OsString::from("@");
        data.push(tmp_file.path());
        #[cfg(windows)]
        let mut cmd = {
            use std::os::windows::process::CommandExt;
            let mut cmd = Command::new("curl.exe");
            cmd.creation_flags(0x0800_0000);
            cmd
        };
        #[cfg(not(windows))]
        let mut cmd = Command::new("curl");
        let mut child = cmd
            .args([
                "-q",
                "-sS",
                "--connect-timeout",
                "8",
                "--max-time",
                "18",
                "https://openrouter.ai/api/v1/chat/completions",
                "-H",
                "@-",
                "-H",
                "Content-Type: application/json",
                "-H",
                "HTTP-Referer: https://github.com/hyena400/cooler-lcd-studio",
                "-H",
                "X-Title: Cooler LCD Studio",
                "--data-binary",
            ])
            .arg(data)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()?;
        let sent = child
            .stdin
            .take()
            .ok_or_else(|| AppError::Theme("OpenRouter stdin".into()))
            .and_then(|mut pipe| Ok(writeln!(pipe, "Authorization: Bearer {key}")?));
        let out = child.wait_with_output()?;
        sent?;
        if !out.status.success() {
            return Err(AppError::Theme(format!(
                "OpenRouter: {}",
                String::from_utf8_lossy(&out.stderr).trim()
            )));
        }
        let body = String::from_utf8_lossy(&out.stdout);
        let Ok(json) = serde_json::from_str::<serde_json::Value>(body.trim()) else {
            continue;
        };
        if let Some(err_msg) = json
            .get("error")
            .and_then(|e| e.get("message"))
            .and_then(|m| m.as_str())
        {
            if matches!(json["error"]["code"].as_u64(), Some(401 | 402 | 403 | 429)) {
                return Err(AppError::Theme(format!("OpenRouter: {err_msg}")));
            }
            last_err = format!("{model}: {err_msg}");
            continue;
        }
        let content = json
            .get("choices")
            .and_then(|c| c.get(0))
            .and_then(|c| c.get("message"))
            .and_then(|m| m.get("content"))
            .and_then(|c| c.as_str())
            .unwrap_or("");
        if let Some(mut parsed) = extract_json_object(content) {
            parsed.subject_box = sanitize_subject_box(parsed.subject_box);
            let used = json
                .get("model")
                .and_then(|m| m.as_str())
                .unwrap_or(model)
                .to_string();
            return Ok((parsed, used));
        }
    }

    Err(AppError::Theme(format!("AI расстановка: {last_err}")))
}

fn is_dial_layer(layer: &Layer) -> bool {
    match layer {
        Layer::RingGauge { .. } | Layer::AnalogClock { .. } => true,
        Layer::SensorValue {
            sensor_id,
            quota_shape,
            ..
        } => {
            sensor_id.starts_with("ai.")
                && matches!(quota_shape, QuotaShape::Ring | QuotaShape::Horseshoe)
        }
        _ => false,
    }
}

fn is_wide_bar_layer(layer: &Layer) -> bool {
    matches!(
        layer,
        Layer::Music { .. }
            | Layer::BarGauge { .. }
            | Layer::Sparkline { .. }
            | Layer::AudioVisualizer { .. }
    )
}

fn dial_sort_priority(layer: &Layer) -> u8 {
    match layer {
        Layer::RingGauge { sensor_id, .. } => {
            if sensor_id == "cpu.temp" {
                10
            } else if sensor_id == "cpu.load" {
                11
            } else if sensor_id.starts_with("cpu.") {
                12
            } else if sensor_id == "gpu.temp" {
                20
            } else if sensor_id == "gpu.load" {
                21
            } else if sensor_id.starts_with("gpu.") {
                22
            } else if sensor_id.starts_with("ram.") {
                30
            } else if sensor_id.starts_with("battery.") {
                60
            } else {
                40
            }
        }
        Layer::SensorValue { sensor_id, .. } if sensor_id.starts_with("ai.") => 50,
        Layer::AnalogClock { .. } => 5,
        _ => 70,
    }
}

fn info_sort_priority(layer: &Layer) -> u8 {
    match layer {
        Layer::SensorValue { sensor_id, .. } if sensor_id == CLOCK_SENSOR_ID => 1,
        Layer::SensorValue { sensor_id, .. } if sensor_id.starts_with("weather.") => 2,
        Layer::Text { .. } => 3,
        _ => 10,
    }
}

#[derive(Clone, Copy)]
struct DialStyle<'a> {
    backdrop_on: bool,
    accent_a: Option<&'a str>,
    accent_b: Option<&'a str>,
}

fn apply_dial_placement(
    layer: &mut Layer,
    cx: f32,
    cy: f32,
    target_r: f32,
    style: DialStyle<'_>,
    dial_index: usize,
) {
    let DialStyle {
        backdrop_on,
        accent_a,
        accent_b,
    } = style;
    let cx = cx.round();
    let cy = cy.round();
    match layer {
        Layer::RingGauge {
            x,
            y,
            radius,
            thickness,
            font_size,
            color,
            backdrop,
            backdrop_opacity,
            sensor_id,
            thermo_color,
            ..
        } => {
            *x = cx;
            *y = cy;
            *radius = target_r.round();
            *thickness = (target_r * 0.22).clamp(4.0, 10.0).round();
            // Clear oversized explicit font_size overrides so ring_font_size auto-fits cleanly
            if let Some(fs) = font_size {
                if *fs > target_r * 0.72 {
                    *font_size = None;
                }
            }
            *backdrop = backdrop_on;
            if backdrop_opacity.is_none() {
                *backdrop_opacity = Some(62);
            }
            if !sensor_id.starts_with("battery.") && !*thermo_color {
                if sensor_id.starts_with("cpu.") {
                    if let Some(c) = accent_a {
                        *color = c.to_string();
                    }
                } else if sensor_id.starts_with("gpu.") {
                    if let Some(c) = accent_b {
                        *color = c.to_string();
                    }
                }
            }
        }
        Layer::AnalogClock {
            x,
            y,
            radius,
            backdrop,
            backdrop_opacity,
            accent_color,
            ..
        } => {
            *x = cx;
            *y = cy;
            *radius = target_r.round();
            *backdrop = backdrop_on;
            if backdrop_opacity.is_none() {
                *backdrop_opacity = Some(62);
            }
            if let Some(c) = accent_a {
                *accent_color = Some(c.to_string());
            }
        }
        Layer::SensorValue {
            x,
            y,
            font_size,
            quota_radius,
            quota_outer_stroke,
            quota_inner_stroke,
            weekly_percent_font_size,
            color,
            backdrop,
            backdrop_opacity,
            ..
        } => {
            let qr = target_r.max(18.0).round();
            *x = cx;
            *y = cy;
            *quota_radius = Some(qr);
            *font_size = (qr * 0.50).clamp(11.0, 28.0).round();
            *weekly_percent_font_size = Some((qr * 0.34).clamp(8.5, 16.0).round());
            *quota_outer_stroke = Some((qr * 0.17).clamp(3.0, 7.0).round());
            *quota_inner_stroke = Some((qr * 0.10).clamp(2.0, 4.5).round());
            *backdrop = backdrop_on;
            if backdrop_opacity.is_none() {
                *backdrop_opacity = Some(62);
            }
            let pick = if dial_index.is_multiple_of(2) {
                accent_a
            } else {
                accent_b
            };
            if let Some(c) = pick {
                *color = c.to_string();
            }
        }
        _ => {}
    }
}

fn place_dial_column(
    layers: &mut [Layer],
    indices: &[usize],
    col_x: f32,
    top_y: f32,
    bottom_y: f32,
    (max_r, min_r): (f32, f32),
    style: DialStyle<'_>,
) {
    if indices.is_empty() {
        return;
    }
    let count = indices.len();
    let lo = min_r.max(18.0);
    let hi = max_r.max(lo);
    let avail_h = (bottom_y - top_y).max(40.0);
    let slot_h = avail_h / count as f32;
    let gap = (slot_h * 0.12).clamp(4.0, 12.0);
    let r = ((slot_h - gap) * 0.46).clamp(lo, hi);

    let total_used_h = count as f32 * (r * 2.0) + (count.saturating_sub(1) as f32) * gap;
    let start_cy = top_y + ((avail_h - total_used_h).max(0.0) * 0.5) + r;

    for (k, &layer_idx) in indices.iter().enumerate() {
        let cy = start_cy + k as f32 * (r * 2.0 + gap);
        apply_dial_placement(&mut layers[layer_idx], col_x, cy, r, style, k);
    }
}

fn place_dial_row(
    layers: &mut [Layer],
    indices: &[usize],
    left_x: f32,
    right_x: f32,
    row_y: f32,
    (max_r, min_r): (f32, f32),
    style: DialStyle<'_>,
) {
    if indices.is_empty() {
        return;
    }
    let count = indices.len();
    let lo = min_r.max(18.0);
    let hi = max_r.max(lo);
    let avail_w = (right_x - left_x).max(60.0);
    let slot_w = avail_w / count as f32;
    let gap = (slot_w * 0.14).clamp(6.0, 16.0);
    let r = ((slot_w - gap) * 0.46).clamp(lo, hi);

    let total_used_w = count as f32 * (r * 2.0) + (count.saturating_sub(1) as f32) * gap;
    let start_cx = left_x + ((avail_w - total_used_w).max(0.0) * 0.5) + r;

    for (k, &layer_idx) in indices.iter().enumerate() {
        let cx = start_cx + k as f32 * (r * 2.0 + gap);
        apply_dial_placement(&mut layers[layer_idx], cx, row_y, r, style, k);
    }
}

pub fn auto_layout_with_openrouter(
    theme: &Theme,
    width: u32,
    height: u32,
    api_key: &str,
    preferred_model: &str,
) -> AppResult<AiLayoutResult> {
    if theme.layers.iter().all(Layer::locked) {
        return Ok(AiLayoutResult {
            layers: theme.layers.clone(),
            model: String::new(),
        });
    }

    let (_bg_rgba, jpeg_bytes) = render_transformed_background(theme, width, height)?;
    let (scene, used_model) = query_vision_scene(&jpeg_bytes, api_key, preferred_model)?;

    let layers = compose_designer_hud_layout(theme, width as f32, height as f32, &scene);
    Ok(AiLayoutResult {
        layers,
        model: used_model,
    })
}

fn compose_designer_hud_layout(
    theme: &Theme,
    w: f32,
    h: f32,
    scene: &VisionSceneAnalysis,
) -> Vec<Layer> {
    let mut updated = theme.layers.clone();

    let target_indices: Vec<usize> = updated
        .iter()
        .enumerate()
        .filter(|(_, l)| !l.locked())
        .map(|(i, _)| i)
        .collect();

    if target_indices.is_empty() {
        return updated;
    }

    let accent_a = scene.primary_color.as_deref().and_then(valid_hex);
    let accent_b = scene.secondary_color.as_deref().and_then(valid_hex);
    let backdrop_on = scene.backdrop.unwrap_or(true);

    let style = DialStyle {
        backdrop_on,
        accent_a: accent_a.as_deref(),
        accent_b: accent_b.as_deref(),
    };
    let mut dials: Vec<usize> = Vec::new();
    let mut infos: Vec<usize> = Vec::new();
    let mut bars: Vec<usize> = Vec::new();

    for &idx in &target_indices {
        if is_dial_layer(&updated[idx]) {
            dials.push(idx);
        } else if is_wide_bar_layer(&updated[idx]) {
            bars.push(idx);
        } else {
            infos.push(idx);
        }
    }

    dials.sort_by_key(|&idx| dial_sort_priority(&updated[idx]));
    infos.sort_by_key(|&idx| info_sort_priority(&updated[idx]));

    let [sx1, sy1, sx2, sy2] = scene.subject_box;
    let left_margin = sx1 * w;
    let right_margin = (1.0 - sx2) * w;
    let top_margin = sy1 * h;
    let bottom_margin = (1.0 - sy2) * h;

    let min_dim = w.min(h);
    let edge_pad = (min_dim * 0.018).clamp(4.0, 10.0);
    let max_ring_r = (min_dim * 0.14).clamp(23.0, 54.0);
    let min_ring_r = (min_dim * 0.075).clamp(17.0, 25.0);

    // Compute top header strip & bottom bar strip heights if needed
    let header_h = if !infos.is_empty() {
        (min_dim * 0.115).clamp(24.0, 40.0)
    } else {
        0.0
    };
    let footer_h = if !bars.is_empty() {
        (min_dim * 0.16).clamp(36.0, 60.0)
    } else {
        0.0
    };

    let mut inner_left = edge_pad;
    let mut inner_right = w - edge_pad;
    // Optional dedicated header column centers (keeps Clock & Weather off the character's face!)
    let mut header_span: Option<(f32, f32)> = None;

    if !dials.is_empty() {
        if dials.len() <= 4
            && (top_margin >= bottom_margin || bars.is_empty())
            && dials.len() + infos.len() <= 6
        {
            // Sleek horizontal row at top (or bottom if subject is high up)
            let place_top = top_margin >= bottom_margin - 15.0;
            let row_r = (min_dim * 0.12).clamp(22.0, 44.0);
            let row_y = if place_top {
                edge_pad + header_h + row_r + 2.0
            } else {
                h - edge_pad - footer_h - row_r - 2.0
            };
            place_dial_row(
                &mut updated,
                &dials,
                edge_pad + 4.0,
                w - edge_pad - 4.0,
                row_y,
                (row_r, min_ring_r),
                style,
            );
        } else if left_margin > right_margin + 34.0 && left_margin >= w * 0.34 && dials.len() <= 8 {
            // Subject is on the RIGHT -> pack a clean 2-column HUD grid on the open LEFT side!
            let col_count = if dials.len() <= 4 { 1 } else { 2 };
            let col_r = ((left_margin - edge_pad * 2.0) / (col_count as f32 * 2.15))
                .clamp(min_ring_r, max_ring_r);
            let step_x = col_r * 2.18 + 4.0;
            if col_count == 1 {
                let cx = edge_pad + col_r + 3.0;
                place_dial_column(
                    &mut updated,
                    &dials,
                    cx,
                    edge_pad + 2.0,
                    h - edge_pad - 2.0,
                    (col_r, min_ring_r),
                    style,
                );
                inner_left = cx + col_r + 8.0;
            } else {
                let col1: Vec<usize> = dials.iter().copied().step_by(2).collect();
                let col2: Vec<usize> = dials.iter().copied().skip(1).step_by(2).collect();
                let cx1 = edge_pad + col_r + 1.0;
                let cx2 = cx1 + step_x;
                let col_top = edge_pad + header_h + 2.0;
                place_dial_column(
                    &mut updated,
                    &col1,
                    cx1,
                    col_top,
                    h - edge_pad - 2.0,
                    (col_r, min_ring_r),
                    style,
                );
                place_dial_column(
                    &mut updated,
                    &col2,
                    cx2,
                    col_top,
                    h - edge_pad - 2.0,
                    (col_r, min_ring_r),
                    style,
                );
                header_span = Some((edge_pad, cx2 + col_r + 4.0));
                inner_left = cx2 + col_r + 8.0;
            }
        } else if right_margin > left_margin + 34.0 && right_margin >= w * 0.34 && dials.len() <= 8
        {
            // Subject is on the LEFT -> pack a clean 2-column HUD grid on the open RIGHT side!
            let col_count = if dials.len() <= 4 { 1 } else { 2 };
            let col_r = ((right_margin - edge_pad * 2.0) / (col_count as f32 * 2.15))
                .clamp(min_ring_r, max_ring_r);
            let step_x = col_r * 2.18 + 4.0;
            if col_count == 1 {
                let cx = w - edge_pad - col_r - 3.0;
                place_dial_column(
                    &mut updated,
                    &dials,
                    cx,
                    edge_pad + 2.0,
                    h - edge_pad - 2.0,
                    (col_r, min_ring_r),
                    style,
                );
                inner_right = cx - col_r - 8.0;
            } else {
                let col1: Vec<usize> = dials.iter().copied().step_by(2).collect();
                let col2: Vec<usize> = dials.iter().copied().skip(1).step_by(2).collect();
                let cx2 = w - edge_pad - col_r - 1.0;
                let cx1 = cx2 - step_x;
                let col_top = edge_pad + header_h + 2.0;
                place_dial_column(
                    &mut updated,
                    &col1,
                    cx1,
                    col_top,
                    h - edge_pad - 2.0,
                    (col_r, min_ring_r),
                    style,
                );
                place_dial_column(
                    &mut updated,
                    &col2,
                    cx2,
                    col_top,
                    h - edge_pad - 2.0,
                    (col_r, min_ring_r),
                    style,
                );
                header_span = Some((cx1 - col_r - 4.0, w - edge_pad));
                inner_right = cx1 - col_r - 8.0;
            }
        } else {
            // Symmetric Perimeter HUD Frame (handles up to 10-12 dials cleanly around the center art!)
            // Separate hardware/AI vs batteries nicely across left & right rails
            // Notice: if > 8 dials (e.g. 9 dials on 320x240), put max 4 on Left rail, max 4 on Right rail,
            // and any remaining 1-2 dials neatly in the bottom/top strip, OR 2 slim columns on the wider side!
            let max_per_rail = if h <= 260.0 { 4usize } else { 5usize };

            if dials.len() > max_per_rail * 2 && left_margin >= right_margin {
                // e.g. 9 dials on 320x240 with Zero Two shifted right:
                // Pair CPU/GPU/AI row-by-row across 2 neat columns on the wider LEFT side,
                // put Clock & Weather right above those 2 left columns (keeping Zero Two's head 100% clear!),
                // and 1 slim column of 3 batteries on the far RIGHT bezel!
                let right_count = dials.len().min(3);
                let left_total = dials.len() - right_count;
                let left_slice = &dials[..left_total];
                let col1: Vec<usize> = left_slice.iter().copied().step_by(2).collect();
                let col2: Vec<usize> = left_slice.iter().copied().skip(1).step_by(2).collect();
                let col_r = (min_dim * 0.088).clamp(19.0, 25.0);

                let lx1 = edge_pad + col_r + 1.0;
                let lx2 = lx1 + col_r * 2.14 + 3.0;
                let rx = w - edge_pad - col_r - 1.0;
                let left_top = edge_pad + header_h + 2.0;

                place_dial_column(
                    &mut updated,
                    &col1,
                    lx1,
                    left_top,
                    h - edge_pad - 2.0,
                    (col_r, min_ring_r),
                    style,
                );
                place_dial_column(
                    &mut updated,
                    &col2,
                    lx2,
                    left_top,
                    h - edge_pad - 2.0,
                    (col_r, min_ring_r),
                    style,
                );
                place_dial_column(
                    &mut updated,
                    &dials[left_total..],
                    rx,
                    edge_pad + 4.0,
                    h - edge_pad - 4.0,
                    (col_r, min_ring_r),
                    style,
                );
                header_span = Some((edge_pad, lx2 + col_r + 4.0));
                inner_left = lx2 + col_r + 6.0;
                inner_right = rx - col_r - 6.0;
            } else if dials.len() > max_per_rail * 2 {
                // Mirror when right side has more margin: 1 slim column on Left, 2 neat columns + header on Right
                let left_count = dials.len().min(3);
                let right_slice = &dials[left_count..];
                let col1: Vec<usize> = right_slice.iter().copied().step_by(2).collect();
                let col2: Vec<usize> = right_slice.iter().copied().skip(1).step_by(2).collect();
                let col_r = (min_dim * 0.088).clamp(19.0, 25.0);

                let lx = edge_pad + col_r + 1.0;
                let rx2 = w - edge_pad - col_r - 1.0;
                let rx1 = rx2 - col_r * 2.14 - 3.0;
                let right_top = edge_pad + header_h + 2.0;

                place_dial_column(
                    &mut updated,
                    &dials[..left_count],
                    lx,
                    edge_pad + 4.0,
                    h - edge_pad - 4.0,
                    (col_r, min_ring_r),
                    style,
                );
                place_dial_column(
                    &mut updated,
                    &col1,
                    rx1,
                    right_top,
                    h - edge_pad - 2.0,
                    (col_r, min_ring_r),
                    style,
                );
                place_dial_column(
                    &mut updated,
                    &col2,
                    rx2,
                    right_top,
                    h - edge_pad - 2.0,
                    (col_r, min_ring_r),
                    style,
                );
                header_span = Some((rx1 - col_r - 4.0, w - edge_pad));
                inner_left = lx + col_r + 6.0;
                inner_right = rx1 - col_r - 6.0;
            } else {
                let left_count = dials.len().div_ceil(2);
                let rail_r = (min_dim * 0.112).clamp(min_ring_r, max_ring_r);
                let lx = edge_pad + rail_r + 3.0;
                let rx = w - edge_pad - rail_r - 3.0;

                place_dial_column(
                    &mut updated,
                    &dials[..left_count],
                    lx,
                    edge_pad + 2.0,
                    h - edge_pad - 2.0,
                    (rail_r, min_ring_r),
                    style,
                );
                place_dial_column(
                    &mut updated,
                    &dials[left_count..],
                    rx,
                    edge_pad + 2.0,
                    h - edge_pad - 2.0,
                    (rail_r, min_ring_r),
                    style,
                );
                inner_left = lx + rail_r + 8.0;
                inner_right = rx - rail_r - 8.0;
            }
        }
    }

    // Ensure inner window has sensible width for top/bottom header & footer items
    if inner_right - inner_left < 96.0 {
        inner_left = edge_pad + 12.0;
        inner_right = w - edge_pad - 12.0;
    }

    // Place top info pills (Clock, Weather, Text) cleanly in the dedicated header zone (off the character's head!)
    if !infos.is_empty() {
        let (h_left, h_right) = header_span.unwrap_or((inner_left, inner_right));
        let span = (h_right - h_left).max(70.0);
        let count = infos.len();
        let target_fs = if count >= 2 && span < 150.0 {
            (min_dim * 0.062).clamp(13.0, 18.0)
        } else {
            (min_dim * 0.075).clamp(15.0, 24.0)
        };
        let top_cy = edge_pad + header_h * 0.45;

        for (k, &idx) in infos.iter().enumerate() {
            let cx = if count == 1 {
                (h_left + h_right) * 0.5
            } else {
                let slot = span / count as f32;
                h_left + slot * (k as f32 + 0.5)
            };
            match &mut updated[idx] {
                Layer::SensorValue {
                    x,
                    y,
                    font_size,
                    backdrop,
                    ..
                } => {
                    *x = cx.round();
                    *y = top_cy.round();
                    *font_size = target_fs.round();
                    // Keep compact header items (time / weather) without oversized card boxes
                    *backdrop = false;
                }
                Layer::Text {
                    x,
                    y,
                    font_size,
                    backdrop,
                    ..
                } => {
                    *x = cx.round();
                    *y = top_cy.round();
                    *font_size = target_fs.round();
                    *backdrop = false;
                }
                _ => {}
            }
        }
    }

    // Place bottom wide bars (Music card, BarGauge, Sparkline) cleanly along the bottom edge of the open window!
    if !bars.is_empty() {
        let avail_w = (inner_right - inner_left - 4.0).clamp(92.0, w - edge_pad * 2.0);
        let center_x = ((inner_left + inner_right) * 0.5).round();
        let mut cursor_bottom = h - edge_pad;

        for &idx in bars.iter().rev() {
            match &mut updated[idx] {
                Layer::Music {
                    x,
                    y,
                    width: mw,
                    font_size,
                    backdrop,
                    backdrop_opacity,
                    ..
                } => {
                    let compact_fs = if avail_w < 175.0 { 10.0 } else { 12.0 };
                    *font_size = compact_fs;
                    *mw = avail_w.clamp(96.0, 220.0).round();
                    let card_h = (compact_fs * 3.8).clamp(36.0, 64.0).min(*mw * 0.48);
                    *x = center_x;
                    *y = (cursor_bottom - card_h * 0.5).round();
                    *backdrop = true;
                    if backdrop_opacity.is_none() {
                        *backdrop_opacity = Some(74);
                    }
                    cursor_bottom -= card_h + 6.0;
                }
                Layer::BarGauge {
                    x,
                    y,
                    width: bw,
                    height: bh,
                    color,
                    backdrop,
                    ..
                } => {
                    *bw = avail_w.round();
                    *bh = (*bh).clamp(8.0, 14.0);
                    *x = (center_x - *bw * 0.5).round();
                    *y = (cursor_bottom - *bh - 2.0).round();
                    *backdrop = backdrop_on;
                    if let Some(c) = accent_a.as_deref() {
                        *color = c.to_string();
                    }
                    cursor_bottom -= *bh + 14.0;
                }
                Layer::Sparkline {
                    x,
                    y,
                    width: sw,
                    height: sh,
                    color,
                    backdrop,
                    ..
                } => {
                    *sw = avail_w.round();
                    *sh = (*sh).clamp(38.0, (h * 0.24).max(42.0)).round();
                    *x = (center_x - *sw * 0.5).round();
                    *y = (cursor_bottom - *sh).round();
                    *backdrop = backdrop_on;
                    if let Some(c) = accent_b.as_deref() {
                        *color = c.to_string();
                    }
                    cursor_bottom -= *sh + 6.0;
                }
                Layer::AudioVisualizer {
                    x,
                    y,
                    width: vw,
                    height: vh,
                    ..
                } => {
                    *vw = avail_w.round();
                    *vh = (*vh).clamp(24.0, 44.0);
                    *x = (center_x - *vw * 0.5).round();
                    *y = (cursor_bottom - *vh).round();
                    cursor_bottom -= *vh + 6.0;
                }
                _ => {}
            }
        }
    }

    let sensors = SensorSnapshot::default();
    for index in target_indices {
        updated[index] = crate::render::canvas::fit_layer(&updated[index], &sensors, w, h);
    }
    updated
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_vision_scene_object() {
        let raw = "```json\n{\"subject_box\":[0.38,0.05,0.88,0.92],\"primary_color\":\"#ff6b9d\",\"secondary_color\":\"#7ad3ff\",\"backdrop\":true}\n```";
        let scene = extract_json_object(raw).expect("should parse");
        assert!((scene.subject_box[0] - 0.38).abs() < 0.01);
        assert_eq!(
            valid_hex(scene.primary_color.as_deref().unwrap()),
            Some("#FF6B9D".into())
        );
    }

    #[test]
    fn locked_layers_remain_unchanged() {
        let mut theme = Theme::default_starter();
        let scene = extract_json_object(r#"{"subject_box":[0.2,0.2,0.8,0.9]}"#).unwrap();
        for count in [1, theme.layers.len()] {
            for layer in theme.layers.iter_mut().take(count) {
                match layer {
                    Layer::RingGauge { locked, .. }
                    | Layer::SensorValue { locked, .. }
                    | Layer::BarGauge { locked, .. } => *locked = true,
                    _ => panic!("unexpected starter layer"),
                }
            }
            let placed = compose_designer_hud_layout(&theme, 320., 240., &scene);
            assert_eq!(
                serde_json::to_value(&placed[..count]).unwrap(),
                serde_json::to_value(&theme.layers[..count]).unwrap()
            );
        }
    }

    #[test]
    fn ignores_unrelated_model_output() {
        for input in [
            "{}",
            "not JSON",
            r#"{"error":"unavailable"}"#,
            r#"{"subject_box":[1,2]}"#,
        ] {
            assert!(extract_json_object(input).is_none());
        }
    }

    #[test]
    fn background_preview_excludes_widgets_and_fails_on_missing_media() {
        let mut theme = Theme::default_starter();
        theme.background = BackgroundSource::Solid {
            color: "#123456".into(),
        };
        let (bg, jpeg) = render_transformed_background(&theme, 320, 240).unwrap();
        assert!(bg.pixels().all(|px| px.0 == [18, 52, 86, 255]));
        assert!(jpeg.starts_with(&[255, 216]));
        let folder = tempfile::tempdir().unwrap();
        theme.background = BackgroundSource::Media {
            path: folder
                .path()
                .join("missing.png")
                .to_string_lossy()
                .into_owned(),
        };
        assert!(render_transformed_background(&theme, 320, 240).is_err());
    }

    #[test]
    fn invalid_api_headers_rejected_locally() {
        for key in ["", " ", "fake\r\nsecond-header", "fake key"] {
            assert!(query_vision_scene(&[], key, "")
                .unwrap_err()
                .to_string()
                .contains("API-ключ"));
        }
    }

    #[test]
    fn offline_layout_scenarios() {
        for (w, h) in [(320, 240), (240, 320), (480, 480), (800, 480)] {
            for subject_box in [
                [0., 0., 0.4, 0.7],
                [0.6, 0.2, 1., 1.],
                [0.3, 0.2, 0.7, 0.8],
                [1., 1., 0., 0.],
            ] {
                let scene = VisionSceneAnalysis {
                    subject_box: sanitize_subject_box(subject_box),
                    primary_color: Some("#ffaa00".into()),
                    secondary_color: None,
                    backdrop: Some(true),
                };
                for count in [1, 4, 5, 8, 12] {
                    let mut theme = Theme::default_starter();
                    theme.layers = theme.layers.iter().cycle().take(count).cloned().collect();
                    let result = compose_designer_hud_layout(&theme, w as f32, h as f32, &scene);
                    assert_eq!(result.len(), count);
                    for (before, after) in theme.layers.iter().zip(&result) {
                        assert_eq!(before.id(), after.id());
                        let data = serde_json::to_value(after).unwrap();
                        let x = data["x"].as_f64().unwrap();
                        let y = data["y"].as_f64().unwrap();
                        assert!((0.0..=w as f64).contains(&x) && (0.0..=h as f64).contains(&y));
                    }
                }
            }
        }
    }

    #[test]
    #[ignore = "live OpenRouter API check + rendered PNG preview on user's real theme"]
    fn live_openrouter_auto_layout_smoke() {
        use crate::sensors::music::Playback;
        use crate::sensors::{SensorCategory, SensorReading};

        let appdata = std::env::var("APPDATA").expect("APPDATA");
        let dir = std::path::PathBuf::from(appdata).join("com.thermalright.lcd.controller");
        let settings_raw =
            std::fs::read_to_string(dir.join("settings.json")).expect("settings.json");
        let settings: crate::theme::AppSettings =
            serde_json::from_str(settings_raw.trim_start_matches('\u{feff}'))
                .expect("parse settings");
        let theme_path = dir
            .join("themes")
            .join(format!("{}.json", settings.active_theme_id));
        let mut theme: Theme = std::fs::read_to_string(&theme_path)
            .ok()
            .and_then(|s| serde_json::from_str(s.trim_start_matches('\u{feff}')).ok())
            .expect("load active theme");

        println!(
            "Testing active theme '{}' ({} layers)",
            theme.name,
            theme.layers.len()
        );
        let res = auto_layout_with_openrouter(
            &theme,
            320,
            240,
            &settings.openrouter_api_key,
            &settings.openrouter_model,
        )
        .expect("OpenRouter auto layout failed");
        println!(
            "AI LAYOUT SUCCEEDED with model: {} ({} layers)",
            res.model,
            res.layers.len()
        );

        // Render the actual 320x240 frame with realistic mock sensors (all 12 widgets visible!)
        let (bg_rgba, _) = render_transformed_background(&theme, 320, 240).unwrap();
        theme.layers = res.layers.clone();
        let mut snap = SensorSnapshot::default();
        for (id, name, cat, val, unit, disp) in [
            (
                "cpu.temp",
                "CPU Temp",
                SensorCategory::Cpu,
                62.0,
                "°C",
                Some("62°C"),
            ),
            ("cpu.load", "CPU Load", SensorCategory::Cpu, 38.0, "%", None),
            (
                "gpu.temp",
                "GPU Temp",
                SensorCategory::Gpu,
                58.0,
                "°C",
                Some("58°C"),
            ),
            ("gpu.load", "GPU Load", SensorCategory::Gpu, 74.0, "%", None),
            (
                "system.time",
                "Time",
                SensorCategory::System,
                74160.0,
                "s",
                Some("20:36"),
            ),
            (
                "weather.temp",
                "Weather wmo:2",
                SensorCategory::System,
                14.0,
                "°C",
                Some("+14°"),
            ),
            (
                "ai.chatgpt.short",
                "ChatGPT",
                SensorCategory::Ai,
                84.0,
                "%",
                None,
            ),
            (
                "ai.chatgpt.weekly",
                "ChatGPT W",
                SensorCategory::Ai,
                71.0,
                "%",
                None,
            ),
            (
                "ai.antigravity.short",
                "Antigravity",
                SensorCategory::Ai,
                92.0,
                "%",
                None,
            ),
            (
                "ai.antigravity.weekly",
                "Antigravity W",
                SensorCategory::Ai,
                66.0,
                "%",
                None,
            ),
            (
                "battery.dev_mchose_a7_v3_ultra",
                "🖱️ MCHOSE A7",
                SensorCategory::System,
                85.0,
                "%",
                None,
            ),
            (
                "battery.dev_mchose_2_4g_wireless",
                "⌨️ MCHOSE KBD",
                SensorCategory::System,
                100.0,
                "%",
                Some("100% ⚡"),
            ),
            (
                "battery.dev_mchose_x9",
                "🎧 MCHOSE X9",
                SensorCategory::System,
                100.0,
                "%",
                None,
            ),
        ] {
            snap.readings.push(SensorReading {
                id: id.into(),
                name: name.into(),
                category: cat,
                value: val,
                unit: unit.into(),
                display_text: disp.map(Into::into),
            });
        }
        snap.music = Some(Playback {
            source: "Spotify".into(),
            title: "Darling in the Franxx".into(),
            artist: "Kiss of Death".into(),
            position: 82.0,
            duration: Some(248.0),
            rate: 1.0,
            sampled_at: Some(std::time::Instant::now()),
            cover: None,
        });

        let rendered = compose_frame(&bg_rgba, 320, 240, &theme, &snap).expect("compose_frame");
        let out_dir = std::path::Path::new("target").join("qa-preview");
        std::fs::create_dir_all(&out_dir).expect("create preview folder");
        let out_png = out_dir.join("ai_preview.png");
        rendered.save(&out_png).expect("save preview png");
        println!("Saved rendered preview to {}", out_png.display());
    }
}
