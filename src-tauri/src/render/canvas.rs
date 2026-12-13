use std::io::Cursor;

use image::codecs::jpeg::JpegEncoder;
use image::{imageops, DynamicImage, RgbaImage};
use tiny_skia::{
    Color, FillRule, FilterQuality, Paint, PathBuilder, Pixmap, PixmapPaint, Rect, Stroke,
    Transform,
};

use crate::device::protocol::PixelFormat;
use crate::error::{AppError, AppResult};
use crate::render::contrast::parse_hex_color;
use crate::render::fonts::{draw_text_centered, load_font, measure_text};
use crate::sensors::SensorSnapshot;
use crate::theme::{BackgroundFit, GaugeStyle, Layer, QuotaShape, Theme};

const JPEG_QUALITY: u8 = 96;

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

    let layers: Vec<_> = theme
        .layers
        .iter()
        .filter(|layer| layer_is_visible(layer, sensors))
        .map(|layer| fit_layer(layer, sensors, target_width as f32, target_height as f32))
        .collect();
    let backdrops = group_backdrops(&layers, sensors, target_height as f32);
    for (layer, backdrop) in layers.iter().zip(&backdrops) {
        draw_layer_content(&mut pixmap, layer, sensors, |pixmap| {
            if let Some((path, color)) = backdrop {
                fill_backdrop_path(pixmap, path, *color);
            }
        });
    }

    let brightness_scale = (theme.brightness.min(100) as f32) / 100.0;
    let mut out = RgbaImage::new(target_width, target_height);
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

    Ok(out)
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
            let rgb = DynamicImage::ImageRgba8(image.clone()).to_rgb8();
            let mut out = Vec::with_capacity(64 * 1024);
            let mut encoder = JpegEncoder::new_with_quality(Cursor::new(&mut out), JPEG_QUALITY);
            encoder
                .encode_image(&rgb)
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

/// Measure the visible pixels using the same font, shape and glass renderer as the LCD.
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
        let fitted = fit_layer(layer, sensors, width as f32, height as f32);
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
            | Layer::BarGauge { x, y, .. } => (x, y),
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
        .map(|radius| radius.clamp(24.0, 160.0))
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

fn horseshoe_extent(radius: f32, stroke: f32, glass: bool, font_size: f32) -> (f32, f32) {
    if glass {
        let edge = radius + stroke + 0.75;
        return (edge, edge);
    }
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

const BACKDROP_PADDING: f32 = 5.0;

fn backdrop_padding(layer: &Layer) -> f32 {
    let (enabled, opacity) = match layer {
        Layer::SensorValue {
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
        } => (*backdrop, backdrop_opacity.unwrap_or(65)),
    };
    if enabled && opacity != 0 {
        BACKDROP_PADDING
    } else {
        0.0
    }
}

fn layer_bounds(layer: &Layer, sensors: &SensorSnapshot, height: f32) -> (f32, f32, f32, f32) {
    let (left, top, width, height) = layer_footprint(layer, sensors, height);
    let padding = backdrop_padding(layer);
    (
        left - padding,
        top - padding,
        width + padding * 2.0,
        height + padding * 2.0,
    )
}

fn layer_footprint(layer: &Layer, sensors: &SensorSnapshot, height: f32) -> (f32, f32, f32, f32) {
    match layer {
        Layer::RingGauge {
            radius,
            thickness,
            glass,
            backdrop,
            style,
            show_percent,
            font_size,
            ..
        } => {
            let edge = radius + thickness * 0.5;
            let bottom = if *glass {
                radius + thickness * 0.9 + 10.75
            } else {
                let end_y = match style {
                    GaugeStyle::Circle => *radius,
                    GaugeStyle::Horseshoe => radius * HORSESHOE_START.to_radians().sin(),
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
                (end_y + thickness * 0.5)
                    .max(value_bottom)
                    .max(plate_bottom)
            };
            let edge = if *glass { bottom } else { edge };
            (-edge, -edge, edge * 2.0, edge + bottom)
        }
        Layer::BarGauge {
            width,
            height,
            glass,
            backdrop,
            ..
        } => {
            let (x, y) = if *glass || *backdrop {
                (11.0, 9.0)
            } else {
                (0.0, 0.0)
            };
            (-x, -y, width + x * 2.0, height + y * 2.0)
        }
        Layer::SensorValue {
            font_family,
            font_weight,
            font_size,
            label,
            decimals,
            show_unit,
            sensor_id,
            quota_shape,
            paired_quota,
            concentric_quota,
            quota_outer_stroke,
            quota_inner_stroke,
            quota_inner_offset_y,
            quota_arc_gap,
            quota_radius,
            glass,
            ..
        } => {
            let text = sensor_text(sensors, sensor_id, *decimals, *show_unit);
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
                    let (top, bottom) = horseshoe_extent(radius, stroke, *glass, dial_font);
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
                            height - 2.0 * backdrop_padding(layer),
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
                let edge = radius + stroke + 1.0;
                return (-edge, offset - edge, edge * 2.0, edge * 2.0);
            }
            let bar = sensor_id.starts_with("ai.") && *quota_shape == QuotaShape::Bar;
            let w = if bar {
                card_w.max(*font_size * 4.5 + 2.0)
            } else {
                card_w
            };
            let label_y = *font_size * 0.62 * direction;
            let top = (offset - card_h * 0.5)
                .min(-h * 0.5 - 1.0)
                .min(label_y - label_h * 0.5 - 1.0);
            let bottom = (offset + card_h * 0.5 + if bar { stroke + 10.0 } else { 0.0 })
                .max(h * 0.5 + 1.0)
                .max(label_y + label_h * 0.5 + 1.0);
            (-w * 0.5, top, w, bottom - top)
        }
        Layer::Text {
            content,
            font_family,
            font_weight,
            font_size,
            ..
        } => {
            let (w, h) = layer_text_size(content, font_family, *font_weight, *font_size);
            let (w, h) = (w + 34.0, h + 24.0);
            (-w * 0.5, -h * 0.5, w, h)
        }
    }
}

/// Keep the entire footprint inside the visible LCD, including glass padding.
fn fit_layer(layer: &Layer, sensors: &SensorSnapshot, width: f32, height: f32) -> Layer {
    let mut fitted = layer.clone();
    for _ in 0..8 {
        let (_, _, w, h) = layer_bounds(&fitted, sensors, height);
        let scale = ((width - 2.0) / w).min((height - 2.0) / h);
        if scale >= 1.0 {
            break;
        }
        let scale = scale.max(0.01);
        match &mut fitted {
            Layer::SensorValue {
                font_size,
                quota_radius,
                ..
            } => {
                *font_size = (*font_size * scale).max(8.0);
                if let Some(radius) = quota_radius {
                    *radius = (*radius * scale).max(24.0);
                }
            }
            Layer::Text { font_size, .. } => *font_size = (*font_size * scale).max(8.0),
            Layer::RingGauge {
                radius, thickness, ..
            } => {
                *radius *= scale;
                *thickness *= scale;
            }
            Layer::BarGauge { width, height, .. } => {
                *width *= scale;
                *height *= scale;
            }
        }
    }
    let (left, top, w, h) = layer_bounds(&fitted, sensors, height);
    let (x, y) = match &mut fitted {
        Layer::SensorValue { x, y, .. }
        | Layer::Text { x, y, .. }
        | Layer::RingGauge { x, y, .. }
        | Layer::BarGauge { x, y, .. } => (x, y),
    };
    *x = (*x + left).min(width - 1.0 - w).max(1.0) - left;
    *y = (*y + top).min(height - 1.0 - h).max(1.0) - top;
    fitted
}

fn layer_text_size(text: &str, family: &str, weight: u16, size: f32) -> (f32, f32) {
    load_font(family, weight)
        .map(|font| measure_text(text, &font, size))
        .unwrap_or((text.chars().count() as f32 * size * 0.6, size))
}

fn sensor_text(sensors: &SensorSnapshot, id: &str, decimals: u8, show_unit: bool) -> String {
    let Some(reading) = sensors.get(id) else {
        return "--".into();
    };
    if let Some(text) = &reading.display_text {
        return text.clone();
    }
    let unit = if show_unit { reading.unit.as_str() } else { "" };
    format!("{:.*}{unit}", decimals as usize, reading.value)
}

fn ring_progress_color<'a>(sensors: &SensorSnapshot, sensor_id: &str, normal: &'a str) -> &'a str {
    let high = sensors.get(sensor_id).is_some_and(|reading| {
        reading.category != crate::sensors::SensorCategory::Ai
            && matches!(reading.unit.as_str(), "%" | "°C")
            && reading.value > 90.0
    });
    if high {
        "#FF4D58"
    } else {
        normal
    }
}

fn layer_is_visible(layer: &Layer, sensors: &SensorSnapshot) -> bool {
    match layer {
        Layer::SensorValue { sensor_id, .. }
        | Layer::RingGauge { sensor_id, .. }
        | Layer::BarGauge { sensor_id, .. } => {
            !sensor_id.starts_with("ai.") || sensors.get(sensor_id).is_some()
        }
        Layer::Text { .. } => true,
    }
}

struct Backdrop {
    rect: Rect,
    radius: f32,
    color: Color,
}

impl Backdrop {
    fn path(&self) -> Option<tiny_skia::Path> {
        rounded_rect_path(
            self.rect.x(),
            self.rect.y(),
            self.rect.width(),
            self.rect.height(),
            self.radius,
        )
    }

    fn overlaps(&self, other: &Self) -> bool {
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
        | Layer::BarGauge {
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
    let radius = (height * 0.22)
        .clamp(7.0, 19.0)
        .min(width * 0.5)
        .min(height * 0.5);
    let [r, g, b, _] = parse_hex_color(color);
    let alpha = ((u16::from(opacity) * 255 + 50) / 100) as u8;
    Some(Backdrop {
        rect,
        radius,
        color: Color::from_rgba8(r, g, b, alpha),
    })
}

fn fill_backdrop_path(pixmap: &mut Pixmap, path: &tiny_skia::Path, color: Color) {
    let mut paint = Paint::default();
    paint.set_color(color);
    paint.anti_alias = true;
    pixmap.fill_path(path, &paint, FillRule::Winding, Transform::identity(), None);
}

/// Merge each connected set into one filled path. All contours wind in the same
/// direction, so overlap uses a single pass rather than accumulating opacity.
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
        let mut path = PathBuilder::new();
        while let Some(current) = pending.pop() {
            top = top.max(current);
            if let Some(contour) = plates[current].1.path() {
                path.push_path(&contour);
            }
            for (next, (_, candidate)) in plates.iter().enumerate() {
                if !visited[next] && plates[current].1.overlaps(candidate) {
                    visited[next] = true;
                    pending.push(next);
                }
            }
        }
        if let Some(path) = path.finish() {
            groups[plates[start].0] = Some((path, plates[top].1.color));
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
    draw_layer_content(pixmap, layer, sensors, |pixmap| {
        draw_widget_backdrop(pixmap, layer, sensors)
    });
}

fn draw_layer_content(
    pixmap: &mut Pixmap,
    layer: &Layer,
    sensors: &SensorSnapshot,
    draw_backdrop: impl Fn(&mut Pixmap),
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
            track_color,
            glass,
            ..
        } => {
            let val = sensors.value_of(sensor_id).unwrap_or(0.0);
            let pct = ((val - min_value) / (max_value - min_value).max(0.001)).clamp(0.0, 1.0);

            if *glass {
                let r_pad = *radius + *thickness * 0.9 + 10.0;
                draw_liquid_glass_disc(pixmap, *x, *y, r_pad);
            }

            draw_backdrop(pixmap);

            let (start_deg, sweep_deg) = match style {
                GaugeStyle::Circle => (-90.0f32, 360.0f32),
                GaugeStyle::Horseshoe => (145.0f32, 250.0f32), // open-bottom horseshoe arc
                GaugeStyle::Semi => (180.0f32, 180.0f32),      // top semicircle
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
                draw_arc(
                    pixmap,
                    *x,
                    *y,
                    *radius,
                    *thickness,
                    start_deg,
                    start_deg + sweep_deg * pct,
                    ring_progress_color(sensors, sensor_id, color),
                );
            }
            if let Some(reading) = sensors.get(sensor_id).filter(|_| *show_percent) {
                let text = if reading.unit == "°C" {
                    reading
                        .display_text
                        .clone()
                        .unwrap_or_else(|| format!("{:.0}{}", reading.value, reading.unit))
                } else {
                    format!("{:.0}%", pct * 100.0)
                };
                let inner = (*radius - *thickness * 0.5).max(0.0);
                let size = ring_font_size(*radius, *thickness, *font_size);
                draw_text_centered(
                    pixmap,
                    &text,
                    *x,
                    *y,
                    size,
                    font_family,
                    font_weight.unwrap_or(700),
                    color,
                );

                let caption = if label.trim().is_empty() {
                    &reading.name
                } else {
                    label
                };
                let preferred = (inner * 0.33).clamp(8.0, 24.0);
                let (width, _) =
                    layer_text_size(caption, font_family, font_weight.unwrap_or(600), preferred);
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
        Layer::BarGauge {
            sensor_id,
            x,
            y,
            width,
            height,
            min_value,
            max_value,
            color,
            track_color,
            glass,
            ..
        } => {
            let val = sensors.value_of(sensor_id).unwrap_or(0.0);
            let pct = ((val - min_value) / (max_value - min_value).max(0.001)).clamp(0.0, 1.0);

            if *glass {
                draw_liquid_glass_card(
                    pixmap,
                    *x - 10.0,
                    *y - 8.0,
                    *width + 20.0,
                    *height + 16.0,
                    (*height + 16.0) * 0.5,
                );
            }

            draw_backdrop(pixmap);
            fill_rounded_rect(pixmap, *x, *y, *width, *height, *height * 0.5, track_color);
            if pct > 0.005 {
                fill_rounded_rect(
                    pixmap,
                    *x,
                    *y,
                    (*width * pct).max(*height * 0.6),
                    *height,
                    *height * 0.5,
                    color,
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
            label_color,
            show_unit,
            decimals,
            quota_shape,
            show_percent,
            show_timer,
            paired_quota,
            concentric_quota,
            quota_outer_stroke,
            quota_inner_stroke,
            quota_inner_offset_y,
            quota_arc_gap,
            quota_radius,
            glass,
            ..
        } => {
            let text = sensor_text(sensors, sensor_id, *decimals, *show_unit);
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
            if shape == QuotaShape::Horseshoe {
                let cy = if *paired_quota { *y } else { center_y };
                if *glass {
                    draw_liquid_glass_disc(pixmap, *x, cy, radius + stroke);
                }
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
                    let outer = horseshoe_extent(radius, stroke, *glass, dial_font);
                    let (inner_radius, inner_stroke, inner_offset) = fit_weekly_center(
                        weekly_geometry,
                        outer,
                        pixmap.height() as f32 - 2.0 * backdrop_padding(layer),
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
                draw_text_centered(
                    pixmap,
                    label,
                    *x,
                    cy - radius * 0.46,
                    dial_label,
                    font_family,
                    600,
                    label_color,
                );
                draw_quota_values(
                    pixmap,
                    sensors,
                    sensor_id,
                    &text,
                    *x,
                    cy,
                    dial_font * 0.9,
                    font_family,
                    *font_weight,
                    color,
                    fraction,
                    *show_percent,
                    false,
                );
                if *show_timer {
                    let timer = text
                        .split_once(" · ")
                        .map(|(_, time)| time)
                        .or_else(|| sensor_id.ends_with("reset").then_some(text.as_str()));
                    if let Some(timer) = timer {
                        draw_text_centered(
                            pixmap,
                            timer,
                            *x,
                            cy + radius * 0.44,
                            dial_font * 0.52,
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
                    if *glass {
                        draw_liquid_glass_disc(pixmap, *x, center_y, r + stroke);
                    }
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
                    if *glass {
                        draw_liquid_glass_card(pixmap, left, top, w, h, 18.0);
                    }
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

            if shape == QuotaShape::Ring {
                draw_quota_values(
                    pixmap,
                    sensors,
                    sensor_id,
                    &text,
                    *x,
                    center_y,
                    dial_font,
                    font_family,
                    *font_weight,
                    color,
                    fraction,
                    *show_percent,
                    *show_timer,
                );
            } else {
                draw_text_centered(
                    pixmap,
                    &text,
                    *x,
                    *y,
                    *font_size,
                    font_family,
                    *font_weight,
                    color,
                );
            }
            if !label.is_empty() {
                draw_text_centered(
                    pixmap,
                    label,
                    *x,
                    if shape == QuotaShape::Ring {
                        center_y + dial_font * 0.83
                    } else {
                        *y + *font_size * 0.62 * direction
                    },
                    label_size,
                    font_family,
                    400,
                    label_color,
                );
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
            glass,
            ..
        } => {
            let (tw, th) = load_font(font_family, *font_weight)
                .map(|f| measure_text(content, &f, *font_size))
                .unwrap_or(((content.len() as f32) * (*font_size * 0.56), *font_size));
            let card_w = tw + 30.0;
            let card_h = th + 20.0;

            if *glass {
                draw_liquid_glass_card(
                    pixmap,
                    *x - card_w * 0.5,
                    *y - card_h * 0.5,
                    card_w,
                    card_h,
                    16.0,
                );
            }
            draw_backdrop(pixmap);
            draw_text_centered(
                pixmap,
                content,
                *x,
                *y,
                *font_size,
                font_family,
                *font_weight,
                color,
            );
        }
    }
}

/// Renders an Apple iOS 26-inspired Liquid Glass frosted pill/card right onto the LCD frame:
/// blurs the background pixels inside the rounded rect, applies translucent tint + top specular rim.
fn draw_liquid_glass_card(pixmap: &mut Pixmap, x: f32, y: f32, w: f32, h: f32, radius: f32) {
    frost_region(pixmap, x, y, w, h, radius, false);
    fill_rounded_rect(pixmap, x, y, w, h, radius, "#1A223258");
    stroke_rounded_rect(pixmap, x, y, w, h, radius, 1.5, "#FFFFFF44");
}

/// Renders a circular Liquid Glass frosted disc behind ring/horseshoe gauges on the LCD.
fn draw_liquid_glass_disc(pixmap: &mut Pixmap, cx: f32, cy: f32, radius: f32) {
    frost_region(
        pixmap,
        cx - radius,
        cy - radius,
        radius * 2.0,
        radius * 2.0,
        radius,
        true,
    );
    if let Some(path) = PathBuilder::from_circle(cx, cy, radius) {
        let paint = paint_from_hex("#161E2E52");
        pixmap.fill_path(
            &path,
            &paint,
            FillRule::Winding,
            Transform::identity(),
            None,
        );
        let rim = paint_from_hex("#FFFFFF40");
        let stroke = Stroke {
            width: 1.5,
            ..Stroke::default()
        };
        pixmap.stroke_path(&path, &rim, &stroke, Transform::identity(), None);
    }
}

/// Fast separable box blur inside a rounded rectangle or circle for real frosted-glass look on LCD.
fn frost_region(pixmap: &mut Pixmap, x: f32, y: f32, w: f32, h: f32, radius: f32, circle: bool) {
    let pw = pixmap.width() as i32;
    let ph = pixmap.height() as i32;
    let x0 = (x.floor() as i32).clamp(0, pw - 1);
    let y0 = (y.floor() as i32).clamp(0, ph - 1);
    let x1 = ((x + w).ceil() as i32).clamp(0, pw);
    let y1 = ((y + h).ceil() as i32).clamp(0, ph);
    if x1 <= x0 + 2 || y1 <= y0 + 2 {
        return;
    }

    let rw = (x1 - x0) as usize;
    let rh = (y1 - y0) as usize;
    let src = pixmap.data();
    let mut tmp = vec![0u8; rw * rh * 4];
    let blur_r = 5i32;

    // Horizontal pass
    for ry in 0..rh {
        let py = y0 + ry as i32;
        for rx in 0..rw {
            let px = x0 + rx as i32;
            let (mut r, mut g, mut b, mut cnt) = (0u32, 0u32, 0u32, 0u32);
            for dx in -blur_r..=blur_r {
                let sx = (px + dx).clamp(0, pw - 1) as usize;
                let idx = (py as usize * pw as usize + sx) * 4;
                r += src[idx] as u32;
                g += src[idx + 1] as u32;
                b += src[idx + 2] as u32;
                cnt += 1;
            }
            let o = (ry * rw + rx) * 4;
            tmp[o] = (r / cnt) as u8;
            tmp[o + 1] = (g / cnt) as u8;
            tmp[o + 2] = (b / cnt) as u8;
            tmp[o + 3] = 255;
        }
    }

    // Vertical pass + rounded/circular mask writeback
    let cx = x + w * 0.5;
    let cy = y + h * 0.5;
    let rad_sq = radius * radius;
    let dst = pixmap.data_mut();

    for ry in 0..rh {
        let py = y0 + ry as i32;
        for rx in 0..rw {
            let px = x0 + rx as i32;
            let dx = (px as f32 + 0.5 - cx).abs();
            let dy = (py as f32 + 0.5 - cy).abs();
            let (dx, dy) = if circle {
                (dx, dy)
            } else {
                (
                    (dx - w * 0.5 + radius).max(0.0),
                    (dy - h * 0.5 + radius).max(0.0),
                )
            };
            if dx * dx + dy * dy > rad_sq {
                continue;
            }
            let (mut r, mut g, mut b, mut cnt) = (0u32, 0u32, 0u32, 0u32);
            for dy in -blur_r..=blur_r {
                let sy = (ry as i32 + dy).clamp(0, rh as i32 - 1) as usize;
                let o = (sy * rw + rx) * 4;
                r += tmp[o] as u32;
                g += tmp[o + 1] as u32;
                b += tmp[o + 2] as u32;
                cnt += 1;
            }
            let idx = (py as usize * pw as usize + px as usize) * 4;
            // Slight bright glass lift
            dst[idx] = ((r / cnt) + 12).min(255) as u8;
            dst[idx + 1] = ((g / cnt) + 14).min(255) as u8;
            dst[idx + 2] = ((b / cnt) + 18).min(255) as u8;
        }
    }
}

fn paint_from_hex(hex: &str) -> Paint<'static> {
    let [r, g, b, a] = parse_hex_color(hex);
    let mut paint = Paint::default();
    paint.set_color(Color::from_rgba8(r, g, b, a));
    paint.anti_alias = true;
    paint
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

#[expect(
    clippy::too_many_arguments,
    reason = "drawing primitive with explicit geometry and stroke"
)]
fn stroke_rounded_rect(
    pixmap: &mut Pixmap,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    r: f32,
    width: f32,
    hex: &str,
) {
    if let Some(path) = rounded_rect_path(x, y, w, h, r) {
        let paint = paint_from_hex(hex);
        let stroke = Stroke {
            width,
            ..Stroke::default()
        };
        pixmap.stroke_path(&path, &paint, &stroke, Transform::identity(), None);
    }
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
        let paint = paint_from_hex(hex);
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
            theme.layers = vec![layer];
            let frame = compose_frame(&bg, 320, 240, &theme, &sensors).unwrap();
            assert!(frame.pixels().any(|pixel| pixel[1] > 170));
            for (px, py, pixel) in frame.enumerate_pixels() {
                if px == 0 || px == 319 || py == 0 || py == 239 {
                    assert_eq!(
                        *pixel,
                        bg[(px, py)],
                        "widget touched the border at {px},{py}"
                    );
                }
            }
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
        assert_eq!(
            (plate_left, plate_top, plate_width, plate_height),
            (left - 5.0, top - 5.0, width + 10.0, height + 10.0)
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
        assert_eq!(edge_pixels.pixel(140, 238).unwrap().alpha(), 102);
        assert_eq!(edge_pixels.pixel(140, 239).unwrap().alpha(), 0);
        assert_eq!(pixels.pixel(140, 200).unwrap().alpha(), 0);
        let mut transparent = data;
        transparent["backdrop_opacity"] = 0.into();
        let layer = serde_json::from_value(transparent).unwrap();
        let mut pixels = Pixmap::new(280, 240).unwrap();
        draw_widget_backdrop(&mut pixels, &layer, &sensors);
        assert!(pixels.pixels().iter().all(|pixel| pixel.alpha() == 0));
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

        let plate = |x, y| Backdrop {
            rect: Rect::from_xywh(x, y, 40.0, 40.0).unwrap(),
            radius: 15.0,
            color: Color::WHITE,
        };
        assert!(!plate(0.0, 0.0).overlaps(&plate(38.0, 38.0)));
        assert!(plate(0.0, 0.0).overlaps(&plate(31.0, 31.0)));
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
