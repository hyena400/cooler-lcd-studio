#[path = "effects.rs"]
mod effects;

#[path = "instruments.rs"]
mod instruments;

use std::io::Cursor;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use image::codecs::jpeg::JpegEncoder;
use image::{imageops, ExtendedColorType, RgbaImage};
use tiny_skia::{
    Color, FillRule, FilterQuality, LineCap, Paint, PathBuilder, Pixmap, PixmapPaint, Rect, Stroke,
    Transform,
};

use crate::device::protocol::PixelFormat;
use crate::error::{AppError, AppResult};
use crate::render::contrast::parse_hex_color;
use crate::render::fonts::{
    centered_text_bounds, draw_text_centered, draw_text_centered_styled, load_font, measure_text,
};
use crate::sensors::{SensorSnapshot, CLOCK_SENSOR_ID};
use crate::theme::{AudioVisStyle, BackgroundFit, GaugeStyle, Layer, QuotaShape, Theme};

#[path = "quota_cycle.rs"]
pub(crate) mod quota_cycle;

const JPEG_QUALITY: u8 = 96;

/// Renders all visible foreground layers onto a transparent premultiplied `Pixmap`
/// so animated video frames can reuse the rendered overlay between sensor/clock updates.
pub(crate) fn render_overlay(
    target_width: u32,
    target_height: u32,
    theme: &Theme,
    sensors: &SensorSnapshot,
    cycle: &quota_cycle::QuotaCycle,
) -> AppResult<Pixmap> {
    let mut overlay = Pixmap::new(target_width, target_height).ok_or_else(|| {
        AppError::Render(format!(
            "invalid overlay dimensions: {target_width}x{target_height}"
        ))
    })?;
    let layers: Vec<_> = theme
        .layers
        .iter()
        .filter(|layer| layer_is_visible(layer, sensors))
        .map(|layer| fit_layer(layer, sensors, target_width as f32, target_height as f32))
        .collect();
    let backdrops = group_backdrops(&layers, sensors, target_height as f32);
    for (layer, backdrop) in layers.iter().zip(&backdrops) {
        if cycle.draw(&mut overlay, layer, sensors, backdrop.as_ref()) {
            continue;
        }
        draw_positioned_layer(&mut overlay, layer, sensors, |pixmap| {
            if let Some((path, color)) = backdrop {
                fill_backdrop_path(pixmap, path, *color);
            }
        });
    }
    Ok(overlay)
}

/// Composites a background frame with a pre-rendered transparent widget overlay.
pub fn compose_frame_with_overlay(
    bg: &RgbaImage,
    target_width: u32,
    target_height: u32,
    theme: &Theme,
    overlay: &Pixmap,
) -> AppResult<RgbaImage> {
    let mut pixmap = Pixmap::new(target_width, target_height).ok_or_else(|| {
        AppError::Render(format!(
            "invalid frame dimensions: {target_width}x{target_height}"
        ))
    })?;
    pixmap.fill(Color::from_rgba8(12, 14, 18, 255));
    draw_background_pixmap(&mut pixmap, bg, target_width, target_height, theme);

    let paint = PixmapPaint {
        opacity: 1.0,
        blend_mode: tiny_skia::BlendMode::SourceOver,
        quality: FilterQuality::Nearest,
    };
    pixmap.draw_pixmap(0, 0, overlay.as_ref(), &paint, Transform::identity(), None);
    Ok(finalize_pixmap(&pixmap, theme.brightness))
}

fn draw_background_pixmap(
    pixmap: &mut Pixmap,
    bg: &RgbaImage,
    target_width: u32,
    target_height: u32,
    theme: &Theme,
) {
    if let Some(mut bg_pixmap) = Pixmap::new(bg.width(), bg.height()) {
        let dst = bg_pixmap.data_mut();
        for (dst_px, src_px) in dst.as_chunks_mut::<4>().0.iter_mut().zip(bg.pixels()) {
            let a = src_px[3] as u16;
            dst_px[0] = ((src_px[0] as u16 * a) / 255) as u8;
            dst_px[1] = ((src_px[1] as u16 * a) / 255) as u8;
            dst_px[2] = ((src_px[2] as u16 * a) / 255) as u8;
            dst_px[3] = src_px[3];
        }

        let (base_sx, base_sy) = compute_fit_scale_xy(
            bg.width(),
            bg.height(),
            target_width,
            target_height,
            theme.background_transform.fit,
        );
        let user_scale = theme.background_transform.scale.clamp(0.1, 4.0);
        let scale_x = (base_sx * user_scale).max(0.05);
        let scale_y = (base_sy * user_scale).max(0.05);
        let draw_w = (bg.width() as f32) * scale_x;
        let draw_h = (bg.height() as f32) * scale_y;
        let tx = (target_width as f32 - draw_w) * 0.5 + theme.background_transform.offset_x;
        let ty = (target_height as f32 - draw_h) * 0.5 + theme.background_transform.offset_y;

        let xform = Transform::from_scale(scale_x, scale_y).post_translate(tx, ty);
        let paint = PixmapPaint {
            opacity: 1.0,
            blend_mode: tiny_skia::BlendMode::SourceOver,
            quality: FilterQuality::Bilinear,
        };
        pixmap.draw_pixmap(0, 0, bg_pixmap.as_ref(), &paint, xform, None);
    }
    if let Some(tint) = &theme.tint {
        let [r, g, b, _] = parse_hex_color(&tint.color);
        let alpha = u16::from(tint.opacity.min(100)) * 255 / 100;
        let color = format!("#{r:02X}{g:02X}{b:02X}{alpha:02X}");
        let paint = paint_gradient_or_hex(
            &color,
            tint.gradient.then_some("#00000000"),
            0.0,
            target_height as f32,
            0.0,
            0.0,
        );
        if let Some(rect) = Rect::from_xywh(0., 0., target_width as f32, target_height as f32) {
            pixmap.fill_rect(rect, &paint, Transform::identity(), None);
        }
    }
}

fn finalize_pixmap(pixmap: &Pixmap, brightness: u8) -> RgbaImage {
    let brightness_scale = (brightness.min(100) as f32) / 100.0;
    let mut out = RgbaImage::new(pixmap.width(), pixmap.height());
    for (src_px, dst_px) in pixmap
        .data()
        .as_chunks::<4>()
        .0
        .iter()
        .zip(out.pixels_mut())
    {
        dst_px[0] = ((src_px[0] as f32) * brightness_scale) as u8;
        dst_px[1] = ((src_px[1] as f32) * brightness_scale) as u8;
        dst_px[2] = ((src_px[2] as f32) * brightness_scale) as u8;
        dst_px[3] = 255;
    }
    out
}

/// Renders a theme frame (transformed background + Liquid Glass + layers).
pub fn compose_frame(
    bg: &RgbaImage,
    target_width: u32,
    target_height: u32,
    theme: &Theme,
    sensors: &SensorSnapshot,
) -> AppResult<RgbaImage> {
    let mut pixmap = Pixmap::new(target_width, target_height).ok_or_else(|| {
        AppError::Render(format!(
            "invalid frame dimensions: {target_width}x{target_height}"
        ))
    })?;
    pixmap.fill(Color::from_rgba8(12, 14, 18, 255));
    draw_background_pixmap(&mut pixmap, bg, target_width, target_height, theme);

    let layers: Vec<_> = theme
        .layers
        .iter()
        .filter(|layer| layer_is_visible(layer, sensors))
        .map(|layer| fit_layer(layer, sensors, target_width as f32, target_height as f32))
        .collect();
    let backdrops = group_backdrops(&layers, sensors, target_height as f32);
    for (layer, backdrop) in layers.iter().zip(&backdrops) {
        draw_positioned_layer(&mut pixmap, layer, sensors, |pixmap| {
            if let Some((path, color)) = backdrop {
                fill_backdrop_path(pixmap, path, *color);
            }
        });
    }

    Ok(finalize_pixmap(&pixmap, theme.brightness))
}

/// Keep editor coordinates in the user's orientation and rotate only the USB frame.
pub fn panel_frame(image: &RgbaImage, rotation: u16) -> std::borrow::Cow<'_, RgbaImage> {
    use std::borrow::Cow;
    match rotation {
        90 => Cow::Owned(imageops::rotate90(image)),
        180 => Cow::Owned(imageops::rotate180(image)),
        270 => Cow::Owned(imageops::rotate270(image)),
        _ => Cow::Borrowed(image),
    }
}

/// Computes the `(scale_x, scale_y)` base factors to fit `bg_w x bg_h` into `target_w x target_h`.
pub fn compute_fit_scale_xy(
    bg_w: u32,
    bg_h: u32,
    target_w: u32,
    target_h: u32,
    fit: BackgroundFit,
) -> (f32, f32) {
    if bg_w == 0 || bg_h == 0 {
        return (1.0, 1.0);
    }
    let sx = target_w as f32 / bg_w as f32;
    let sy = target_h as f32 / bg_h as f32;
    match fit {
        BackgroundFit::Contain => {
            let s = sx.min(sy);
            (s, s)
        }
        BackgroundFit::Cover => {
            let s = sx.max(sy);
            (s, s)
        }
        BackgroundFit::Stretch => (sx, sy),
    }
}

/// Encodes an RGBA frame into the wire format required by the LCD panel (JPEG or RGB565).
pub fn encode_frame(image: &RgbaImage, format: PixelFormat) -> AppResult<Vec<u8>> {
    match format {
        PixelFormat::Jpeg => {
            let mut rgb = Vec::with_capacity((image.width() * image.height() * 3) as usize);
            for p in image.pixels() {
                rgb.extend_from_slice(&[p[0], p[1], p[2]]);
            }
            let mut out = Vec::with_capacity(64 * 1024);
            let mut encoder = JpegEncoder::new_with_quality(Cursor::new(&mut out), JPEG_QUALITY);
            encoder
                .encode(&rgb, image.width(), image.height(), ExtendedColorType::Rgb8)
                .map_err(|e| AppError::Render(format!("JPEG encoding failed: {e}")))?;
            Ok(out)
        }
        PixelFormat::Rgb565Le => Ok(encode_rgb565(image, false)),
        PixelFormat::Rgb565Be => Ok(encode_rgb565(image, true)),
    }
}

fn encode_rgb565(image: &RgbaImage, big_endian: bool) -> Vec<u8> {
    let mut out = Vec::with_capacity((image.width() * image.height() * 2) as usize);
    for p in image.pixels() {
        let r = (p[0] as u16) >> 3;
        let g = (p[1] as u16) >> 2;
        let b = (p[2] as u16) >> 3;
        let pixel = (r << 11) | (g << 5) | b;
        let bytes = if big_endian {
            pixel.to_be_bytes()
        } else {
            pixel.to_le_bytes()
        };
        out.extend_from_slice(&bytes);
    }
    out
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct LayerBox {
    left: u32,
    top: u32,
    width: u32,
    height: u32,
    x: f32,
    y: f32,
}

pub type LayerBoxes = std::collections::HashMap<String, LayerBox>;

/// Measure visible pixels with the LCD renderer.
pub fn measure_layers(
    theme: &Theme,
    sensors: &SensorSnapshot,
    width: u32,
    height: u32,
) -> LayerBoxes {
    let mut boxes = LayerBoxes::new();
    let Some(mut mask) = Pixmap::new(width, height) else {
        return boxes;
    };
    for layer in theme
        .layers
        .iter()
        .filter(|layer| layer_is_visible(layer, sensors))
    {
        let mut fitted = fit_layer(layer, sensors, width as f32, height as f32);
        // Skip shading when measuring the alpha mask.
        match &mut fitted {
            Layer::SensorValue { effects, .. } | Layer::RingGauge { effects, .. }
            | Layer::Music { effects, .. } | Layer::Text { effects, .. }
            | Layer::AnalogClock { effects, .. } | Layer::AudioVisualizer { effects, .. }
            | Layer::BarGauge { effects, .. } | Layer::Sparkline { effects, .. } => *effects = Default::default(),
        }
        mask.data_mut().fill(0);
        draw_layer(&mut mask, &fitted, sensors);
        let (mut left, mut top, mut right, mut bottom) = (width, height, 0, 0);
        for (row, pixels) in mask.pixels().chunks_exact(width as usize).enumerate() {
            if let Some(first) = pixels.iter().position(|p| p.alpha() > 0) {
                let last = pixels.iter().rposition(|p| p.alpha() > 0).unwrap_or(first);
                left = left.min(first as u32);
                top = top.min(row as u32);
                right = right.max(last as u32 + 1);
                bottom = row as u32 + 1;
            }
        }
        let (x, y) = match fitted {
            Layer::SensorValue { x, y, .. }
            | Layer::Text { x, y, .. }
            | Layer::RingGauge { x, y, .. }
            | Layer::BarGauge { x, y, .. }
            | Layer::Music { x, y, .. }
            | Layer::Sparkline { x, y, .. }
            | Layer::AudioVisualizer { x, y, .. }
            | Layer::AnalogClock { x, y, .. } => (x, y),
        };
        if right > left && bottom > top {
            boxes.insert(
                layer.id().into(),
                LayerBox {
                    left,
                    top,
                    width: right - left,
                    height: bottom - top,
                    x,
                    y,
                },
            );
        }
    }
    boxes
}

const HORSESHOE_START: f32 = 145.0;
const HORSESHOE_SWEEP: f32 = 250.0;
const WEEKLY_VERTICAL_OFFSET: f32 = 1.65;

fn quota_dial_radius(
    custom: Option<f32>,
    card_width: f32,
    card_height: f32,
    font_size: f32,
) -> f32 {
    custom
        .map(|radius| radius.clamp(18.0, 160.0))
        .unwrap_or_else(|| (card_width.max(card_height) * 0.5).max(font_size * 1.75))
}

fn weekly_horseshoe(
    radius: f32,
    outer_stroke: f32,
    inner_stroke: Option<f32>,
    automatic_stroke: f32,
    offset_y: f32,
    arc_gap: f32,
    concentric: bool,
) -> (f32, f32, f32) {
    let default_stroke = if concentric {
        automatic_stroke
    } else {
        (automatic_stroke * 0.8).max(2.0)
    };
    let stroke = inner_stroke.unwrap_or(default_stroke).clamp(1.0, 32.0);
    if concentric {
        let inner_edge = radius - outer_stroke * 0.5;
        let stroke = stroke.min((inner_edge - 2.0).max(1.0));
        let gap = arc_gap
            .clamp(0.0, 24.0)
            .min((inner_edge - stroke - 2.0).max(0.0));
        (inner_edge - stroke * 0.5 - gap, stroke, 0.0)
    } else {
        (
            radius,
            stroke,
            radius * WEEKLY_VERTICAL_OFFSET + offset_y.clamp(-100.0, 100.0),
        )
    }
}

/// Limit translation before considering any resize of the two arcs.
fn fit_weekly_center(
    (radius, stroke, y): (f32, f32, f32),
    (outer_top, outer_bottom): (f32, f32),
    height: f32,
) -> (f32, f32, f32) {
    let inner_top = radius + stroke * 0.5;
    let inner_bottom = radius * HORSESHOE_START.to_radians().sin() + stroke * 0.5;
    let min_y = outer_bottom + inner_top - height + 2.0;
    let max_y = height - 2.0 - outer_top - inner_bottom;
    let y = if min_y <= max_y {
        y.clamp(min_y, max_y)
    } else {
        y
    };
    (radius, stroke, y)
}

fn horseshoe_extent(radius: f32, stroke: f32, font_size: f32) -> (f32, f32) {
    let top = radius + stroke * 0.5;
    let arc_bottom = radius * HORSESHOE_START.to_radians().sin() + stroke * 0.5;
    let label_bottom = radius * 0.44 + (font_size * 0.26).max(4.0);
    (top, arc_bottom.max(label_bottom))
}

fn ring_font_size(radius: f32, thickness: f32, custom: Option<f32>) -> f32 {
    let inner = (radius - thickness * 0.5).max(0.0);
    custom
        .unwrap_or(inner * 0.72)
        .clamp(8.0, (inner * 0.95).clamp(8.0, 72.0))
}

fn has_backdrop(layer: &Layer) -> bool {
    let (enabled, opacity) = match layer {
        Layer::SensorValue {
            backdrop,
            backdrop_opacity,
            ..
        }
        | Layer::Music {
            backdrop,
            backdrop_opacity,
            ..
        }
        | Layer::Text {
            backdrop,
            backdrop_opacity,
            ..
        }
        | Layer::RingGauge {
            backdrop,
            backdrop_opacity,
            ..
        }
        | Layer::BarGauge {
            backdrop,
            backdrop_opacity,
            ..
        }
        | Layer::Sparkline {
            backdrop,
            backdrop_opacity,
            ..
        }
        | Layer::AudioVisualizer {
            backdrop,
            backdrop_opacity,
            ..
        }
        | Layer::AnalogClock {
            backdrop,
            backdrop_opacity,
            ..
        } => (*backdrop, backdrop_opacity.unwrap_or(65)),
    };
    enabled && opacity != 0
}

fn backdrop_padding(layer: &Layer, width: f32, height: f32) -> f32 {
    if has_backdrop(layer) {
        (width.min(height) * 0.075).clamp(3.0, 10.0)
    } else {
        0.0
    }
}

fn layer_bounds(layer: &Layer, sensors: &SensorSnapshot, height: f32) -> (f32, f32, f32, f32) {
    let (left, top, width, height) = layer_footprint(layer, sensors, height);
    let padding = backdrop_padding(layer, width, height);
    (
        left - padding,
        top - padding,
        width + padding * 2.0,
        height + padding * 2.0,
    )
}

fn rotated_layer_bounds(
    layer: &Layer,
    sensors: &SensorSnapshot,
    height: f32,
) -> (f32, f32, f32, f32) {
    let (left, top, width, height) = layer_bounds(layer, sensors, height);
    let (sine, cosine) = layer.rotation().to_radians().sin_cos();
    let rotated_width = width * cosine.abs() + height * sine.abs();
    let rotated_height = height * cosine.abs() + width * sine.abs();
    (
        left + (width - rotated_width) * 0.5,
        top + (height - rotated_height) * 0.5,
        rotated_width,
        rotated_height,
    )
}

fn music_dimensions(width: f32, font_size: f32) -> (f32, f32) {
    let width = width.max(72.0);
    (
        width,
        (font_size * 3.8).clamp(36.0, 112.0).min(width * 0.48),
    )
}

fn music_time(seconds: f64) -> String {
    let seconds = seconds.max(0.0) as u64;
    format!("{}:{:02}", seconds / 60, seconds % 60)
}

fn truncate_music_text(text: &str, width: f32, family: &str, weight: u16, size: f32) -> String {
    if layer_text_size(text, family, weight, size).0 <= width {
        return text.to_owned();
    }
    let mut result = String::new();
    for ch in text.chars() {
        result.push(ch);
        let candidate = format!("{result}…");
        if layer_text_size(&candidate, family, weight, size).0 > width {
            result.pop();
            break;
        }
    }
    result.push('…');
    result
}

fn draw_music(
    pixmap: &mut Pixmap,
    layer: &Layer,
    playback: &crate::sensors::music::Playback,
    draw_backdrop: impl FnOnce(&mut Pixmap),
) {
    let Layer::Music {
        x,
        y,
        width,
        font_size,
        font_family,
        font_weight,
        color,
        color_end,
        ..
    } = layer
    else {
        return;
    };
    let (width, height) = music_dimensions(*width, *font_size);
    let left = *x - width / 2.0;
    let top = *y - height / 2.0;
    draw_backdrop(pixmap);

    let size = (height - 12.0).min((width - 72.0).max(10.0));
    let art_x = left + 6.0;
    let art_y = top + (height - size) * 0.5;
    if let Some(cover) = &playback.cover {
        let transform =
            Transform::from_scale(size / cover.width() as f32, size / cover.height() as f32)
                .post_translate(art_x, art_y);
        let mask = rounded_rect_path(art_x, art_y, size, size, 6.0).and_then(|path| {
            let mut mask = tiny_skia::Mask::new(pixmap.width(), pixmap.height())?;
            mask.fill_path(&path, FillRule::Winding, true, Transform::identity());
            Some(mask)
        });
        pixmap.draw_pixmap(
            0,
            0,
            cover.as_ref().as_ref(),
            &PixmapPaint {
                quality: FilterQuality::Bilinear,
                ..PixmapPaint::default()
            },
            transform,
            mask.as_ref(),
        );
    } else {
        fill_rounded_rect(pixmap, art_x, art_y, size, size, 6.0, "#35425A");
        draw_text_centered(
            pixmap,
            "♫",
            art_x + size * 0.5,
            art_y + size * 0.5,
            (size * 0.65).max(8.0),
            "segoe_ui",
            700,
            "#FFFFFF",
        );
    }

    let text_x = art_x + size + 8.0;
    let text_w = (left + width - text_x - 8.0).max(1.0);
    let text_center = text_x + text_w * 0.5;
    let title_size = (*font_size).clamp(8.0, 32.0).min(text_w * 0.24);
    let detail_size = (title_size * 0.68).clamp(8.0, 18.0);
    let title = truncate_music_text(
        &playback.title,
        text_w,
        font_family,
        *font_weight,
        title_size,
    );
    let artist = if playback.artist.is_empty() {
        &playback.source
    } else {
        &playback.artist
    };
    let timeline = playback
        .duration
        .filter(|duration| *duration > 0.0)
        .map(|total| {
            let position = playback.current_position().clamp(0.0, total);
            (position / total, music_time(position), music_time(total))
        });
    let (left_timer, right_timer) = timeline.as_ref().map_or((0.0, 0.0), |(_, elapsed, total)| {
        (
            layer_text_size(elapsed, font_family, 400, detail_size).0,
            layer_text_size(total, font_family, 400, detail_size).0,
        )
    });
    let gap = if timeline.is_some() { 5.0 } else { 0.0 };
    let artist_width = (text_w - left_timer - right_timer - gap * 2.0).max(0.0);
    let timer_y = top + height * 0.48;
    draw_text_centered_styled(
        pixmap,
        &title,
        text_center,
        top + height * 0.24,
        title_size,
        font_family,
        *font_weight,
        color,
        color_end.as_deref(),
        None,
    );
    if artist_width >= detail_size {
        let artist = truncate_music_text(artist, artist_width, font_family, 400, detail_size);
        draw_text_centered(
            pixmap,
            &artist,
            text_x + left_timer + gap + artist_width * 0.5,
            timer_y,
            detail_size,
            font_family,
            400,
            "#D1D8E5",
        );
    }

    let bar_h = (height * 0.055).clamp(2.0, 5.0);
    let bar_y = top + height * 0.67;
    fill_rounded_rect(
        pixmap,
        text_x,
        bar_y,
        text_w,
        bar_h,
        bar_h * 0.5,
        "#FFFFFF40",
    );
    if let Some((progress, elapsed, total)) = timeline {
        if progress > 0.0 {
            fill_rounded_rect_gradient(
                pixmap,
                text_x,
                bar_y,
                text_w * progress as f32,
                bar_h,
                bar_h * 0.5,
                if color_end.is_some() {
                    color
                } else {
                    "#74E2BD"
                },
                color_end.as_deref(),
            );
        }
        for (text, x) in [
            (elapsed, text_x + left_timer * 0.5),
            (total, text_x + text_w - right_timer * 0.5),
        ] {
            draw_text_centered(
                pixmap,
                &text,
                x,
                timer_y,
                detail_size,
                font_family,
                400,
                "#D1D8E5",
            );
        }
    }
}

fn layer_footprint(layer: &Layer, sensors: &SensorSnapshot, height: f32) -> (f32, f32, f32, f32) {
    match layer {
        Layer::RingGauge { instrument: Some(i), .. } => {
            let (w,h) = instruments::size(i);
            (-w/2., -h/2., w,h)
        }
        Layer::RingGauge {
            radius,
            thickness,
            backdrop,
            style,
            show_percent,
            font_size,
            ..
        } => {
            let edge = radius + thickness * 0.5;
            let end_y = match style {
                GaugeStyle::Circle | GaugeStyle::MinimalRing => *radius,
                GaugeStyle::Horseshoe | GaugeStyle::Segmented => {
                    radius * HORSESHOE_START.to_radians().sin()
                }
                GaugeStyle::Semi => 0.0,
            };
            let value_bottom = if *show_percent {
                ring_font_size(*radius, *thickness, *font_size) * 0.5
            } else {
                0.0
            };
            let plate_bottom = if *backdrop && *style == GaugeStyle::Semi {
                radius * 0.34
            } else {
                0.0
            };
            let bottom = (end_y + thickness * 0.5)
                .max(value_bottom)
                .max(plate_bottom);
            (-edge, -edge, edge * 2.0, edge + bottom)
        }
        Layer::BarGauge {
            width,
            height,
            label,
            ..
        } => {
            if label.trim().is_empty() {
                (0.0, 0.0, *width, *height)
            } else {
                (0.0, -19.0, *width, *height + 19.0)
            }
        }
        Layer::SensorValue {
            font_family,
            font_weight,
            font_size,
            label,
            decimals,
            show_unit,
            clock_show_seconds,
            sensor_id,
            quota_shape,
            paired_quota,
            concentric_quota,
            quota_outer_stroke,
            quota_inner_stroke,
            quota_inner_offset_y,
            quota_arc_gap,
            quota_radius,
            ..
        } => {
            let text = sensor_text(
                sensors,
                sensor_id,
                *decimals,
                *show_unit,
                *clock_show_seconds,
            );
            let dial = matches!(quota_shape, QuotaShape::Ring | QuotaShape::Horseshoe);
            let (w, h) = layer_text_size(
                if dial { "100%" } else { &text },
                font_family,
                *font_weight,
                *font_size,
            );
            let label_size = (*font_size * 0.34).clamp(11.0, 26.0);
            let (label_w, label_h) = layer_text_size(label, font_family, 400, label_size);
            let card_w = w.max(label_w) + 36.0;
            let card_h = h + if label.is_empty() {
                24.0
            } else {
                *font_size * 0.55 + 26.0
            };
            let is_ai = sensor_id.starts_with("ai.");
            let direction = if is_ai { 1.0 } else { -1.0 };
            let offset = if label.is_empty() {
                0.0
            } else {
                8.0 * direction
            };
            let automatic_stroke = (*font_size * 0.16).max(3.0);
            let stroke = quota_outer_stroke
                .unwrap_or(automatic_stroke)
                .clamp(1.0, 32.0);
            if sensor_id.starts_with("ai.")
                && matches!(quota_shape, QuotaShape::Ring | QuotaShape::Horseshoe)
            {
                let radius =
                    quota_dial_radius(*quota_radius, card_w - 2.0, card_h - 2.0, *font_size);
                let dial_font = if quota_radius.is_some() {
                    font_size.min(radius / 1.75)
                } else {
                    *font_size
                };
                if *quota_shape == QuotaShape::Horseshoe {
                    let (top, bottom) = horseshoe_extent(radius, stroke, dial_font);
                    if *paired_quota {
                        let weekly = weekly_horseshoe(
                            radius,
                            stroke,
                            *quota_inner_stroke,
                            automatic_stroke,
                            *quota_inner_offset_y,
                            *quota_arc_gap,
                            *concentric_quota,
                        );
                        let (inner_radius, inner_stroke, inner_y) = fit_weekly_center(
                            weekly,
                            (top, bottom),
                            height - 2.0 * backdrop_padding(layer, top * 2.0, height),
                        );
                        let edge = top.max(inner_radius + inner_stroke * 0.5);
                        let upper = (-top).min(inner_y - inner_radius - inner_stroke * 0.5);
                        let lower_arc = inner_y
                            + inner_radius * HORSESHOE_START.to_radians().sin()
                            + inner_stroke * 0.5;
                        let lower = bottom.max(lower_arc);
                        return (-edge, upper, edge * 2.0, lower - upper);
                    }
                    return (-top, offset - top, top * 2.0, top + bottom);
                }
                let edge = radius + stroke * 0.5;
                return (-edge, offset - edge, edge * 2.0, edge * 2.0);
            }
            let bar = sensor_id.starts_with("ai.") && *quota_shape == QuotaShape::Bar;
            let hw_kind = widget_icon_kind(sensors, sensor_id);
            let weather_extra = if sensor_id == "weather.temp" && sensors.weather_code.is_some() {
                let icon_size = (*font_size * 0.95).clamp(16.0, 64.0);
                icon_size + (icon_size * 0.25).clamp(4.0, 14.0)
            } else if sensor_id.starts_with("battery.") || hw_kind != "device" {
                let icon_size = (*font_size * 0.92).clamp(16.0, 48.0);
                let is_charging = sensor_id.starts_with("battery.") && text.contains('⚡');
                let bolt = if is_charging { icon_size * 0.65 } else { 0.0 };
                icon_size + bolt + (icon_size * 0.3).clamp(4.0, 12.0)
            } else {
                0.0
            };
            let label_y = *font_size * 0.62 * direction;
            if !bar && !has_backdrop(layer) {
                let value_bounds = load_font(font_family, *font_weight)
                    .and_then(|font| centered_text_bounds(&text, &font, *font_size, 0.0));
                let label_bounds = if label.is_empty() {
                    None
                } else {
                    load_font(font_family, 400)
                        .and_then(|font| centered_text_bounds(label, &font, label_size, label_y))
                };
                if let Some((bx, by, bw, bh)) =
                    text_footprint(value_bounds.into_iter().chain(label_bounds))
                {
                    if weather_extra > 0.0 {
                        let icon_half = (*font_size * 0.45).clamp(8.0, 32.0);
                        let top = by.min(-icon_half);
                        let bottom = (by + bh).max(icon_half);
                        let total_w = bw + weather_extra;
                        return (-total_w * 0.5, top, total_w, bottom - top);
                    }
                    return (bx, by, bw, bh);
                }
            }
            let w = (if bar {
                card_w.max(*font_size * 4.5 + 2.0)
            } else {
                card_w
            }) + weather_extra;
            let mut top = (offset - card_h * 0.5).min(-h * 0.5 - 1.0);
            let mut bottom =
                (offset + card_h * 0.5 + if bar { stroke + 10.0 } else { 0.0 }).max(h * 0.5 + 1.0);
            if !label.is_empty() {
                top = top.min(label_y - label_h * 0.5 - 1.0);
                bottom = bottom.max(label_y + label_h * 0.5 + 1.0);
            }
            (-w * 0.5, top, w, bottom - top)
        }
        Layer::Music {
            width, font_size, ..
        } => {
            let (width, height) = music_dimensions(*width, *font_size);
            (-width * 0.5, -height * 0.5, width, height)
        }
        Layer::Text {
            content,
            font_family,
            font_weight,
            font_size,
            ..
        } => {
            if !has_backdrop(layer) {
                let bounds = load_font(font_family, *font_weight)
                    .and_then(|font| centered_text_bounds(content, &font, *font_size, 0.0));
                if let Some(bounds) = text_footprint(bounds) {
                    return bounds;
                }
            }
            let (w, h) = layer_text_size(content, font_family, *font_weight, *font_size);
            let (w, h) = (w + 34.0, h + 24.0);
            (-w * 0.5, -h * 0.5, w, h)
        }
        Layer::Sparkline { width, height, .. } => (0.0, 0.0, *width, *height),
        Layer::AudioVisualizer {
            style,
            width,
            height,
            ..
        } => {
            if matches!(style, AudioVisStyle::Ring) {
                let d = width.min(*height);
                (-d * 0.5, -d * 0.5, d, d)
            } else {
                (0.0, 0.0, *width, *height)
            }
        }
        Layer::AnalogClock { radius, .. } => (-radius, -radius, radius * 2.0, radius * 2.0),
    }
}

fn text_footprint(
    bounds: impl IntoIterator<Item = ab_glyph::Rect>,
) -> Option<(f32, f32, f32, f32)> {
    let bounds = bounds.into_iter().reduce(|a, b| ab_glyph::Rect {
        min: ab_glyph::point(a.min.x.min(b.min.x), a.min.y.min(b.min.y)),
        max: ab_glyph::point(a.max.x.max(b.max.x), a.max.y.max(b.max.y)),
    })?;
    // Text positions are rounded to device pixels. Leave room for that last fractional pixel.
    Some((
        bounds.min.x - 0.5,
        bounds.min.y - 0.5,
        bounds.width() + 1.0,
        bounds.height() + 1.0,
    ))
}

/// Keep the entire rotated footprint inside the visible LCD.
pub(crate) fn fit_layer(layer: &Layer, sensors: &SensorSnapshot, width: f32, height: f32) -> Layer {
    let mut fitted = layer.clone();
    for _ in 0..8 {
        let (_, _, w, h) = rotated_layer_bounds(&fitted, sensors, height);
        let scale = (width / w).min(height / h);
        if scale >= 1.0 {
            break;
        }
        let scale = scale.max(0.01);
        match &mut fitted {
            Layer::SensorValue {
                font_size,
                quota_radius,
                weekly_percent_font_size,
                ..
            } => {
                *font_size = (*font_size * scale).max(8.0);
                if let Some(radius) = quota_radius {
                    *radius = (*radius * scale).max(24.0);
                }
                if let Some(weekly_size) = weekly_percent_font_size {
                    *weekly_size = (*weekly_size * scale).max(8.0);
                }
            }
            Layer::Music {
                width, font_size, ..
            } => {
                *width *= scale;
                *font_size = (*font_size * scale).max(8.0);
            }
            Layer::Text { font_size, .. } => *font_size = (*font_size * scale).max(8.0),
            Layer::RingGauge { instrument: Some(i), .. } => {
                let (w,h) = instruments::size(i);
                i.width = w * scale;
                i.height = h * scale;
                i.stroke *= scale;
                i.text_size *= scale;
            }
            Layer::RingGauge {
                radius, thickness, ..
            } => {
                *radius *= scale;
                *thickness *= scale;
            }
            Layer::BarGauge { width, height, .. }
            | Layer::Sparkline { width, height, .. }
            | Layer::AudioVisualizer { width, height, .. } => {
                *width *= scale;
                *height *= scale;
            }
            Layer::AnalogClock { radius, .. } => {
                *radius = (*radius * scale).max(20.0);
            }
        }
    }
    let (left, top, w, h) = rotated_layer_bounds(&fitted, sensors, height);
    let (x, y) = anchor_mut(&mut fitted);
    *x = (*x + left).min(width - w).max(0.0) - left;
    *y = (*y + top).min(height - h).max(0.0) - top;
    fitted
}

fn anchor_mut(layer: &mut Layer) -> (&mut f32, &mut f32) {
    match layer {
        Layer::SensorValue { x, y, .. }
        | Layer::Text { x, y, .. }
        | Layer::RingGauge { x, y, .. }
        | Layer::BarGauge { x, y, .. }
        | Layer::Music { x, y, .. }
        | Layer::Sparkline { x, y, .. }
        | Layer::AudioVisualizer { x, y, .. }
        | Layer::AnalogClock { x, y, .. } => (x, y),
    }
}

fn layer_text_size(text: &str, family: &str, weight: u16, size: f32) -> (f32, f32) {
    load_font(family, weight)
        .map(|font| measure_text(text, &font, size))
        .unwrap_or((text.chars().count() as f32 * size * 0.6, size))
}

fn sensor_text(
    sensors: &SensorSnapshot,
    id: &str,
    decimals: u8,
    show_unit: bool,
    clock_show_seconds: bool,
) -> String {
    let Some(reading) = sensors.get(id) else {
        return "--".into();
    };
    if let Some(text) = &reading.display_text {
        if id == CLOCK_SENSOR_ID && !clock_show_seconds {
            return text
                .rsplit_once(':')
                .map_or(text.as_str(), |(minutes, _)| minutes)
                .into();
        }
        return text.clone();
    }
    let unit = if show_unit { reading.unit.as_str() } else { "" };
    format!("{:.*}{unit}", decimals as usize, reading.value)
}

fn anim_seconds() -> f32 {
    let d = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    (d.as_secs() % 3600) as f32 + d.subsec_nanos() as f32 * 1.0e-9
}

fn charging_pulse() -> (f32, String) {
    // Gentle ~2.4s cosine breath matching the smooth clock colon fade
    let phase = 0.5 - 0.5 * (anim_seconds() * 2.6).cos();
    // Soft luminous emerald (#34D399) -> warm mint-lime (#BEF264)
    let r = (0x34 as f32 + (0xBE - 0x34) as f32 * phase).round() as u8;
    let g = (0xD3 as f32 + (0xF2 - 0xD3) as f32 * phase).round() as u8;
    let b = (0x99 as f32 + (0x64 as f32 - 0x99 as f32) * phase).round() as u8;
    (phase, format!("#{r:02X}{g:02X}{b:02X}"))
}

fn clock_colon_opacity(elapsed: Duration) -> f32 {
    let seconds = (elapsed.as_secs() % 2) as f32 + elapsed.subsec_nanos() as f32 * 1.0e-9;
    0.5 + 0.5 * (std::f32::consts::PI * seconds).cos()
}

// The arc is normalized to its scale. Its label always shows the measured quantity.
fn ring_readout(reading: &crate::sensors::SensorReading) -> String {
    if !reading.id.starts_with("battery.") {
        if let Some(text) = &reading.display_text {
            return text.clone();
        }
    }
    let digits = usize::from(reading.unit == "GB");
    format!("{:.*}{}", digits, reading.value, reading.unit)
}

#[cfg(test)]
fn ring_progress_color<'a>(sensors: &SensorSnapshot, sensor_id: &str, normal: &'a str) -> &'a str {
    resolve_thermo_color(sensors, sensor_id, normal, false)
}

fn resolve_thermo_color<'a>(
    sensors: &SensorSnapshot,
    sensor_id: &str,
    normal: &'a str,
    thermo_color: bool,
) -> &'a str {
    let Some(reading) = sensors.get(sensor_id) else {
        return normal;
    };
    if reading.category == crate::sensors::SensorCategory::Ai {
        return normal;
    }
    if sensor_id.starts_with("battery.") {
        let charging = reading
            .display_text
            .as_deref()
            .is_some_and(|t| t.contains('⚡'));
        return if charging || reading.value > 20.0 {
            "#5EE3A8"
        } else {
            "#FF4D58"
        };
    }
    if sensor_id == "weather.temp" {
        if thermo_color {
            let v = reading.value;
            return if v <= 0.0 {
                "#7AD3FF"
            } else if v <= 15.0 {
                "#A5F3FC"
            } else if v <= 26.0 {
                "#5EE3A8"
            } else {
                "#FFB020"
            };
        }
        return normal;
    }
    if thermo_color {
        let v = reading.value;
        return if v >= 85.0 {
            "#FF4D58"
        } else if v >= 72.0 {
            "#FF8C42"
        } else if v >= 58.0 {
            "#FFB020"
        } else if v >= 45.0 {
            "#7AD3FF"
        } else {
            "#5EE3A8"
        };
    }
    if matches!(reading.unit.as_str(), "%" | "°C") && reading.value > 90.0 {
        "#FF4D58"
    } else {
        normal
    }
}

fn layer_is_visible(layer: &Layer, sensors: &SensorSnapshot) -> bool {
    if layer.hidden() {
        return false;
    }
    match layer {
        Layer::SensorValue { sensor_id, .. }
        | Layer::RingGauge { sensor_id, .. }
        | Layer::BarGauge { sensor_id, .. }
        | Layer::Sparkline { sensor_id, .. } => {
            (!sensor_id.starts_with("ai.") && !sensor_id.starts_with("battery."))
                || sensors.get(sensor_id).is_some()
        }
        Layer::Text { .. } | Layer::AnalogClock { .. } => true,
        Layer::AudioVisualizer { .. } => false,
        Layer::Music { .. } => sensors.music.is_some(),
    }
}

struct Backdrop {
    rect: Rect,
    radius: f32,
    color: Color,
    rotation: f32,
}

fn backdrop_radius(rect: Rect) -> f32 {
    (rect.height() * 0.22)
        .clamp(7.0, 19.0)
        .min(rect.width() * 0.5)
        .min(rect.height() * 0.5)
}

impl Backdrop {
    fn transform(&self) -> Transform {
        Transform::from_rotate_at(
            self.rotation,
            self.rect.x() + self.rect.width() * 0.5,
            self.rect.y() + self.rect.height() * 0.5,
        )
    }

    fn bounds(&self) -> Rect {
        self.rect.transform(self.transform()).unwrap_or(self.rect)
    }

    fn path(&self) -> Option<tiny_skia::Path> {
        rounded_rect_path(
            self.rect.x(),
            self.rect.y(),
            self.rect.width(),
            self.rect.height(),
            self.radius,
        )?
        .transform(self.transform())
    }

    fn overlaps(&self, other: &Self) -> bool {
        if self.rotation != 0.0 || other.rotation != 0.0 {
            let a = self.bounds();
            let b = other.bounds();
            return a.left() < b.right()
                && a.right() > b.left()
                && a.top() < b.bottom()
                && a.bottom() > b.top();
        }
        if self.rect.right() <= other.rect.left()
            || other.rect.right() <= self.rect.left()
            || self.rect.bottom() <= other.rect.top()
            || other.rect.bottom() <= self.rect.top()
        {
            return false;
        }
        // A rounded rectangle is its inset rectangle expanded by a circle.
        let inset = self.radius + other.radius;
        let dx = (self.rect.left() - other.rect.right() + inset)
            .max(other.rect.left() - self.rect.right() + inset)
            .max(0.0);
        let dy = (self.rect.top() - other.rect.bottom() + inset)
            .max(other.rect.top() - self.rect.bottom() + inset)
            .max(0.0);
        dx * dx + dy * dy < inset * inset
    }
}

fn widget_backdrop(
    layer: &Layer,
    sensors: &SensorSnapshot,
    display_height: f32,
) -> Option<Backdrop> {
    let (x, y, color, opacity) = match layer {
        Layer::SensorValue {
            x,
            y,
            backdrop: true,
            backdrop_color,
            backdrop_opacity,
            ..
        }
        | Layer::Text {
            x,
            y,
            backdrop: true,
            backdrop_color,
            backdrop_opacity,
            ..
        }
        | Layer::RingGauge {
            x,
            y,
            backdrop: true,
            backdrop_color,
            backdrop_opacity,
            ..
        }
        | Layer::Music {
            x,
            y,
            backdrop: true,
            backdrop_color,
            backdrop_opacity,
            ..
        }
        | Layer::BarGauge {
            x,
            y,
            backdrop: true,
            backdrop_color,
            backdrop_opacity,
            ..
        }
        | Layer::Sparkline {
            x,
            y,
            backdrop: true,
            backdrop_color,
            backdrop_opacity,
            ..
        }
        | Layer::AudioVisualizer {
            x,
            y,
            backdrop: true,
            backdrop_color,
            backdrop_opacity,
            ..
        }
        | Layer::AnalogClock {
            x,
            y,
            backdrop: true,
            backdrop_color,
            backdrop_opacity,
            ..
        } => (
            *x,
            *y,
            backdrop_color.as_deref().unwrap_or("#0D0F14"),
            backdrop_opacity.unwrap_or(65).min(100),
        ),
        _ => return None,
    };
    if opacity == 0 {
        return None;
    }
    let (left, top, width, height) = layer_bounds(layer, sensors, display_height);
    let rect = Rect::from_xywh(x + left, y + top, width, height)?;
    let radius = backdrop_radius(rect);
    let [r, g, b, _] = parse_hex_color(color);
    let alpha = ((u16::from(opacity) * 255 + 50) / 100) as u8;
    Some(Backdrop {
        rect,
        radius,
        color: Color::from_rgba8(r, g, b, alpha),
        rotation: layer.rotation(),
    })
}

fn fill_backdrop_path(pixmap: &mut Pixmap, path: &tiny_skia::Path, color: Color) {
    let mut paint = Paint::default();
    paint.set_color(color);
    paint.anti_alias = true;
    pixmap.fill_path(path, &paint, FillRule::Winding, Transform::identity(), None);
}

/// Use one rounded rectangle for each connected group. Rounding the whole
/// rectangle leaves straight edges between widgets and avoids double opacity.
fn group_backdrops(
    layers: &[Layer],
    sensors: &SensorSnapshot,
    height: f32,
) -> Vec<Option<(tiny_skia::Path, Color)>> {
    let plates: Vec<_> = layers
        .iter()
        .enumerate()
        .filter_map(|(index, layer)| widget_backdrop(layer, sensors, height).map(|p| (index, p)))
        .collect();
    let mut groups = vec![None; layers.len()];
    let mut visited = vec![false; plates.len()];
    for start in 0..plates.len() {
        if visited[start] {
            continue;
        }
        visited[start] = true;
        let mut pending = vec![start];
        let mut top = start;
        let bounds = plates[start].1.bounds();
        let (mut left, mut upper, mut right, mut lower) =
            (bounds.left(), bounds.top(), bounds.right(), bounds.bottom());
        let mut members = Vec::new();
        while let Some(current) = pending.pop() {
            members.push(current);
            top = top.max(current);
            let rect = plates[current].1.bounds();
            left = left.min(rect.left());
            upper = upper.min(rect.top());
            right = right.max(rect.right());
            lower = lower.max(rect.bottom());
            for (next, (_, candidate)) in plates.iter().enumerate() {
                if !visited[next] && plates[current].1.overlaps(candidate) {
                    visited[next] = true;
                    pending.push(next);
                }
            }
        }
        if members.iter().any(|&i| plates[i].1.rotation != 0.0) {
            let mut paths = PathBuilder::new();
            for i in members {
                if let Some(path) = plates[i].1.path() {
                    paths.push_path(&path);
                }
            }
            groups[plates[start].0] = paths.finish().map(|path| (path, plates[top].1.color));
        } else if let Some(rect) = Rect::from_ltrb(left, upper, right, lower) {
            let group = Backdrop {
                rect,
                radius: backdrop_radius(rect),
                color: plates[top].1.color,
                rotation: 0.0,
            };
            groups[plates[start].0] = group.path().map(|path| (path, group.color));
        }
    }
    groups
}

fn draw_widget_backdrop(pixmap: &mut Pixmap, layer: &Layer, sensors: &SensorSnapshot) {
    if let Some(plate) = widget_backdrop(layer, sensors, pixmap.height() as f32) {
        if let Some(path) = plate.path() {
            fill_backdrop_path(pixmap, &path, plate.color);
        }
    }
}

fn draw_layer(pixmap: &mut Pixmap, layer: &Layer, sensors: &SensorSnapshot) {
    draw_positioned_layer(pixmap, layer, sensors, |pixmap| {
        draw_widget_backdrop(pixmap, layer, sensors)
    });
}

fn draw_positioned_layer(
    pixmap: &mut Pixmap,
    layer: &Layer,
    sensors: &SensorSnapshot,
    draw_backdrop: impl FnOnce(&mut Pixmap),
) {
    let display_height = pixmap.height() as f32;
    let rotation = layer.rotation();
    let fx = layer.effects();
    if rotation == 0.0 && layer.opacity() == 100 && fx.is_flat() {
        draw_layer_content(pixmap, layer, sensors, display_height, draw_backdrop);
        return;
    }

    let (left, top, width, height) = layer_bounds(layer, sensors, display_height);
    let mut local = layer.clone();
    let (x, y) = anchor_mut(&mut local);
    let margin = 2.0;
    let origin_x = *x + left - margin;
    let origin_y = *y + top - margin;
    *x = margin - left;
    *y = margin - top;
    let Some(mut widget) = Pixmap::new(
        (width + margin * 2.0).ceil() as u32,
        (height + margin * 2.0).ceil() as u32,
    ) else {
        return;
    };
    draw_backdrop(pixmap);
    draw_layer_content(&mut widget, &local, sensors, display_height, |_| {});
    if !fx.is_flat() {
        effects::apply(&mut widget, &local, fx);
    }
    let transform = Transform::from_translate(origin_x, origin_y).post_rotate_at(
        rotation,
        origin_x + margin + width * 0.5,
        origin_y + margin + height * 0.5,
    );
    pixmap.draw_pixmap(
        0,
        0,
        widget.as_ref(),
        &PixmapPaint {
            quality: FilterQuality::Bilinear,
            opacity: f32::from(layer.opacity()) / 100.0,
            ..PixmapPaint::default()
        },
        transform,
        None,
    );
}

fn draw_layer_content(
    pixmap: &mut Pixmap,
    layer: &Layer,
    sensors: &SensorSnapshot,
    display_height: f32,
    draw_backdrop: impl FnOnce(&mut Pixmap),
) {
    match layer {
        Layer::RingGauge {
            sensor_id,
            label,
            style,
            show_percent,
            font_family,
            font_weight,
            font_size,
            x,
            y,
            radius,
            thickness,
            min_value,
            max_value,
            color,
            color_end,
            track_color,
            thermo_color,
            ..
        } => {
            let val = sensors.value_of(sensor_id).unwrap_or(0.0);
            let pct = ((val - min_value) / (max_value - min_value).max(0.001)).clamp(0.0, 1.0);
            let active_color = resolve_thermo_color(sensors, sensor_id, color, *thermo_color);

            let is_battery_layer = sensor_id.starts_with("battery.");
            let is_charging_arc = is_battery_layer
                && sensors
                    .get(sensor_id)
                    .and_then(|r| r.display_text.as_deref())
                    .is_some_and(|t| t.contains('⚡'));
            let (charge_phase, charge_hex) = if is_charging_arc {
                let (p, h) = charging_pulse();
                (p, Some(h))
            } else {
                (0.0, None)
            };
            let arc_color = charge_hex.as_deref().unwrap_or(active_color);
            let arc_end = if is_charging_arc || *thermo_color || active_color == "#FF4D58" {
                None
            } else {
                color_end
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
            };
            let arc_thickness = if is_charging_arc {
                *thickness + charge_phase * 0.95
            } else {
                *thickness
            };

            draw_backdrop(pixmap);
            if let Layer::RingGauge { instrument: Some(i), .. } = layer {
                instruments::draw(pixmap, layer, i, sensors, pct, arc_color, arc_end);
                return;
            }

            match style {
                GaugeStyle::Segmented => {
                    let segments = 16usize;
                    let start_deg = 145.0f32;
                    let total_sweep = 250.0f32;
                    let gap_deg = 3.5f32;
                    let seg_sweep =
                        (total_sweep - gap_deg * (segments - 1) as f32) / segments as f32;
                    let lit = (pct * segments as f32).round() as usize;
                    for i in 0..segments {
                        let a0 = start_deg + i as f32 * (seg_sweep + gap_deg);
                        if i < lit && pct > 0.005 {
                            if let Some(end_hex) = arc_end {
                                let t = i as f32 / (segments - 1).max(1) as f32;
                                let seg_col = lerp_hex_color(arc_color, end_hex, t);
                                draw_arc(
                                    pixmap,
                                    *x,
                                    *y,
                                    *radius,
                                    arc_thickness,
                                    a0,
                                    a0 + seg_sweep,
                                    &seg_col,
                                );
                            } else {
                                draw_arc(
                                    pixmap,
                                    *x,
                                    *y,
                                    *radius,
                                    arc_thickness,
                                    a0,
                                    a0 + seg_sweep,
                                    arc_color,
                                );
                            }
                        } else {
                            draw_arc(
                                pixmap,
                                *x,
                                *y,
                                *radius,
                                arc_thickness,
                                a0,
                                a0 + seg_sweep,
                                track_color,
                            );
                        }
                    }
                }
                GaugeStyle::MinimalRing => {
                    let thin = (arc_thickness * 0.48).clamp(2.0, 4.5);
                    draw_arc(pixmap, *x, *y, *radius, thin, -90.0, 270.0, track_color);
                    if pct > 0.005 {
                        draw_arc_gradient(
                            pixmap,
                            *x,
                            *y,
                            *radius,
                            thin,
                            -90.0,
                            -90.0 + 360.0 * pct,
                            arc_color,
                            arc_end,
                        );
                    }
                    let tick_paint = paint_from_hex("#FFFFFF55");
                    let tick_stroke = Stroke {
                        width: 1.4,
                        line_cap: LineCap::Round,
                        ..Stroke::default()
                    };
                    for i in 0..12 {
                        let a =
                            (i as f32 / 12.0) * std::f32::consts::TAU - std::f32::consts::FRAC_PI_2;
                        let r0 = *radius + thin * 0.65;
                        let r1 = r0 + if i % 3 == 0 { 4.5 } else { 2.5 };
                        let mut pb = PathBuilder::new();
                        pb.move_to(*x + a.cos() * r0, *y + a.sin() * r0);
                        pb.line_to(*x + a.cos() * r1, *y + a.sin() * r1);
                        if let Some(p) = pb.finish() {
                            pixmap.stroke_path(
                                &p,
                                &tick_paint,
                                &tick_stroke,
                                Transform::identity(),
                                None,
                            );
                        }
                    }
                }
                _ => {
                    let (start_deg, sweep_deg) = match style {
                        GaugeStyle::Circle => (-90.0f32, 360.0f32),
                        GaugeStyle::Horseshoe => (145.0f32, 250.0f32),
                        GaugeStyle::Semi => (180.0f32, 180.0f32),
                        _ => (145.0f32, 250.0f32),
                    };
                    draw_arc(
                        pixmap,
                        *x,
                        *y,
                        *radius,
                        *thickness,
                        start_deg,
                        start_deg + sweep_deg,
                        track_color,
                    );
                    if pct > 0.005 {
                        draw_arc_gradient(
                            pixmap,
                            *x,
                            *y,
                            *radius,
                            arc_thickness,
                            start_deg,
                            start_deg + sweep_deg * pct,
                            arc_color,
                            arc_end,
                        );
                    }
                }
            }
            if let Some(reading) = sensors.get(sensor_id).filter(|_| *show_percent) {
                let is_battery = sensor_id.starts_with("battery.");
                let is_charging = is_battery
                    && reading
                        .display_text
                        .as_deref()
                        .is_some_and(|t| t.contains('⚡'));
                let text = ring_readout(reading);
                let inner = (*radius - *thickness * 0.5).max(0.0);
                let size = ring_font_size(*radius, *thickness, *font_size);
                let dev_kind = widget_icon_kind(sensors, sensor_id);
                let has_dev_icon = dev_kind != "device" && (is_battery || label.trim().is_empty());

                if has_dev_icon {
                    let icon_size = (inner * 0.46).clamp(9.0, 22.0);
                    let raw_value_size = size.min((inner * 0.68).max(9.0));
                    let chord_w = (inner * 1.56).max(12.0);
                    let (tw, _) = layer_text_size(
                        &text,
                        font_family,
                        font_weight.unwrap_or(700),
                        raw_value_size,
                    );
                    let value_size = if tw > chord_w {
                        (raw_value_size * (chord_w / tw)).max(8.0)
                    } else {
                        raw_value_size
                    };
                    let icon_y = *y - inner * 0.36;
                    let text_y = *y + inner * 0.24;
                    if is_charging {
                        // Only the arc/ring pulses; device icon, lightning bolt, and percentage stay completely steady
                        draw_device_kind_icon(
                            pixmap,
                            *x - inner * 0.24,
                            icon_y,
                            (icon_size * 0.94).max(8.5),
                            dev_kind,
                            active_color,
                        );
                        let bolt_size = icon_size.clamp(9.5, 20.0);
                        draw_battery_status_icon(
                            pixmap,
                            *x + inner * 0.28,
                            icon_y,
                            bolt_size,
                            pct,
                            true,
                        );
                    } else {
                        draw_device_kind_icon(
                            pixmap,
                            *x,
                            icon_y,
                            icon_size,
                            dev_kind,
                            active_color,
                        );
                    }
                    draw_text_centered(
                        pixmap,
                        &text,
                        *x,
                        text_y,
                        value_size,
                        font_family,
                        font_weight.unwrap_or(700),
                        color,
                    );
                } else {
                    let text_width =
                        layer_text_size(&text, font_family, font_weight.unwrap_or(700), size).0;
                    let value_size = size * (inner * 1.8 / text_width.max(1.0)).min(1.0);
                    draw_text_centered(
                        pixmap,
                        &text,
                        *x,
                        *y,
                        value_size,
                        font_family,
                        font_weight.unwrap_or(700),
                        if is_charging { "#5EE3A8" } else { color },
                    );
                    if is_charging {
                        draw_battery_status_icon(
                            pixmap,
                            *x,
                            *y + size * 0.72,
                            (inner * 0.34).clamp(10.0, 22.0),
                            pct,
                            true,
                        );
                    }
                    let caption = label.trim();
                    if !caption.is_empty() {
                        let preferred = (inner * 0.33).clamp(8.0, 24.0);
                        let (width, _) = layer_text_size(
                            caption,
                            font_family,
                            font_weight.unwrap_or(600),
                            preferred,
                        );
                        let caption_size = preferred * (inner * 1.5 / width).min(1.0);
                        if caption_size >= 8.0 {
                            draw_text_centered(
                                pixmap,
                                caption,
                                *x,
                                *y - size * 0.68,
                                caption_size,
                                font_family,
                                font_weight.unwrap_or(600),
                                "#E4EBFA",
                            );
                        }
                    }
                }
            }
        }
        Layer::BarGauge {
            sensor_id,
            label,
            x,
            y,
            width,
            height,
            min_value,
            max_value,
            color,
            color_end,
            track_color,
            thermo_color,
            ..
        } => {
            let val = sensors.value_of(sensor_id).unwrap_or(0.0);
            let pct = ((val - min_value) / (max_value - min_value).max(0.001)).clamp(0.0, 1.0);
            let active_color = resolve_thermo_color(sensors, sensor_id, color, *thermo_color);
            let is_charging_bar = sensor_id.starts_with("battery.")
                && sensors
                    .get(sensor_id)
                    .and_then(|r| r.display_text.as_deref())
                    .is_some_and(|t| t.contains('⚡'));
            let charge_bar_hex = is_charging_bar.then(|| charging_pulse().1);
            let fill_color = charge_bar_hex.as_deref().unwrap_or(active_color);
            let fill_end = if is_charging_bar || *thermo_color || active_color == "#FF4D58" {
                None
            } else {
                color_end
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
            };

            draw_backdrop(pixmap);
            fill_rounded_rect(pixmap, *x, *y, *width, *height, *height * 0.5, track_color);
            if pct > 0.005 {
                fill_rounded_rect_gradient(
                    pixmap,
                    *x,
                    *y,
                    (*width * pct).max(*height * 0.6),
                    *height,
                    *height * 0.5,
                    fill_color,
                    fill_end,
                );
            }
            let caption = label.trim();
            if !caption.is_empty() {
                let caption_width = layer_text_size(caption, "segoe_ui", 600, 12.0).0;
                let size = 12.0 * (*width / (caption_width + 2.0)).min(1.0);
                draw_text_centered(
                    pixmap,
                    caption,
                    *x + *width * 0.5,
                    *y - 10.0,
                    size,
                    "segoe_ui",
                    600,
                    "#E4EBFA",
                );
            }
        }
        Layer::SensorValue {
            sensor_id,
            label,
            x,
            y,
            font_size,
            font_family,
            font_weight,
            color,
            color_end,
            label_color,
            show_unit,
            decimals,
            clock_show_seconds,
            quota_shape,
            show_percent,
            show_weekly_percent,
            weekly_percent_font_size,
            show_timer,
            paired_quota,
            concentric_quota,
            quota_outer_stroke,
            quota_inner_stroke,
            quota_inner_offset_y,
            quota_arc_gap,
            quota_radius,
            thermo_color,
            ..
        } => {
            let text = sensor_text(
                sensors,
                sensor_id,
                *decimals,
                *show_unit,
                *clock_show_seconds,
            );
            let dial = matches!(quota_shape, QuotaShape::Ring | QuotaShape::Horseshoe);
            let (tw, th) = layer_text_size(
                if dial { "100%" } else { &text },
                font_family,
                *font_weight,
                *font_size,
            );
            let is_ai = sensor_id.starts_with("ai.");
            let shape = if is_ai {
                *quota_shape
            } else {
                QuotaShape::Card
            };
            let label_size = (*font_size * 0.34).clamp(11.0, 26.0);
            let label_width = if !label.is_empty() {
                load_font(font_family, 400)
                    .map(|f| measure_text(label, &f, label_size).0)
                    .unwrap_or_default()
            } else {
                0.0
            };
            let card_w = tw.max(label_width) + 34.0;
            let card_h = th
                + if label.is_empty() {
                    22.0
                } else {
                    *font_size * 0.55 + 24.0
                };
            let direction = if is_ai { 1.0 } else { -1.0 };
            let center_y = *y
                + if label.is_empty() {
                    0.0
                } else {
                    8.0 * direction
                };
            // Timer widgets use the remaining percentage for the matching window.
            let fraction = if is_ai {
                let key = sensor_id.replace("reset", "pct");
                (sensors.value_of(&key).unwrap_or_default() / 100.0).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let automatic_stroke = (*font_size * 0.16).max(3.0);
            let stroke = quota_outer_stroke
                .unwrap_or(automatic_stroke)
                .clamp(1.0, 32.0);
            let radius = quota_dial_radius(*quota_radius, card_w, card_h, *font_size);
            let dial_font = if quota_radius.is_some() {
                font_size.min(radius / 1.75)
            } else {
                *font_size
            };
            let dial_label = if quota_radius.is_some() {
                (dial_font * 0.34).clamp(8.0, 26.0)
            } else {
                label_size
            };
            let weekly_percent = if is_ai && *show_weekly_percent {
                weekly_quota_percent(sensors, sensor_id)
            } else {
                None
            };
            if shape == QuotaShape::Horseshoe {
                let cy = if *paired_quota { *y } else { center_y };
                draw_backdrop(pixmap);
                if let Some(weekly_id) = sensor_id
                    .strip_suffix("short")
                    .filter(|_| *paired_quota)
                    .map(|prefix| format!("{prefix}weekly"))
                {
                    let weekly_geometry = weekly_horseshoe(
                        radius,
                        stroke,
                        *quota_inner_stroke,
                        automatic_stroke,
                        *quota_inner_offset_y,
                        *quota_arc_gap,
                        *concentric_quota,
                    );
                    let outer = horseshoe_extent(radius, stroke, dial_font);
                    let (inner_radius, inner_stroke, inner_offset) = fit_weekly_center(
                        weekly_geometry,
                        outer,
                        display_height
                            - 2.0 * backdrop_padding(layer, outer.0 * 2.0, display_height),
                    );
                    let weekly =
                        (sensors.value_of(&weekly_id).unwrap_or_default() / 100.0).clamp(0.0, 1.0);

                    draw_quota_arc(
                        pixmap,
                        *x,
                        cy + inner_offset,
                        inner_radius,
                        inner_stroke,
                        HORSESHOE_START,
                        HORSESHOE_SWEEP,
                        weekly,
                        color,
                    );
                }
                draw_quota_arc(
                    pixmap,
                    *x,
                    cy,
                    radius,
                    stroke,
                    HORSESHOE_START,
                    HORSESHOE_SWEEP,
                    fraction,
                    color,
                );
                let max_cap_w = ((radius - stroke * 1.8) * 1.18).max(14.0);
                let (cap_w, _) = layer_text_size(label, font_family, 600, dial_label);
                let fitted_dial_label = if cap_w > max_cap_w {
                    (dial_label * (max_cap_w / cap_w)).max(6.5)
                } else {
                    dial_label
                };
                draw_text_centered(
                    pixmap,
                    label,
                    *x,
                    cy - radius * 0.46,
                    fitted_dial_label,
                    font_family,
                    600,
                    label_color,
                );
                let main_size = dial_font * 0.9;
                let weekly_size = weekly_percent_font_size
                    .unwrap_or((dial_font * 0.52).clamp(8.0, 28.0))
                    .clamp(8.0, 64.0);
                let main_y = if weekly_percent.is_some() && *show_percent {
                    cy - main_size * 0.16
                } else {
                    cy
                };
                draw_quota_values(
                    pixmap,
                    sensors,
                    sensor_id,
                    &text,
                    *x,
                    main_y,
                    main_size,
                    font_family,
                    *font_weight,
                    color,
                    fraction,
                    *show_percent,
                    false,
                );
                let mut weekly_bottom = main_y + main_size * 0.45;
                if let Some(weekly_pct) = weekly_percent {
                    let weekly_y = if *show_percent {
                        main_y + main_size * 0.52 + weekly_size * 0.34
                    } else {
                        cy
                    };
                    let weekly_text = format!("{weekly_pct:.0}%");
                    draw_text_centered(
                        pixmap,
                        &weekly_text,
                        *x,
                        weekly_y,
                        weekly_size,
                        font_family,
                        600,
                        color,
                    );
                    weekly_bottom = weekly_y + weekly_size * 0.55;
                }
                if *show_timer {
                    let timer = text
                        .split_once(" · ")
                        .map(|(_, time)| time)
                        .or_else(|| sensor_id.ends_with("reset").then_some(text.as_str()));
                    if let Some(timer) = timer {
                        let timer_size = dial_font * 0.52;
                        let timer_y = if weekly_percent.is_some() {
                            (cy + radius * 0.54).max(weekly_bottom + timer_size * 0.48)
                        } else {
                            cy + radius * 0.44
                        };
                        draw_text_centered(
                            pixmap,
                            timer,
                            *x,
                            timer_y,
                            timer_size,
                            font_family,
                            600,
                            label_color,
                        );
                    }
                }
                return;
            }
            match shape {
                QuotaShape::Ring => {
                    let r = radius;
                    draw_backdrop(pixmap);
                    draw_quota_arc(
                        pixmap, *x, center_y, r, stroke, -90.0, 360.0, fraction, color,
                    );
                }
                QuotaShape::Card | QuotaShape::Bar => {
                    let bar = shape == QuotaShape::Bar;
                    let w = if bar {
                        card_w.max(*font_size * 4.5)
                    } else {
                        card_w
                    };
                    let h = card_h + if bar { stroke + 10.0 } else { 0.0 };
                    let left = *x - w * 0.5;
                    let top = center_y - card_h * 0.5;
                    draw_backdrop(pixmap);
                    if bar {
                        let y_bar = top + h - stroke - 10.0;
                        let width = w - 24.0;
                        fill_rounded_rect(
                            pixmap,
                            left + 12.0,
                            y_bar,
                            width,
                            stroke,
                            stroke / 2.0,
                            "#FFFFFF38",
                        );
                        if fraction > 0.0 {
                            fill_rounded_rect(
                                pixmap,
                                left + 12.0,
                                y_bar,
                                width * fraction,
                                stroke,
                                stroke / 2.0,
                                color,
                            );
                        }
                    }
                }
                QuotaShape::Text => {
                    draw_backdrop(pixmap);
                }
                QuotaShape::Horseshoe => {}
            }

            let weekly_size = weekly_percent_font_size
                .unwrap_or((*font_size * 0.52).clamp(8.0, 28.0))
                .clamp(8.0, 64.0);
            let mut extra_label_y: Option<f32> = None;
            if shape == QuotaShape::Ring {
                let ring_weekly_size = weekly_percent_font_size
                    .unwrap_or((dial_font * 0.52).clamp(8.0, 28.0))
                    .clamp(8.0, 64.0);
                let main_y = if weekly_percent.is_some() && *show_percent {
                    center_y - dial_font * 0.14
                } else {
                    center_y
                };
                draw_quota_values(
                    pixmap,
                    sensors,
                    sensor_id,
                    &text,
                    *x,
                    main_y,
                    dial_font,
                    font_family,
                    *font_weight,
                    color,
                    fraction,
                    *show_percent,
                    *show_timer,
                );
                if let Some(weekly_pct) = weekly_percent {
                    let weekly_y = if *show_percent {
                        main_y + dial_font * 0.52 + ring_weekly_size * 0.34
                    } else {
                        center_y
                    };
                    let weekly_text = format!("{weekly_pct:.0}%");
                    draw_text_centered(
                        pixmap,
                        &weekly_text,
                        *x,
                        weekly_y,
                        ring_weekly_size,
                        font_family,
                        600,
                        color,
                    );
                    extra_label_y = Some(
                        (center_y + dial_font * 0.83)
                            .max(weekly_y + ring_weekly_size * 0.58 + label_size * 0.45),
                    );
                }
            } else {
                let faded = (sensor_id == CLOCK_SENSOR_ID).then(|| {
                    let elapsed = SystemTime::now()
                        .duration_since(UNIX_EPOCH)
                        .unwrap_or_default();
                    (':', clock_colon_opacity(elapsed))
                });
                let active_color = resolve_thermo_color(sensors, sensor_id, color, *thermo_color);
                let is_battery = sensor_id.starts_with("battery.");
                let is_charging = is_battery && text.contains('⚡');
                let clean_text = if is_charging {
                    text.replace('⚡', "").trim().to_string()
                } else {
                    text.clone()
                };
                let weather_icon_code = (sensor_id == "weather.temp")
                    .then_some(sensors.weather_code)
                    .flatten();
                let hw_kind = widget_icon_kind(sensors, sensor_id);
                let text_x = if let Some(code) = weather_icon_code {
                    let icon_size = (*font_size * 0.95).clamp(16.0, 64.0);
                    let gap = (icon_size * 0.25).clamp(4.0, 14.0);
                    let total_w = icon_size + gap + tw;
                    let icon_cx = *x - total_w * 0.5 + icon_size * 0.5;
                    let elapsed = anim_seconds();
                    draw_animated_weather_icon(pixmap, icon_cx, *y, icon_size, code, elapsed);
                    *x + total_w * 0.5 - tw * 0.5
                } else if is_battery || hw_kind != "device" {
                    let kind = hw_kind;
                    let icon_size = (*font_size * 0.92).clamp(16.0, 48.0);
                    let gap = (icon_size * 0.28).clamp(4.0, 12.0);
                    let pct = (sensors.value_of(sensor_id).unwrap_or(0.0) / 100.0).clamp(0.0, 1.0);
                    let tint = if is_battery {
                        if is_charging || pct > 0.20 {
                            "#5EE3A8"
                        } else {
                            "#FF4D58"
                        }
                    } else {
                        active_color
                    };
                    if kind != "device" {
                        let bolt_w = if is_charging { icon_size * 0.6 } else { 0.0 };
                        let total_w = icon_size + bolt_w + gap + tw;
                        let start_x = *x - total_w * 0.5;
                        draw_device_kind_icon(
                            pixmap,
                            start_x + icon_size * 0.5,
                            *y,
                            icon_size,
                            kind,
                            tint,
                        );
                        if is_charging {
                            draw_battery_status_icon(
                                pixmap,
                                start_x + icon_size + bolt_w * 0.5,
                                *y,
                                icon_size * 0.78,
                                pct,
                                true,
                            );
                        }
                        *x + total_w * 0.5 - tw * 0.5
                    } else {
                        let total_w = icon_size + gap + tw;
                        let icon_cx = *x - total_w * 0.5 + icon_size * 0.5;
                        draw_battery_status_icon(pixmap, icon_cx, *y, icon_size, pct, is_charging);
                        *x + total_w * 0.5 - tw * 0.5
                    }
                } else {
                    *x
                };
                // In digits-only mode (no ring/bar), only the digits pulse when charging
                let charge_text_hex = is_charging.then(|| charging_pulse().1);
                let text_end = if is_charging || *thermo_color || active_color == "#FF4D58" {
                    None
                } else {
                    color_end
                        .as_deref()
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                };
                draw_text_centered_styled(
                    pixmap,
                    &clean_text,
                    text_x,
                    *y,
                    *font_size,
                    font_family,
                    *font_weight,
                    charge_text_hex.as_deref().unwrap_or(active_color),
                    text_end,
                    faded,
                );
                if let Some(weekly_pct) = weekly_percent {
                    let weekly_y = *y + *font_size * 0.52 + weekly_size * 0.34;
                    let weekly_text = format!("{weekly_pct:.0}%");
                    draw_text_centered(
                        pixmap,
                        &weekly_text,
                        *x,
                        weekly_y,
                        weekly_size,
                        font_family,
                        600,
                        color,
                    );
                    extra_label_y = Some(weekly_y + weekly_size * 0.58 + label_size * 0.42);
                }
            }
            if !label.is_empty() {
                draw_text_centered(
                    pixmap,
                    label,
                    *x,
                    extra_label_y.unwrap_or_else(|| {
                        if shape == QuotaShape::Ring {
                            center_y + dial_font * 0.83
                        } else {
                            *y + *font_size * 0.62 * direction
                        }
                    }),
                    label_size,
                    font_family,
                    400,
                    label_color,
                );
            }
        }
        Layer::Music { .. } => {
            if let Some(playback) = &sensors.music {
                draw_music(pixmap, layer, playback, draw_backdrop);
            }
        }
        Layer::Text {
            content,
            x,
            y,
            font_size,
            font_family,
            font_weight,
            color,
            color_end,
            ..
        } => {
            draw_backdrop(pixmap);
            draw_text_centered_styled(
                pixmap,
                content,
                *x,
                *y,
                *font_size,
                font_family,
                *font_weight,
                color,
                color_end.as_deref(),
                None,
            );
        }
        Layer::Sparkline {
            sensor_id,
            label,
            x,
            y,
            width,
            height,
            color,
            color_end,
            fill_opacity,
            show_value,
            thermo_color,
            font_family,
            font_weight,
            font_size,
            ..
        } => {
            draw_backdrop(pixmap);
            let active_color = resolve_thermo_color(sensors, sensor_id, color, *thermo_color);
            let samples = sensors
                .history
                .get(sensor_id)
                .filter(|v| v.len() >= 2)
                .cloned()
                .unwrap_or_else(|| {
                    let cur = sensors.value_of(sensor_id).unwrap_or(40.0);
                    vec![cur, cur]
                });
            let min_v = samples
                .iter()
                .copied()
                .fold(f32::INFINITY, f32::min)
                .min(0.0);
            let max_v = samples
                .iter()
                .copied()
                .fold(f32::NEG_INFINITY, f32::max)
                .max(min_v + 10.0);
            let header_h = if *show_value || !label.trim().is_empty() {
                (*font_size * 1.15).clamp(14.0, *height * 0.42)
            } else {
                0.0
            };
            let gx = *x + 6.0;
            let gy = *y + header_h + 4.0;
            let gw = (*width - 12.0).max(12.0);
            let gh = (*height - header_h - 10.0).max(10.0);

            fill_rounded_rect(pixmap, gx, gy + gh - 1.0, gw, 1.5, 0.75, "#FFFFFF24");

            let count = samples.len().max(2);
            let mut line_pb = PathBuilder::new();
            let mut fill_pb = PathBuilder::new();
            for (idx, &val) in samples.iter().enumerate() {
                let px = gx + (idx as f32 / (count - 1) as f32) * gw;
                let norm = ((val - min_v) / (max_v - min_v).max(0.001)).clamp(0.0, 1.0);
                let py = gy + gh - norm * gh;
                if idx == 0 {
                    line_pb.move_to(px, py);
                    fill_pb.move_to(px, gy + gh);
                    fill_pb.line_to(px, py);
                } else {
                    line_pb.line_to(px, py);
                    fill_pb.line_to(px, py);
                }
            }
            fill_pb.line_to(gx + gw, gy + gh);
            fill_pb.close();

            if *fill_opacity > 0 {
                if let Some(fill_path) = fill_pb.finish() {
                    let [r, g, b, _] = parse_hex_color(active_color);
                    let mut paint = Paint::default();
                    paint.set_color(Color::from_rgba8(
                        r,
                        g,
                        b,
                        ((*fill_opacity).min(100) as f32 * 2.55) as u8,
                    ));
                    paint.anti_alias = true;
                    pixmap.fill_path(
                        &fill_path,
                        &paint,
                        FillRule::Winding,
                        Transform::identity(),
                        None,
                    );
                }
            }

            if let Some(line_path) = line_pb.finish() {
                let spark_end = if *thermo_color || active_color == "#FF4D58" {
                    None
                } else {
                    color_end
                        .as_deref()
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                };
                let paint =
                    paint_gradient_or_hex(active_color, spark_end, gx, gy + gh, gx + gw, gy);
                let stroke = Stroke {
                    width: 2.5,
                    line_cap: LineCap::Round,
                    line_join: tiny_skia::LineJoin::Round,
                    ..Stroke::default()
                };
                pixmap.stroke_path(&line_path, &paint, &stroke, Transform::identity(), None);
            }

            if header_h > 0.0 {
                let title = label.trim();
                let value_txt = if *show_value {
                    sensor_text(sensors, sensor_id, 0, true, false)
                } else {
                    String::new()
                };
                let combined = match (title.is_empty(), value_txt.is_empty()) {
                    (true, true) => String::new(),
                    (true, false) => value_txt,
                    (false, true) => title.to_string(),
                    (false, false) => format!("{title}  {value_txt}"),
                };
                if !combined.is_empty() {
                    draw_text_centered(
                        pixmap,
                        &combined,
                        *x + *width * 0.5,
                        *y + header_h * 0.55,
                        (*font_size).clamp(10.0, 28.0),
                        font_family,
                        *font_weight,
                        active_color,
                    );
                }
            }
        }
        Layer::AudioVisualizer {
            style,
            bars,
            x,
            y,
            width,
            height,
            color,
            secondary_color,
            sensitivity,
            ..
        } => {
            draw_backdrop(pixmap);
            let bar_count = (*bars as usize).clamp(6, 16);
            let sens = (*sensitivity).clamp(0.3, 2.5);
            let [r1, g1, b1, _] = parse_hex_color(color);
            let [r2, g2, b2, _] = parse_hex_color(secondary_color.as_deref().unwrap_or(color));

            match style {
                AudioVisStyle::Bars | AudioVisStyle::Mirror => {
                    let gap = 4.0f32;
                    let total_gap = gap * (bar_count.saturating_sub(1) as f32);
                    let bw = ((*width - total_gap) / bar_count as f32).max(3.0);
                    for i in 0..bar_count {
                        let t = if bar_count > 1 {
                            i as f32 / (bar_count - 1) as f32
                        } else {
                            0.0
                        };
                        let level = (sensors.audio_bands[i % 16] * sens).clamp(0.06, 1.0);
                        let bh = (*height * level).max(4.0);
                        let bx = *x + i as f32 * (bw + gap);
                        let by = match style {
                            AudioVisStyle::Mirror => *y + (*height - bh) * 0.5,
                            _ => *y + *height - bh,
                        };
                        let hex = format!(
                            "#{:02X}{:02X}{:02X}",
                            (r1 as f32 + (r2 as f32 - r1 as f32) * t) as u8,
                            (g1 as f32 + (g2 as f32 - g1 as f32) * t) as u8,
                            (b1 as f32 + (b2 as f32 - b1 as f32) * t) as u8
                        );
                        fill_rounded_rect(pixmap, bx, by, bw, bh, bw * 0.45, &hex);
                    }
                }
                AudioVisStyle::Ring => {
                    let radius = (width.min(*height) * 0.34).max(16.0);
                    let max_len = (width.min(*height) * 0.16).max(6.0);
                    for i in 0..bar_count {
                        let angle = (i as f32 / bar_count as f32) * std::f32::consts::TAU
                            - std::f32::consts::FRAC_PI_2;
                        let level = (sensors.audio_bands[i % 16] * sens).clamp(0.08, 1.0);
                        let len = max_len * level;
                        let x1 = *x + angle.cos() * radius;
                        let y1 = *y + angle.sin() * radius;
                        let x2 = *x + angle.cos() * (radius + len);
                        let y2 = *y + angle.sin() * (radius + len);
                        let mut pb = PathBuilder::new();
                        pb.move_to(x1, y1);
                        pb.line_to(x2, y2);
                        if let Some(path) = pb.finish() {
                            let t = i as f32 / bar_count as f32;
                            let mut paint = Paint::default();
                            paint.set_color(Color::from_rgba8(
                                (r1 as f32 + (r2 as f32 - r1 as f32) * t) as u8,
                                (g1 as f32 + (g2 as f32 - g1 as f32) * t) as u8,
                                (b1 as f32 + (b2 as f32 - b1 as f32) * t) as u8,
                                255,
                            ));
                            paint.anti_alias = true;
                            let stroke = Stroke {
                                width: 4.0,
                                line_cap: LineCap::Round,
                                ..Stroke::default()
                            };
                            pixmap.stroke_path(&path, &paint, &stroke, Transform::identity(), None);
                        }
                    }
                }
            }
        }
        Layer::AnalogClock {
            x,
            y,
            radius,
            color,
            color_end,
            accent_color,
            show_seconds,
            show_ticks,
            show_digital,
            ..
        } => {
            draw_backdrop(pixmap);
            let r = (*radius).max(20.0);
            let accent = accent_color.as_deref().unwrap_or("#7AD3FF");
            let clock_end = color_end
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty());

            draw_arc_gradient(
                pixmap,
                *x,
                *y,
                r - 2.0,
                2.5,
                0.0,
                360.0,
                if clock_end.is_some() {
                    color
                } else {
                    "#FFFFFF38"
                },
                clock_end,
            );

            if *show_ticks {
                for i in 0..12 {
                    let angle =
                        (i as f32 / 12.0) * std::f32::consts::TAU - std::f32::consts::FRAC_PI_2;
                    let major = i % 3 == 0;
                    let inner = r - if major { r * 0.18 } else { r * 0.11 };
                    let outer = r - 5.0;
                    let mut pb = PathBuilder::new();
                    pb.move_to(*x + angle.cos() * inner, *y + angle.sin() * inner);
                    pb.line_to(*x + angle.cos() * outer, *y + angle.sin() * outer);
                    if let Some(path) = pb.finish() {
                        let paint = paint_from_hex(if major { color } else { "#FFFFFF66" });
                        let stroke = Stroke {
                            width: if major { 2.5 } else { 1.5 },
                            line_cap: LineCap::Round,
                            ..Stroke::default()
                        };
                        pixmap.stroke_path(&path, &paint, &stroke, Transform::identity(), None);
                    }
                }
            }

            let total_secs = sensors.value_of(CLOCK_SENSOR_ID).unwrap_or(0.0) as u32;
            let secs = (total_secs % 60) as f32;
            let mins = ((total_secs / 60) % 60) as f32 + secs / 60.0;
            let hours = ((total_secs / 3600) % 12) as f32 + mins / 60.0;

            let draw_hand =
                |pixmap: &mut Pixmap, angle_frac: f32, len: f32, width: f32, hex: &str| {
                    let a = angle_frac * std::f32::consts::TAU - std::f32::consts::FRAC_PI_2;
                    let mut pb = PathBuilder::new();
                    pb.move_to(*x, *y);
                    pb.line_to(*x + a.cos() * len, *y + a.sin() * len);
                    if let Some(path) = pb.finish() {
                        let paint = paint_from_hex(hex);
                        let stroke = Stroke {
                            width,
                            line_cap: LineCap::Round,
                            ..Stroke::default()
                        };
                        pixmap.stroke_path(&path, &paint, &stroke, Transform::identity(), None);
                    }
                };

            draw_hand(
                pixmap,
                hours / 12.0,
                r * 0.52,
                (r * 0.065).clamp(2.5, 6.0),
                color,
            );
            draw_hand(
                pixmap,
                mins / 60.0,
                r * 0.74,
                (r * 0.045).clamp(2.0, 4.5),
                color,
            );
            if *show_seconds {
                draw_hand(pixmap, secs / 60.0, r * 0.80, 1.8, accent);
            }
            if *show_digital {
                let dig = format!(
                    "{:02}:{:02}",
                    (total_secs / 3600) % 24,
                    (total_secs / 60) % 60
                );
                let dig_size = (r * 0.30).clamp(9.0, 18.0);
                draw_text_centered_styled(
                    pixmap,
                    &dig,
                    *x,
                    *y + r * 0.44,
                    dig_size,
                    "segoe_ui",
                    700,
                    if clock_end.is_some() { color } else { accent },
                    clock_end,
                    None,
                );
            }
            if let Some(dot) = PathBuilder::from_circle(*x, *y, (r * 0.065).clamp(2.5, 6.0)) {
                let paint = paint_from_hex(accent);
                pixmap.fill_path(&dot, &paint, FillRule::Winding, Transform::identity(), None);
            }
        }
    }
}

fn widget_icon_kind(sensors: &SensorSnapshot, sensor_id: &str) -> &'static str {
    if sensor_id.starts_with("battery.") {
        return battery_device_kind(sensors, sensor_id);
    }
    if sensor_id.starts_with("cpu.") {
        return "cpu";
    }
    if sensor_id.starts_with("gpu.") {
        return "gpu";
    }
    if sensor_id.starts_with("ram.") {
        return "ram";
    }
    if sensor_id.starts_with("disk.") {
        return "disk";
    }
    if sensor_id == "net.down" {
        return "net_down";
    }
    if sensor_id == "net.up" {
        return "net_up";
    }
    "device"
}

fn battery_device_kind(sensors: &SensorSnapshot, sensor_id: &str) -> &'static str {
    if let Some(reading) = sensors.get(sensor_id) {
        if reading.name.starts_with('🖱') {
            return "mouse";
        }
        if reading.name.starts_with('⌨') {
            return "keyboard";
        }
        if reading.name.starts_with('🎧') {
            return "headset";
        }
        if reading.name.starts_with('🎮') {
            return "gamepad";
        }
        let kind = crate::sensors::battery::classify_device_kind(0, 0, &reading.name);
        if kind != "device" {
            return kind;
        }
    }
    if sensor_id.contains("gamepad") {
        "gamepad"
    } else if sensor_id.contains("3837_6045") || sensor_id.contains("3837_601") {
        "headset"
    } else if sensor_id.contains("41e4_2001") || sensor_id.contains("3837_3033") {
        "keyboard"
    } else if sensor_id.contains("3837_101") || sensor_id.contains("3837_102") {
        "mouse"
    } else {
        "device"
    }
}

fn draw_device_kind_icon(pixmap: &mut Pixmap, cx: f32, cy: f32, size: f32, kind: &str, hex: &str) {
    let paint = paint_from_hex(hex);
    let sw = (size * 0.095).clamp(1.4, 3.2);
    let stroke = Stroke {
        width: sw,
        line_cap: LineCap::Round,
        line_join: tiny_skia::LineJoin::Round,
        ..Stroke::default()
    };

    match kind {
        "mouse" => {
            // Vertical capsule mouse silhouette + scroll wheel
            let mw = size * 0.58;
            let mh = size * 0.88;
            let mx = cx - mw * 0.5;
            let my = cy - mh * 0.5;
            if let Some(body) = rounded_rect_path(mx, my, mw, mh, mw * 0.48) {
                pixmap.stroke_path(&body, &paint, &stroke, Transform::identity(), None);
            }
            // Scroll wheel pill at top center
            fill_rounded_rect(
                pixmap,
                cx - sw * 0.55,
                my + mh * 0.17,
                sw * 1.1,
                mh * 0.22,
                sw * 0.55,
                hex,
            );
        }
        "keyboard" => {
            // Wide keyboard body + 2 rows of keys + spacebar
            let kw = size * 0.98;
            let kh = size * 0.62;
            let kx = cx - kw * 0.5;
            let ky = cy - kh * 0.5;
            if let Some(body) = rounded_rect_path(kx, ky, kw, kh, kh * 0.18) {
                pixmap.stroke_path(&body, &paint, &stroke, Transform::identity(), None);
            }
            let key_w = (kw * 0.12).max(2.0);
            let key_h = (kh * 0.16).max(2.0);
            let pad_x = kw * 0.14;
            let step_x = (kw - pad_x * 2.0 - key_w) / 3.0;
            for row in 0..2 {
                let ry = ky + kh * (0.20 + row as f32 * 0.24);
                for col in 0..4 {
                    fill_rounded_rect(
                        pixmap,
                        kx + pad_x + col as f32 * step_x,
                        ry,
                        key_w,
                        key_h,
                        1.0,
                        hex,
                    );
                }
            }
            // Spacebar
            fill_rounded_rect(
                pixmap,
                cx - kw * 0.26,
                ky + kh * 0.69,
                kw * 0.52,
                key_h,
                1.0,
                hex,
            );
        }
        "headset" => {
            // Semicircle headband arc + two earcup pills
            let r = size * 0.36;
            let arc_cy = cy + size * 0.04;
            let mut pb = PathBuilder::new();
            let steps = 20;
            for i in 0..=steps {
                let a = std::f32::consts::PI + (i as f32 / steps as f32) * std::f32::consts::PI;
                let px = cx + a.cos() * r;
                let py = arc_cy + a.sin() * r;
                if i == 0 {
                    pb.move_to(px, py);
                } else {
                    pb.line_to(px, py);
                }
            }
            if let Some(arc) = pb.finish() {
                pixmap.stroke_path(&arc, &paint, &stroke, Transform::identity(), None);
            }
            let cup_w = (size * 0.22).max(3.0);
            let cup_h = (size * 0.38).max(5.0);
            fill_rounded_rect(
                pixmap,
                cx - r - cup_w * 0.38,
                arc_cy - cup_h * 0.18,
                cup_w,
                cup_h,
                cup_w * 0.45,
                hex,
            );
            fill_rounded_rect(
                pixmap,
                cx + r - cup_w * 0.62,
                arc_cy - cup_h * 0.18,
                cup_w,
                cup_h,
                cup_w * 0.45,
                hex,
            );
        }
        "gamepad" => {
            // Gamepad outline + D-pad + 2 action buttons
            let gw = size * 0.96;
            let gh = size * 0.58;
            let gx = cx - gw * 0.5;
            let gy = cy - gh * 0.5;
            if let Some(body) = rounded_rect_path(gx, gy, gw, gh, gh * 0.46) {
                pixmap.stroke_path(&body, &paint, &stroke, Transform::identity(), None);
            }
            // Left D-pad cross
            let dcx = gx + gw * 0.28;
            let dcy = cy;
            let arm = (size * 0.11).max(2.0);
            let thick = (sw * 0.9).max(1.5);
            fill_rounded_rect(
                pixmap,
                dcx - arm,
                dcy - thick * 0.5,
                arm * 2.0,
                thick,
                1.0,
                hex,
            );
            fill_rounded_rect(
                pixmap,
                dcx - thick * 0.5,
                dcy - arm,
                thick,
                arm * 2.0,
                1.0,
                hex,
            );
            // Right two action dots
            let dot_r = (size * 0.065).max(1.5);
            for (dx, dy) in [(0.68, -0.10), (0.78, 0.10)] {
                if let Some(dot) = PathBuilder::from_circle(gx + gw * dx, cy + gh * dy, dot_r) {
                    pixmap.fill_path(&dot, &paint, FillRule::Winding, Transform::identity(), None);
                }
            }
        }
        "cpu" => {
            // Microchip square + inner die + 3 pins on each side
            let die = size * 0.58;
            let dx = cx - die * 0.5;
            let dy = cy - die * 0.5;
            if let Some(body) = rounded_rect_path(dx, dy, die, die, die * 0.16) {
                pixmap.stroke_path(&body, &paint, &stroke, Transform::identity(), None);
            }
            let core = die * 0.44;
            fill_rounded_rect(
                pixmap,
                cx - core * 0.5,
                cy - core * 0.5,
                core,
                core,
                core * 0.2,
                hex,
            );
            let pin_len = size * 0.14;
            for i in -1..=1 {
                let off = i as f32 * (die * 0.28);
                let mut pb = PathBuilder::new();
                // Top & bottom pins
                pb.move_to(cx + off, dy - pin_len);
                pb.line_to(cx + off, dy);
                pb.move_to(cx + off, dy + die);
                pb.line_to(cx + off, dy + die + pin_len);
                // Left & right pins
                pb.move_to(dx - pin_len, cy + off);
                pb.line_to(dx, cy + off);
                pb.move_to(dx + die, cy + off);
                pb.line_to(dx + die + pin_len, cy + off);
                if let Some(path) = pb.finish() {
                    pixmap.stroke_path(&path, &paint, &stroke, Transform::identity(), None);
                }
            }
        }
        "gpu" => {
            // Graphics card shroud + dual fan rings + PCIe edge tab
            let gw = size * 0.96;
            let gh = size * 0.54;
            let gx = cx - gw * 0.5;
            let gy = cy - gh * 0.54;
            if let Some(body) = rounded_rect_path(gx, gy, gw, gh, gh * 0.18) {
                pixmap.stroke_path(&body, &paint, &stroke, Transform::identity(), None);
            }
            let fan_r = gh * 0.28;
            for fx in [cx - gw * 0.21, cx + gw * 0.21] {
                if let Some(ring) = PathBuilder::from_circle(fx, gy + gh * 0.5, fan_r) {
                    pixmap.stroke_path(&ring, &paint, &stroke, Transform::identity(), None);
                }
                if let Some(hub) =
                    PathBuilder::from_circle(fx, gy + gh * 0.5, (fan_r * 0.35).max(1.2))
                {
                    pixmap.fill_path(&hub, &paint, FillRule::Winding, Transform::identity(), None);
                }
            }
            // Bottom PCIe connector bar
            fill_rounded_rect(
                pixmap,
                gx + gw * 0.16,
                gy + gh + sw * 0.5,
                gw * 0.52,
                (sw * 1.1).max(1.8),
                1.0,
                hex,
            );
        }
        "ram" => {
            // Memory DIMM stick + 3 chips + bottom contacts
            let rw = size * 0.94;
            let rh = size * 0.48;
            let rx = cx - rw * 0.5;
            let ry = cy - rh * 0.5;
            if let Some(body) = rounded_rect_path(rx, ry, rw, rh, rh * 0.16) {
                pixmap.stroke_path(&body, &paint, &stroke, Transform::identity(), None);
            }
            let chip_w = rw * 0.16;
            let chip_h = rh * 0.52;
            for i in -1..=1 {
                fill_rounded_rect(
                    pixmap,
                    cx + i as f32 * (rw * 0.26) - chip_w * 0.5,
                    cy - chip_h * 0.5,
                    chip_w,
                    chip_h,
                    1.0,
                    hex,
                );
            }
        }
        "disk" => {
            // Rounded drive chassis + status LED dot + slot line
            let dw = size * 0.72;
            let dh = size * 0.84;
            let dx = cx - dw * 0.5;
            let dy = cy - dh * 0.5;
            if let Some(body) = rounded_rect_path(dx, dy, dw, dh, dw * 0.18) {
                pixmap.stroke_path(&body, &paint, &stroke, Transform::identity(), None);
            }
            if let Some(platter) = PathBuilder::from_circle(cx, dy + dh * 0.42, dw * 0.24) {
                pixmap.stroke_path(&platter, &paint, &stroke, Transform::identity(), None);
            }
            fill_rounded_rect(
                pixmap,
                dx + dw * 0.22,
                dy + dh * 0.76,
                dw * 0.56,
                (sw * 0.9).max(1.5),
                1.0,
                hex,
            );
        }
        "net_down" | "net_up" => {
            // Crisp vertical arrow (down or up)
            let dir = if kind == "net_down" { 1.0 } else { -1.0 };
            let h = size * 0.36;
            let w = size * 0.28;
            let mut pb = PathBuilder::new();
            pb.move_to(cx, cy - h * dir);
            pb.line_to(cx, cy + h * dir);
            pb.move_to(cx - w, cy + (h * 0.22) * dir);
            pb.line_to(cx, cy + h * dir);
            pb.line_to(cx + w, cy + (h * 0.22) * dir);
            if let Some(path) = pb.finish() {
                pixmap.stroke_path(&path, &paint, &stroke, Transform::identity(), None);
            }
        }
        _ => {}
    }
}

fn draw_battery_status_icon(
    pixmap: &mut Pixmap,
    cx: f32,
    cy: f32,
    size: f32,
    _pct: f32,
    charging: bool,
) {
    if !charging {
        return;
    }
    // Crisp yellow lightning bolt icon when charging
    let h = size * 0.95;
    let w = size * 0.62;
    let mut pb = PathBuilder::new();
    pb.move_to(cx + w * 0.12, cy - h * 0.5);
    pb.line_to(cx - w * 0.42, cy + h * 0.06);
    pb.line_to(cx - w * 0.02, cy + h * 0.06);
    pb.line_to(cx - w * 0.14, cy + h * 0.5);
    pb.line_to(cx + w * 0.42, cy - h * 0.06);
    pb.line_to(cx + w * 0.02, cy - h * 0.06);
    pb.close();
    if let Some(path) = pb.finish() {
        let paint = paint_from_hex("#FACC15");
        pixmap.fill_path(
            &path,
            &paint,
            FillRule::Winding,
            Transform::identity(),
            None,
        );
    }
}

fn draw_animated_weather_icon(pixmap: &mut Pixmap, cx: f32, cy: f32, size: f32, code: i32, t: f32) {
    let r = size * 0.42;
    let draw_circle = |pixmap: &mut Pixmap, x: f32, y: f32, rad: f32, hex: &str| {
        if let Some(p) = PathBuilder::from_circle(x, y, rad.max(1.0)) {
            let paint = paint_from_hex(hex);
            pixmap.fill_path(&p, &paint, FillRule::Winding, Transform::identity(), None);
        }
    };
    let draw_cloud = |pixmap: &mut Pixmap, ox: f32, oy: f32, scale: f32, hex: &str| {
        let cr = r * scale;
        draw_circle(pixmap, ox - cr * 0.52, oy + cr * 0.12, cr * 0.46, hex);
        draw_circle(pixmap, ox, oy - cr * 0.12, cr * 0.56, hex);
        draw_circle(pixmap, ox + cr * 0.56, oy + cr * 0.14, cr * 0.42, hex);
        fill_rounded_rect(
            pixmap,
            ox - cr * 0.92,
            oy + cr * 0.05,
            cr * 1.88,
            cr * 0.52,
            cr * 0.26,
            hex,
        );
    };
    let draw_sun = |pixmap: &mut Pixmap, sx: f32, sy: f32, sr: f32, phase: f32| {
        draw_circle(pixmap, sx, sy, sr * 0.56, "#FFD166");
        let paint = paint_from_hex("#FFB703");
        let stroke = Stroke {
            width: (sr * 0.16).clamp(1.5, 4.0),
            line_cap: LineCap::Round,
            ..Stroke::default()
        };
        for i in 0..8 {
            let a = phase * 0.7 + (i as f32 / 8.0) * std::f32::consts::TAU;
            let mut pb = PathBuilder::new();
            pb.move_to(sx + a.cos() * (sr * 0.76), sy + a.sin() * (sr * 0.76));
            pb.line_to(sx + a.cos() * (sr * 1.05), sy + a.sin() * (sr * 1.05));
            if let Some(path) = pb.finish() {
                pixmap.stroke_path(&path, &paint, &stroke, Transform::identity(), None);
            }
        }
    };

    let sway = (t * 1.8).sin() * (size * 0.04);
    match code {
        // Clear sky: rotating golden sun
        0 => draw_sun(pixmap, cx, cy, r, t),
        // Partly cloudy: rotating sun + drifting cloud
        1 | 2 => {
            draw_sun(pixmap, cx - r * 0.35, cy - r * 0.3, r * 0.72, t);
            draw_cloud(pixmap, cx + r * 0.12 + sway, cy + r * 0.2, 0.85, "#E2E8F0");
        }
        // Overcast / Fog: layered swaying clouds
        3 | 45 | 48 => {
            draw_cloud(
                pixmap,
                cx - r * 0.18 - sway * 0.7,
                cy - r * 0.12,
                0.78,
                "#94A3B8",
            );
            draw_cloud(pixmap, cx + r * 0.1 + sway, cy + r * 0.14, 0.92, "#CBD5E1");
        }
        // Rain / Showers: cloud + animated falling cyan drops
        51..=67 | 80..=82 => {
            draw_cloud(pixmap, cx + sway * 0.5, cy - r * 0.18, 0.86, "#CBD5E1");
            let paint = paint_from_hex("#38BDF8");
            let stroke = Stroke {
                width: (size * 0.065).clamp(1.5, 3.5),
                line_cap: LineCap::Round,
                ..Stroke::default()
            };
            for i in 0..3 {
                let fall = ((t * 2.2 + i as f32 * 0.33) % 1.0) * (r * 0.65);
                let dx = cx + (i as f32 - 1.0) * (r * 0.48);
                let dy = cy + r * 0.25 + fall;
                let mut pb = PathBuilder::new();
                pb.move_to(dx, dy);
                pb.line_to(dx - r * 0.1, dy + r * 0.22);
                if let Some(path) = pb.finish() {
                    pixmap.stroke_path(&path, &paint, &stroke, Transform::identity(), None);
                }
            }
        }
        // Snow: cloud + animated falling snowflakes
        71..=77 | 85 | 86 => {
            draw_cloud(pixmap, cx + sway * 0.5, cy - r * 0.18, 0.86, "#E2E8F0");
            for i in 0..3 {
                let fall = ((t * 1.4 + i as f32 * 0.34) % 1.0) * (r * 0.68);
                let drift = (t * 3.0 + i as f32 * 2.1).sin() * (r * 0.14);
                let dx = cx + (i as f32 - 1.0) * (r * 0.5) + drift;
                let dy = cy + r * 0.26 + fall;
                draw_circle(pixmap, dx, dy, (size * 0.065).clamp(1.5, 3.5), "#F8FAFC");
            }
        }
        // Thunderstorm: dark cloud + pulsing lightning bolt
        95..=99 => {
            draw_cloud(pixmap, cx + sway * 0.4, cy - r * 0.2, 0.88, "#94A3B8");
            if (t * 4.0).sin() > -0.25 {
                let mut pb = PathBuilder::new();
                pb.move_to(cx + r * 0.08, cy + r * 0.12);
                pb.line_to(cx - r * 0.22, cy + r * 0.55);
                pb.line_to(cx + r * 0.04, cy + r * 0.55);
                pb.line_to(cx - r * 0.16, cy + r * 0.98);
                if let Some(path) = pb.finish() {
                    let paint = paint_from_hex("#FACC15");
                    let stroke = Stroke {
                        width: (size * 0.08).clamp(2.0, 4.0),
                        line_cap: LineCap::Round,
                        line_join: tiny_skia::LineJoin::Round,
                        ..Stroke::default()
                    };
                    pixmap.stroke_path(&path, &paint, &stroke, Transform::identity(), None);
                }
            }
        }
        _ => draw_cloud(pixmap, cx + sway, cy, 0.88, "#CBD5E1"),
    }
}

fn paint_from_hex(hex: &str) -> Paint<'static> {
    let [r, g, b, a] = parse_hex_color(hex);
    let mut paint = Paint::default();
    paint.set_color(Color::from_rgba8(r, g, b, a));
    paint.anti_alias = true;
    paint
}

fn lerp_hex_color(start_hex: &str, end_hex: &str, t: f32) -> String {
    let t = t.clamp(0.0, 1.0);
    let [r1, g1, b1, _] = parse_hex_color(start_hex);
    let [r2, g2, b2, _] = parse_hex_color(end_hex);
    let r = (r1 as f32 + (r2 as f32 - r1 as f32) * t).round() as u8;
    let g = (g1 as f32 + (g2 as f32 - g1 as f32) * t).round() as u8;
    let b = (b1 as f32 + (b2 as f32 - b1 as f32) * t).round() as u8;
    format!("#{r:02X}{g:02X}{b:02X}")
}

fn paint_gradient_or_hex(
    start_hex: &str,
    end_hex: Option<&str>,
    x0: f32,
    y0: f32,
    x1: f32,
    y1: f32,
) -> Paint<'static> {
    let Some(end_hex) = end_hex.map(str::trim).filter(|s| !s.is_empty()) else {
        return paint_from_hex(start_hex);
    };
    let [r1, g1, b1, a1] = parse_hex_color(start_hex);
    let [r2, g2, b2, a2] = parse_hex_color(end_hex);
    let stops = vec![
        tiny_skia::GradientStop::new(0.0, Color::from_rgba8(r1, g1, b1, a1)),
        tiny_skia::GradientStop::new(1.0, Color::from_rgba8(r2, g2, b2, a2)),
    ];
    let mut paint = Paint::default();
    if let Some(shader) = tiny_skia::LinearGradient::new(
        tiny_skia::Point::from_xy(x0, y0),
        tiny_skia::Point::from_xy(x1, y1),
        stops,
        tiny_skia::SpreadMode::Pad,
        Transform::identity(),
    ) {
        paint.shader = shader;
        paint.anti_alias = true;
        paint
    } else {
        paint_from_hex(start_hex)
    }
}

#[expect(
    clippy::too_many_arguments,
    reason = "same geometry as fill_rounded_rect plus gradient endpoint"
)]
fn fill_rounded_rect_gradient(
    pixmap: &mut Pixmap,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    r: f32,
    hex: &str,
    hex_end: Option<&str>,
) {
    if let Some(path) = rounded_rect_path(x, y, w, h, r) {
        let paint = paint_gradient_or_hex(hex, hex_end, x, y, x + w.max(1.0), y);
        pixmap.fill_path(
            &path,
            &paint,
            FillRule::Winding,
            Transform::identity(),
            None,
        );
    }
}

fn rounded_rect_path(x: f32, y: f32, w: f32, h: f32, r: f32) -> Option<tiny_skia::Path> {
    let w = w.max(1.0);
    let h = h.max(1.0);
    let r = r.min(w * 0.5).min(h * 0.5).max(0.0);
    if r <= 0.5 {
        return Rect::from_xywh(x, y, w, h).map(PathBuilder::from_rect);
    }
    let k = r * 0.552_284_8;
    let mut pb = PathBuilder::new();
    pb.move_to(x + r, y);
    pb.line_to(x + w - r, y);
    pb.cubic_to(x + w - r + k, y, x + w, y + r - k, x + w, y + r);
    pb.line_to(x + w, y + h - r);
    pb.cubic_to(x + w, y + h - r + k, x + w - r + k, y + h, x + w - r, y + h);
    pb.line_to(x + r, y + h);
    pb.cubic_to(x + r - k, y + h, x, y + h - r + k, x, y + h - r);
    pb.line_to(x, y + r);
    pb.cubic_to(x, y + r - k, x + r - k, y, x + r, y);
    pb.close();
    pb.finish()
}

fn fill_rounded_rect(pixmap: &mut Pixmap, x: f32, y: f32, w: f32, h: f32, r: f32, hex: &str) {
    if let Some(path) = rounded_rect_path(x, y, w, h, r) {
        let paint = paint_from_hex(hex);
        pixmap.fill_path(
            &path,
            &paint,
            FillRule::Winding,
            Transform::identity(),
            None,
        );
    }
}

fn weekly_quota_sensor_id(sensor_id: &str) -> Option<String> {
    if !sensor_id.starts_with("ai.") {
        return None;
    }
    if let Some(prefix) = sensor_id.strip_suffix("short") {
        return Some(format!("{prefix}weekly"));
    }
    if let Some(prefix) = sensor_id.strip_suffix(".pct") {
        return Some(format!("{prefix}.weekly"));
    }
    if let Some(prefix) = sensor_id.strip_suffix(".reset") {
        return Some(format!("{prefix}.weekly"));
    }
    None
}

fn weekly_quota_percent(sensors: &SensorSnapshot, sensor_id: &str) -> Option<f32> {
    let weekly_id = weekly_quota_sensor_id(sensor_id)?;
    sensors
        .get(&weekly_id)
        .filter(|reading| reading.unit == "%")
        .map(|reading| reading.value.clamp(0.0, 100.0))
}

#[expect(
    clippy::too_many_arguments,
    reason = "shares text rendering between single and paired quotas"
)]
fn draw_quota_values(
    pixmap: &mut Pixmap,
    sensors: &SensorSnapshot,
    sensor_id: &str,
    text: &str,
    x: f32,
    center_y: f32,
    font_size: f32,
    font_family: &str,
    font_weight: u16,
    color: &str,
    fraction: f32,
    show_percent: bool,
    show_timer: bool,
) {
    if sensors.get(sensor_id).is_some_and(|r| r.unit.is_empty()) {
        draw_text_centered(
            pixmap,
            text,
            x,
            center_y,
            font_size * 0.47,
            font_family,
            600,
            color,
        );
    } else if show_percent {
        let percentage = format!("{:.0}%", fraction * 100.0);
        draw_text_centered(
            pixmap,
            &percentage,
            x,
            center_y,
            font_size,
            font_family,
            font_weight,
            color,
        );
    }
    let timer = text
        .split_once(" · ")
        .map(|(_, time)| time)
        .or_else(|| sensor_id.ends_with("reset").then_some(text));
    if let Some(timer) = timer.filter(|_| show_timer) {
        let timer_y = if show_percent {
            center_y - font_size * 0.83
        } else {
            center_y
        };
        draw_text_centered(
            pixmap,
            timer,
            x,
            timer_y,
            font_size * 0.52,
            font_family,
            600,
            color,
        );
    }
}

#[expect(
    clippy::too_many_arguments,
    reason = "draws the track and progress using shared arc geometry"
)]
fn draw_quota_arc(
    pixmap: &mut Pixmap,
    x: f32,
    y: f32,
    radius: f32,
    stroke: f32,
    start: f32,
    sweep: f32,
    fraction: f32,
    color: &str,
) {
    draw_arc(
        pixmap,
        x,
        y,
        radius,
        stroke,
        start,
        start + sweep,
        "#FFFFFF38",
    );
    if fraction > 0.0 {
        draw_arc(
            pixmap,
            x,
            y,
            radius,
            stroke,
            start,
            start + fraction * sweep,
            color,
        );
    }
}

#[expect(
    clippy::too_many_arguments,
    reason = "drawing primitive with explicit geometry and stroke"
)]
fn draw_arc(
    pixmap: &mut Pixmap,
    cx: f32,
    cy: f32,
    radius: f32,
    thickness: f32,
    start_deg: f32,
    end_deg: f32,
    hex: &str,
) {
    draw_arc_gradient(
        pixmap, cx, cy, radius, thickness, start_deg, end_deg, hex, None,
    );
}

#[expect(
    clippy::too_many_arguments,
    reason = "drawing primitive with explicit geometry, stroke and optional gradient"
)]
fn draw_arc_gradient(
    pixmap: &mut Pixmap,
    cx: f32,
    cy: f32,
    radius: f32,
    thickness: f32,
    start_deg: f32,
    end_deg: f32,
    hex: &str,
    hex_end: Option<&str>,
) {
    let steps = 72usize;
    let mut pb = PathBuilder::new();
    for i in 0..=steps {
        let t = i as f32 / steps as f32;
        let angle = (start_deg + (end_deg - start_deg) * t).to_radians();
        let px = cx + radius * angle.cos();
        let py = cy + radius * angle.sin();
        if i == 0 {
            pb.move_to(px, py);
        } else {
            pb.line_to(px, py);
        }
    }
    if let Some(path) = pb.finish() {
        let paint = paint_gradient_or_hex(
            hex,
            hex_end,
            cx - radius,
            cy - radius,
            cx + radius,
            cy + radius,
        );
        let stroke = Stroke {
            width: thickness,
            line_cap: tiny_skia::LineCap::Round,
            ..Stroke::default()
        };
        pixmap.stroke_path(&path, &paint, &stroke, Transform::identity(), None);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::fonts::draw_text_centered_faded;

    #[cfg(windows)]
    #[test]
    fn widget_visibility_and_alpha_survive_theme_serialization() {
        let mut theme = Theme::default_starter();
        theme.layers.truncate(1);
        let mut value = serde_json::to_value(&theme).unwrap();
        let obj = value["layers"][0].as_object_mut().unwrap();
        obj.remove("hidden");
        obj.remove("opacity");
        value.as_object_mut().unwrap().remove("tint");
        let mut old: Theme = serde_json::from_value(value).unwrap();
        let render = |theme: &Theme| {
            let frame = render_overlay(
                480,
                480,
                theme,
                &SensorSnapshot::default(),
                &Default::default(),
            )
            .unwrap();
            frame.pixels().iter().map(|p| p.alpha()).max().unwrap()
        };
        assert_eq!(old.layers[0].opacity(), 100);
        let full = render(&old);
        assert!(full > 0);
        let Layer::RingGauge { opacity, .. } = &mut old.layers[0] else {
            panic!()
        };
        *opacity = 50;
        assert!(render(&old).abs_diff(full / 2) <= 1);
        let Layer::RingGauge { hidden, .. } = &mut old.layers[0] else {
            panic!()
        };
        *hidden = true;
        assert_eq!(render(&old), 0);
    }

    #[test]
    fn background_tint_fades_toward_top() {
        let mut theme = Theme::default_starter();
        theme.layers.clear();
        theme.tint = Some(crate::theme::BackgroundTint {
            color: "#000000".into(),
            opacity: 100,
            gradient: true,
        });
        let bg = RgbaImage::from_pixel(32, 32, image::Rgba([255; 4]));
        let result = compose_frame(&bg, 32, 32, &theme, &SensorSnapshot::default()).unwrap();
        assert!(result.get_pixel(10, 0)[0] > 240);
        assert!(result.get_pixel(10, 31)[0] < 15);
    }

    #[cfg(windows)]
    #[test]
    fn oversized_quota_widgets_fit_in_display_corners() {
        let mut sensors = SensorSnapshot::default();
        sensors.readings.push(crate::sensors::SensorReading {
            id: "ai.chatgpt.reset".into(),
            name: "Timer".into(),
            category: crate::sensors::SensorCategory::Ai,
            value: 60.0,
            unit: "m".into(),
            display_text: Some("01:00".into()),
        });
        for (x, y) in [(-40, -40), (320, -40), (-40, 240), (320, 240)] {
            let layer = serde_json::from_value(serde_json::json!({
                "kind":"sensor_value", "id":"quota", "sensor_id":"ai.chatgpt.reset",
                "label":"Antigravity · До сброса", "x":x, "y":y, "font_size":140,
                "color":"#5EE3A8", "label_color":"#FFFFFF", "show_unit":true, "decimals":0,
                "backdrop":false, "glass":true, "quota_shape":"ring"
            }))
            .unwrap();
            let bg = RgbaImage::from_pixel(320, 240, image::Rgba([18, 21, 28, 255]));
            let mut theme = Theme::default_starter();
            let fitted = fit_layer(&layer, &sensors, 320.0, 240.0);
            let (left, top, width, height) = layer_bounds(&fitted, &sensors, 240.0);
            let Layer::SensorValue { x, y, .. } = fitted else {
                unreachable!()
            };
            assert!(x + left >= -0.01 && x + left + width <= 320.01);
            assert!(y + top >= -0.01 && y + top + height <= 240.01);
            theme.layers = vec![layer];
            let frame = compose_frame(&bg, 320, 240, &theme, &sensors).unwrap();
            assert!(frame.pixels().any(|pixel| pixel[1] > 170));
        }
    }

    #[cfg(windows)]
    #[test]
    fn quota_shapes_render_and_round_trip() {
        use crate::sensors::{SensorCategory, SensorReading};
        let mut theme = Theme::default_starter();
        theme.layers.clear();
        let mut sensors = SensorSnapshot::default();
        for (index, (shape, label, value)) in [
            ("ring", "ChatGPT", 72.0),
            ("bar", "Antigravity", 43.0),
            ("card", "ChatGPT · Неделя", 85.0),
            ("text", "Antigravity · Сброс", 125.0),
        ]
        .into_iter()
        .enumerate()
        {
            let id = [
                "ai.chatgpt.pct",
                "ai.antigravity.pct",
                "ai.chatgpt.weekly_pct",
                "ai.antigravity.reset",
            ][index];
            sensors.readings.push(SensorReading {
                id: id.into(),
                name: label.into(),
                category: SensorCategory::Ai,
                value,
                unit: "%".into(),
                display_text: (index == 3).then(|| "02:05".into()),
            });
            theme.layers.push(
                serde_json::from_value(serde_json::json!({
                    "kind": "sensor_value", "id": id, "sensor_id": id, "label": label,
                    "x": 130 + (index % 2)*260, "y": 82 + (index / 2)*148,
                    "font_size": 34, "color": if index % 2 == 0 { "#5EE3A8" } else { "#7AD3FF" },
                    "label_color": "#E4EBFA", "show_unit": true, "decimals": 0,
                    "backdrop": false, "glass": true, "quota_shape": shape
                }))
                .unwrap(),
            );
        }
        let restored: Theme =
            serde_json::from_str(&serde_json::to_string(&theme).unwrap()).unwrap();
        assert_eq!(restored, theme);
        let bg = RgbaImage::from_pixel(520, 300, image::Rgba([18, 21, 28, 255]));
        let result = compose_frame(&bg, 520, 300, &restored, &sensors).unwrap();
        for (x, y) in [(0, 0), (260, 0), (0, 164), (260, 164)] {
            let bright = imageops::crop_imm(&result, x, y, 260, 136)
                .to_image()
                .pixels()
                .filter(|p| p[1] > 150)
                .count();
            assert!(bright > 100, "missing widget at {x},{y}");
        }
        if let Some(path) = std::env::var_os("THERMALRIGHT_TEST_PREVIEW") {
            result.save(path).unwrap();
        }
    }

    #[cfg(windows)]
    #[test]
    fn horseshoe_bounds_follow_movement_and_open_bottom() {
        let mut sensors = SensorSnapshot::default();
        sensors.readings.push(crate::sensors::SensorReading {
            id: "ai.chatgpt.short".into(),
            name: "ChatGPT".into(),
            category: crate::sensors::SensorCategory::Ai,
            value: 34.0,
            unit: "%".into(),
            display_text: Some("34% · 00:10".into()),
        });
        let mut theme = Theme::default_starter();
        theme.layers = vec![serde_json::from_value(serde_json::json!({
            "kind":"sensor_value", "id":"quota", "sensor_id":"ai.chatgpt.short",
            "label":"ChatGPT", "x":90, "y":100, "font_size":32, "color":"#5EE3A8",
            "label_color":"#FFFFFF", "show_unit":true, "decimals":0,
            "backdrop":false, "glass":false, "quota_shape":"horseshoe"
        }))
        .unwrap()];
        let start = measure_layers(&theme, &sensors, 320, 240);
        let bounds = &start["quota"];
        assert!(bounds.height < bounds.width);
        if let Layer::SensorValue { x, y, .. } = &mut theme.layers[0] {
            *x += 36.0;
            *y += 15.0;
        }
        let moved = measure_layers(&theme, &sensors, 320, 240);
        assert_eq!(moved["quota"].left, bounds.left + 36);
        assert_eq!(moved["quota"].top, bounds.top + 15);
        assert!(measure_layers(&theme, &SensorSnapshot::default(), 320, 240).is_empty());
    }

    #[cfg(windows)]
    #[test]
    fn paired_horseshoe_has_one_hitbox_and_reaches_the_bottom() {
        let concentric = weekly_horseshoe(50.0, 6.0, Some(4.0), 3.0, 0.0, 2.0, true);
        let shifted = weekly_horseshoe(50.0, 6.0, Some(4.0), 3.0, 5.0, 8.0, true);
        assert_eq!(concentric, (43.0, 4.0, 0.0));
        assert_eq!(shifted, (37.0, 4.0, 0.0));

        let mut sensors = SensorSnapshot::default();
        for (period, value) in [("short", 72.0), ("weekly", 36.0)] {
            sensors.readings.push(crate::sensors::SensorReading {
                id: format!("ai.chatgpt.{period}"),
                name: "ChatGPT".into(),
                category: crate::sensors::SensorCategory::Ai,
                value,
                unit: "%".into(),
                display_text: Some(format!("{value}% · 00:10:00")),
            });
        }
        let mut theme = Theme::default_starter();
        theme.layers = vec![serde_json::from_value(serde_json::json!({
            "kind":"sensor_value", "id":"pair", "sensor_id":"ai.chatgpt.short",
            "label":"ChatGPT", "x":160, "y":240, "font_size":19, "color":"#5EE3A8",
            "label_color":"#FFFFFF", "show_unit":true, "decimals":0,
            "backdrop":false, "glass":false, "quota_shape":"horseshoe", "paired_quota":true, "concentric_quota":true
        }))
        .unwrap()];
        let boxes = measure_layers(&theme, &sensors, 320, 240);
        assert_eq!(boxes.len(), 1);
        let widget = &boxes["pair"];
        assert!(
            widget.height <= widget.width + 2,
            "nested arcs should share the outer footprint"
        );
        assert!(
            (237..=240).contains(&(widget.top + widget.height)),
            "{widget:?}"
        );
        let Layer::SensorValue {
            y,
            quota_inner_offset_y,
            quota_inner_stroke,
            quota_outer_stroke,
            concentric_quota,
            ..
        } = &mut theme.layers[0]
        else {
            unreachable!()
        };
        *y = 120.0;
        *quota_inner_offset_y = 65.0;
        *quota_inner_stroke = Some(8.0);
        *quota_outer_stroke = Some(3.0);
        *concentric_quota = false;
        let shifted = measure_layers(&theme, &sensors, 320, 240);
        assert!(shifted["pair"].height > widget.height + 30);
        let Layer::SensorValue { paired_quota, .. } = &mut theme.layers[0] else {
            unreachable!()
        };
        *paired_quota = false;
        let single = measure_layers(&theme, &sensors, 320, 240);
        assert!(single["pair"].height < shifted["pair"].height);
        let Layer::SensorValue { quota_radius, .. } = &mut theme.layers[0] else {
            unreachable!()
        };
        *quota_radius = Some(60.0);
        let larger = measure_layers(&theme, &sensors, 320, 240);
        assert!(larger["pair"].width > single["pair"].width + 20);
        assert!(measure_layers(&theme, &SensorSnapshot::default(), 320, 240).is_empty());
    }

    #[cfg(windows)]
    #[test]
    fn ring_percentage_can_be_hidden_without_changing_the_arc() {
        let mut sensors = SensorSnapshot::default();
        sensors.readings.push(crate::sensors::SensorReading {
            id: "cpu.load".into(),
            name: "CPU".into(),
            category: crate::sensors::SensorCategory::Cpu,
            value: 73.0,
            unit: "%".into(),
            display_text: None,
        });
        let mut layer: Layer = serde_json::from_value(serde_json::json!({
            "kind":"ring_gauge", "id":"cpu", "sensor_id":"cpu.load", "x":60, "y":60,
            "radius":48, "thickness":8, "min_value":0, "max_value":100,
            "color":"#FFFFFF", "track_color":"#FFB020", "glass":false
        }))
        .unwrap();
        let mut visible = Pixmap::new(120, 120).unwrap();
        let mut hidden = visible.clone();
        draw_layer(&mut visible, &layer, &sensors);
        if let Layer::RingGauge { show_percent, .. } = &mut layer {
            *show_percent = false;
        }
        draw_layer(&mut hidden, &layer, &sensors);
        assert_ne!(visible.data(), hidden.data());
        assert_eq!(
            &visible.data()[..120 * 16 * 4],
            &hidden.data()[..120 * 16 * 4]
        );
        assert!(hidden.data()[120 * 44 * 4..120 * 76 * 4]
            .as_chunks::<{ 120 * 4 }>()
            .0
            .iter()
            .all(|row| row[30 * 4..90 * 4].iter().all(|v| *v == 0)));
        let mut theme = Theme::default_starter();
        for style in [GaugeStyle::Circle, GaugeStyle::Horseshoe, GaugeStyle::Semi] {
            let Layer::RingGauge {
                y, style: current, ..
            } = &mut layer
            else {
                unreachable!()
            };
            *y = 120.0;
            *current = style;
            theme.layers = vec![layer.clone()];
            let boxes = measure_layers(&theme, &sensors, 120, 120);
            assert!(
                (118..=120).contains(&(boxes["cpu"].top + boxes["cpu"].height)),
                "{style:?}: {:?}",
                boxes["cpu"]
            );
        }
    }

    #[cfg(windows)]
    #[test]
    fn translucent_backdrop_adds_visible_pixels_to_every_widget_style() {
        let mut sensors = SensorSnapshot::default();
        for (id, category) in [
            ("cpu.load", crate::sensors::SensorCategory::Cpu),
            ("ai.chatgpt.short", crate::sensors::SensorCategory::Ai),
        ] {
            sensors.readings.push(crate::sensors::SensorReading {
                id: id.into(),
                name: "CPU".into(),
                category,
                value: 40.0,
                unit: "%".into(),
                display_text: None,
            });
        }
        let shared = serde_json::json!({
            "id":"widget","sensor_id":"cpu.load","x":100,"y":100,"font_size":20,
            "content":"Text","label":"CPU","color":"#FFFFFF","label_color":"#FFFFFF",
            "show_unit":true,"decimals":0,"min_value":0,"max_value":100,"radius":36,
            "width":84,"height":10,"thickness":5,"track_color":"#FFFFFF24","glass":false
        });
        for (kind, shape, ai) in [
            ("text", "text", false),
            ("sensor_value", "card", false),
            ("ring_gauge", "ring", false),
            ("bar_gauge", "bar", false),
            ("sensor_value", "horseshoe", true),
            ("sensor_value", "ring", true),
            ("sensor_value", "card", true),
            ("sensor_value", "bar", true),
            ("sensor_value", "text", true),
        ] {
            let mut data = shared.clone();
            data["kind"] = kind.into();
            data["quota_shape"] = shape.into();
            if ai {
                data["sensor_id"] = "ai.chatgpt.short".into();
            }
            let mut changed = Vec::new();
            for backdrop in [false, true] {
                data["backdrop"] = backdrop.into();
                let layer: Layer = serde_json::from_value(data.clone()).unwrap();
                let mut pixels = Pixmap::new(200, 200).unwrap();
                draw_layer(&mut pixels, &layer, &sensors);
                changed.push(
                    pixels
                        .pixels()
                        .iter()
                        .filter(|pixel| pixel.alpha() == 166)
                        .count(),
                );
            }
            assert!(changed[1] > changed[0] + 30, "{kind}/{shape}: {changed:?}");
        }
    }

    #[cfg(windows)]
    #[test]
    fn styled_backdrop_covers_the_space_between_two_horseshoes() {
        let sensors = SensorSnapshot::default();
        let data = serde_json::json!({
            "kind":"sensor_value","id":"pair","sensor_id":"ai.chatgpt.short",
            "x":140,"y":110,"font_size":18,"label":"ChatGPT","color":"#FFFFFF",
            "label_color":"#FFFFFF","show_unit":true,"decimals":0,"glass":false,
            "quota_shape":"horseshoe","paired_quota":true,"concentric_quota":false,
            "quota_radius":36,"backdrop":true,"backdrop_color":"#FF0000","backdrop_opacity":40
        });
        let layer: Layer = serde_json::from_value(data.clone()).unwrap();
        let mut pixels = Pixmap::new(280, 240).unwrap();
        draw_widget_backdrop(&mut pixels, &layer, &sensors);
        let sample = pixels.pixel(140, 140).unwrap();
        assert_eq!(
            (sample.red(), sample.green(), sample.blue(), sample.alpha()),
            (102, 0, 0, 102)
        );
        let (left, top, width, height) = layer_footprint(&layer, &sensors, 240.0);
        let (plate_left, plate_top, plate_width, plate_height) =
            layer_bounds(&layer, &sensors, 240.0);
        let padding = backdrop_padding(&layer, width, height);
        assert_eq!(
            (plate_left, plate_top, plate_width, plate_height),
            (
                left - padding,
                top - padding,
                width + padding * 2.0,
                height + padding * 2.0
            )
        );
        let outer_x = (140.0 + plate_left).ceil() as u32;
        let outer_y = (110.0 + plate_top).ceil() as u32;
        assert_eq!(pixels.pixel(outer_x + 2, 140).unwrap().alpha(), 102);
        assert_eq!(pixels.pixel(outer_x + 1, outer_y + 1).unwrap().alpha(), 0);
        let mut edge_data = data.clone();
        edge_data["y"] = 240.into();
        let edge_layer = serde_json::from_value(edge_data).unwrap();
        let fitted = fit_layer(&edge_layer, &sensors, 280.0, 240.0);
        let mut edge_pixels = Pixmap::new(280, 240).unwrap();
        draw_widget_backdrop(&mut edge_pixels, &fitted, &sensors);
        assert_eq!(edge_pixels.pixel(140, 239).unwrap().alpha(), 102);
        assert_eq!(pixels.pixel(140, 200).unwrap().alpha(), 0);
        let mut transparent = data;
        transparent["backdrop_opacity"] = 0.into();
        let layer = serde_json::from_value(transparent).unwrap();
        let mut pixels = Pixmap::new(280, 240).unwrap();
        draw_widget_backdrop(&mut pixels, &layer, &sensors);
        assert!(pixels.pixels().iter().all(|pixel| pixel.alpha() == 0));
    }

    #[test]
    fn unbacked_text_and_sensor_can_reach_all_display_edges() {
        let sensors = SensorSnapshot {
            readings: vec![crate::sensors::SensorReading {
                id: "cpu.temp".into(),
                name: "CPU Temp".into(),
                category: crate::sensors::SensorCategory::Cpu,
                value: 47.0,
                unit: "°C".into(),
                display_text: None,
            }],
            ..SensorSnapshot::default()
        };
        for kind in ["text", "sensor_value"] {
            for anchor in [-100.0, 400.0] {
                let layer: Layer = serde_json::from_value(serde_json::json!({
                    "id": "edge", "kind": kind, "content": "LCD", "sensor_id": "cpu.temp",
                    "label": "CPU", "x": anchor, "y": anchor, "font_size": 30,
                    "color": "#FFFFFF", "label_color": "#FFFFFF",
                    "show_unit": true, "decimals": 0, "glass": false, "backdrop": false
                }))
                .unwrap();
                let fitted = fit_layer(&layer, &sensors, 320.0, 240.0);
                let mut pixels = Pixmap::new(320, 240).unwrap();
                draw_layer(&mut pixels, &fitted, &sensors);
                let visible = |x, y| pixels.pixel(x, y).unwrap().alpha() > 0;
                let (columns, rows) = if anchor < 0.0 {
                    (0..2, 0..2)
                } else {
                    (318..320, 238..240)
                };
                assert!(
                    columns.into_iter().any(|x| (0..240).any(|y| visible(x, y))),
                    "{kind}, x={anchor}"
                );
                assert!(
                    rows.into_iter().any(|y| (0..320).any(|x| visible(x, y))),
                    "{kind}, y={anchor}"
                );
            }
        }
    }

    #[test]
    fn intersecting_backdrops_share_one_fill_and_the_top_layers_color() {
        let sensors = SensorSnapshot::default();
        let layers: Vec<Layer> = [(60, "#FF0000", 65), (90, "#00FF00", 65), (120, "#0000FF", 40), (210, "#FF0000", 65)]
            .into_iter().map(|(x, color, opacity)| serde_json::from_value(serde_json::json!({
                "kind":"text","id":format!("text-{x}"),"content":"X","x":x,"y":60,"font_size":18,
                "color":"#FFFFFF","backdrop":true,"backdrop_color":color,"backdrop_opacity":opacity,"glass":false
            })).unwrap()).collect();
        let groups = group_backdrops(&layers, &sensors, 120.0);
        assert!(
            groups[0].is_some()
                && groups[1].is_none()
                && groups[2].is_none()
                && groups[3].is_some()
        );
        let mut pixels = Pixmap::new(280, 120).unwrap();
        for (path, color) in groups.iter().flatten() {
            fill_backdrop_path(&mut pixels, path, *color);
        }
        for x in [60, 75, 90, 105, 120] {
            let px = pixels.pixel(x, 60).unwrap();
            assert_eq!(
                (px.red(), px.green(), px.blue(), px.alpha()),
                (0, 0, 102, 102)
            );
        }
        assert_eq!(pixels.pixel(170, 60).unwrap().alpha(), 0);
        assert_eq!(pixels.pixel(210, 60).unwrap().red(), 166);

        // A narrow overlap used to leave notches at both ends of the seam.
        let mut pair = layers[..2].to_vec();
        let base = widget_backdrop(&pair[0], &sensors, 120.0).unwrap().rect;
        let Layer::Text { x, .. } = &mut pair[1] else {
            unreachable!()
        };
        *x = 60.0 + base.width() - 3.0;
        let merged = group_backdrops(&pair, &sensors, 120.0);
        let (path, color) = merged[0].as_ref().unwrap();
        assert!(merged[1].is_none());
        let mut pixels = Pixmap::new(280, 120).unwrap();
        fill_backdrop_path(&mut pixels, path, *color);
        let seam_x = (base.right() - 1.5).floor() as u32;
        assert_eq!(
            pixels
                .pixel(seam_x, (base.top() + 2.0).ceil() as u32)
                .unwrap()
                .alpha(),
            166
        );
        assert_eq!(
            pixels
                .pixel(seam_x, (base.bottom() - 2.0).floor() as u32)
                .unwrap()
                .alpha(),
            166
        );
        assert_eq!(
            pixels
                .pixel(base.left().ceil() as u32, base.top().ceil() as u32)
                .unwrap()
                .alpha(),
            0
        );

        let plate = |x, y| Backdrop {
            rect: Rect::from_xywh(x, y, 40.0, 40.0).unwrap(),
            radius: 15.0,
            color: Color::WHITE,
            rotation: 0.0,
        };
        assert!(!plate(0.0, 0.0).overlaps(&plate(38.0, 38.0)));
        assert!(plate(0.0, 0.0).overlaps(&plate(31.0, 31.0)));
    }

    #[test]
    fn clock_can_hide_seconds_and_smoothly_fades_its_separators() {
        let sensors = SensorSnapshot {
            readings: vec![crate::sensors::SensorReading {
                id: CLOCK_SENSOR_ID.into(),
                name: "Время".into(),
                category: crate::sensors::SensorCategory::System,
                value: 43_200.0,
                unit: String::new(),
                display_text: Some("12:00:00".into()),
            }],
            ..SensorSnapshot::default()
        };
        let data = serde_json::json!({
            "id": "clock", "kind": "sensor_value", "sensor_id": CLOCK_SENSOR_ID,
            "label": "", "x": 100, "y": 45, "font_size": 30, "font_family": "consolas",
            "color": "#FFFFFF", "label_color": "#FFFFFF", "show_unit": false,
            "decimals": 0, "backdrop": true
        });
        let clock: Layer = serde_json::from_value(data.clone()).unwrap();
        let bounds = layer_bounds(&clock, &sensors, 90.0);
        let at = |millis| clock_colon_opacity(Duration::from_millis(millis));
        assert_eq!(at(0), 1.0);
        assert!(at(100) > at(500) && at(500) > at(900));
        assert_eq!(at(1000), 0.0);
        assert!(at(1100) < at(1500) && at(1500) < at(1900));
        assert_eq!(at(2000), 1.0);
        let draw = |millis| {
            let mut pixels = Pixmap::new(200, 90).unwrap();
            draw_text_centered_faded(
                &mut pixels,
                "12:00:00",
                100.0,
                45.0,
                30.0,
                "consolas",
                700,
                "#FFFFFF",
                Some((':', at(millis))),
            );
            pixels
        };
        let visible = draw(0);
        let fading = draw(500);
        let hidden = draw(1000);
        let comparisons = || {
            visible
                .pixels()
                .iter()
                .zip(fading.pixels())
                .zip(hidden.pixels())
        };
        assert!(comparisons().any(|((a, b), c)| a.alpha() > b.alpha() && b.alpha() > c.alpha()));
        assert!(comparisons().all(|((a, b), c)| a.alpha() >= b.alpha() && b.alpha() >= c.alpha()));

        let mut data = data;
        data["clock_show_seconds"] = false.into();
        let minutes_only: Layer = serde_json::from_value(data).unwrap();
        assert_eq!(
            sensor_text(&sensors, CLOCK_SENSOR_ID, 0, false, false),
            "12:00"
        );
        assert!(layer_bounds(&minutes_only, &sensors, 90.0).2 < bounds.2);
    }

    #[test]
    fn a_rotated_widget_keeps_its_backdrop_and_lock_when_saved() {
        let data = serde_json::json!({
            "id": "bar", "kind": "bar_gauge", "sensor_id": "cpu.load", "locked": true,
            "rotation": 90, "x": 80, "y": 110, "width": 140, "height": 12,
            "min_value": 0, "max_value": 100, "color": "#FFFFFF", "track_color": "#FFFFFF",
            "backdrop": true, "backdrop_color": "#00A000", "backdrop_opacity": 80
        });
        let layer: Layer = serde_json::from_value(data).unwrap();
        let saved = serde_json::to_value(&layer).unwrap();
        assert_eq!(saved["locked"], true);
        assert_eq!(saved["rotation"].as_f64(), Some(90.0));
        let mut theme = Theme::default_starter();
        theme.layers = vec![layer];
        let sensors = SensorSnapshot::default();
        let boxes = measure_layers(&theme, &sensors, 320, 240);
        let bounds = &boxes["bar"];
        assert!(bounds.height >= 140 && bounds.width < 22, "{bounds:?}");
        let frame = compose_frame(&RgbaImage::new(320, 240), 320, 240, &theme, &sensors).unwrap();
        assert_eq!(frame[(150, 150)].0, [255, 255, 255, 255]);
        let backdrop = frame[(142, 150)].0;
        assert!(backdrop[1] > 100 && backdrop[0] < 20);
    }

    #[test]
    fn starter_gauges_fit_small_panel_and_bar_caption_stays_inside() {
        let theme = Theme::default_starter();
        let sensors = SensorSnapshot::default();
        let boxes = measure_layers(&theme, &sensors, 320, 240);
        let cpu = &boxes["ring-cpu"];
        let gpu = &boxes["ring-gpu"];
        let bar = &boxes["bar-ram"];
        assert_eq!(boxes.len(), 3);
        assert!(cpu.left + cpu.width < gpu.left);
        assert!(gpu.top + gpu.height < bar.top);
        let mut layer = theme.layers[2].clone();
        if let Layer::BarGauge { y, .. } = &mut layer {
            *y = 0.0;
        }
        let fitted = fit_layer(&layer, &sensors, 320.0, 240.0);
        assert!(matches!(fitted, Layer::BarGauge { y, .. } if y >= 19.0));
    }

    #[test]
    fn music_layer_draws_cover_and_progress_only_while_playing() {
        let mut theme = Theme::default_starter();
        theme.layers = vec![serde_json::from_value(serde_json::json!({
            "kind":"music","id":"music","x":120,"y":70,"width":200,"font_size":18,
            "color":"#FFFFFF","backdrop":true
        }))
        .unwrap()];
        let background = RgbaImage::from_pixel(240, 150, image::Rgba([6, 8, 10, 255]));
        let mut snapshot = SensorSnapshot::default();
        assert!(measure_layers(&theme, &snapshot, 240, 150).is_empty());
        let mut cover = Pixmap::new(32, 32).unwrap();
        cover.fill(Color::from_rgba8(230, 160, 30, 255));
        snapshot.music = Some(crate::sensors::music::Playback {
            title: "Test track".into(),
            artist: String::new(),
            source: String::new(),
            position: 30.0,
            duration: Some(120.0),
            cover: Some(std::sync::Arc::new(cover)),
            sampled_at: None,
            rate: 1.0,
        });
        let frame = compose_frame(&background, 240, 150, &theme, &snapshot).unwrap();
        assert_eq!(frame.get_pixel(50, 60).0, [230, 160, 30, 255]);
        assert!(frame
            .pixels()
            .any(|pixel| pixel.0 == [0x74, 0xE2, 0xBD, 255]));
        let has_timer_ink = |columns: std::ops::Range<u32>| {
            columns
                .into_iter()
                .any(|x| (62..76).any(|y| frame[(x, y)][0] > 170))
        };
        assert!(
            has_timer_ink(90..117),
            "missing duration at the left of the bar"
        );
        assert!(
            has_timer_ink(185..212),
            "missing elapsed time at the right of the bar"
        );
        assert!(!has_timer_ink(123..180), "time labels should be separated");
        assert!(measure_layers(&theme, &snapshot, 240, 150).contains_key("music"));
    }

    #[test]
    fn high_temperature_overrides_the_entire_ring_gradient() {
        let mut theme = Theme::default_starter();
        theme.layers.truncate(1);
        let mut sensors = SensorSnapshot::default();
        sensors.readings.push(crate::sensors::SensorReading {
            id: "cpu.temp".into(),
            name: "CPU".into(),
            category: crate::sensors::SensorCategory::Cpu,
            value: 95.,
            unit: "°C".into(),
            display_text: None,
        });
        let bg = RgbaImage::new(640, 480);
        for value in [95., 65.] {
            sensors.readings[0].value = value;
            let render = |end: Option<String>| {
                let mut copy = theme.clone();
                let Layer::RingGauge { color_end, .. } = &mut copy.layers[0] else {
                    panic!()
                };
                *color_end = end;
                compose_frame(&bg, 640, 480, &copy, &sensors).unwrap()
            };
            assert_eq!(render(None) == render(Some("#00FF00".into())), value > 90.);
        }
    }

    #[test]
    fn ring_labels_keep_physical_units_and_skip_charging_glyphs() {
        let mut reading = crate::sensors::SensorReading {
            id: "cpu.clock".into(),
            name: "CPU".into(),
            category: crate::sensors::SensorCategory::Cpu,
            value: 4200.0,
            unit: "MHz".into(),
            display_text: None,
        };
        assert_eq!(ring_readout(&reading), "4200MHz");
        reading.display_text = Some("—".into());
        assert_eq!(ring_readout(&reading), "—");
        reading.id = "battery.mouse".into();
        reading.value = 92.0;
        reading.unit = "%".into();
        reading.display_text = Some("92% ⚡".into());
        assert_eq!(ring_readout(&reading), "92%");
    }

    #[test]
    fn ring_alert_uses_the_sensor_value_and_excludes_ai_quotas() {
        use crate::sensors::{SensorCategory, SensorReading};

        let mut sensors = SensorSnapshot::default();
        for (id, value, unit, category, expected) in [
            ("cpu.load", 90.0, "%", SensorCategory::Cpu, "#FFFFFF"),
            ("gpu.load", 91.0, "%", SensorCategory::Gpu, "#FF4D58"),
            ("cpu.temp", 91.0, "°C", SensorCategory::Cpu, "#FF4D58"),
            ("ai.chatgpt.short", 99.0, "%", SensorCategory::Ai, "#FFFFFF"),
        ] {
            sensors.readings.push(SensorReading {
                id: id.into(),
                name: id.into(),
                category,
                value,
                unit: unit.into(),
                display_text: None,
            });
            assert_eq!(ring_progress_color(&sensors, id, "#FFFFFF"), expected);
        }
    }

    #[test]
    fn quarter_turns_match_rectangular_panel() {
        let image = RgbaImage::new(480, 640);
        for rotation in [90, 270] {
            assert_eq!(panel_frame(&image, rotation).dimensions(), (640, 480));
        }
    }

    #[test]
    fn encodes_jpeg_and_rgb565_frames() {
        let img = RgbaImage::from_pixel(32, 32, image::Rgba([255, 0, 0, 255]));
        let jpeg = encode_frame(&img, PixelFormat::Jpeg).expect("jpeg");
        assert!(jpeg.starts_with(&[0xFF, 0xD8]));

        let rgb565 = encode_frame(&img, PixelFormat::Rgb565Le).expect("rgb565");
        assert_eq!(rgb565.len(), 32 * 32 * 2);
        assert_eq!(&rgb565[0..2], &[0x00, 0xF8]);
    }
}
