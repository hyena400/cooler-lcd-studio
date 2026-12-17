use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};

use ab_glyph::{Font, FontArc, Glyph, PxScale, Rect, ScaleFont};
use tiny_skia::Pixmap;

use crate::render::contrast::parse_hex_color;

static FONT_CACHE: OnceLock<Mutex<HashMap<String, FontArc>>> = OnceLock::new();

/// Resolves a `(font_family, weight)` pair into a cached `FontArc` from `C:\Windows\Fonts`.
pub fn load_font(family: &str, weight: u16) -> Option<FontArc> {
    let key = format!("{family}:{weight}");
    let cache = FONT_CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    if let Ok(guard) = cache.lock() {
        if let Some(f) = guard.get(&key) {
            return Some(f.clone());
        }
    }

    let candidates = font_file_candidates(family, weight);
    let fonts_dir = PathBuf::from(r"C:\Windows\Fonts");

    for file_name in candidates {
        let path = fonts_dir.join(file_name);
        if let Ok(bytes) = fs::read(&path) {
            if let Ok(font) = FontArc::try_from_vec(bytes) {
                if let Ok(mut guard) = cache.lock() {
                    guard.insert(key, font.clone());
                }
                return Some(font);
            }
        }
    }
    None
}

fn font_file_candidates(family: &str, weight: u16) -> Vec<&'static str> {
    let bold = weight >= 600;
    let light = weight <= 350;
    match family {
        "bahnschrift" => vec!["bahnschrift.ttf", "segoeuib.ttf", "segoeui.ttf"],
        "consolas" => {
            if bold {
                vec!["consolab.ttf", "consola.ttf", "segoeuib.ttf"]
            } else {
                vec!["consola.ttf", "segoeui.ttf"]
            }
        }
        "arial" => {
            if bold {
                vec!["arialbd.ttf", "arial.ttf", "segoeuib.ttf"]
            } else {
                vec!["arial.ttf", "segoeui.ttf"]
            }
        }
        "calibri" => {
            if bold {
                vec!["calibrib.ttf", "calibri.ttf"]
            } else if light {
                vec!["calibril.ttf", "calibri.ttf"]
            } else {
                vec!["calibri.ttf", "segoeui.ttf"]
            }
        }
        "georgia" => {
            if bold {
                vec!["georgiab.ttf", "georgia.ttf"]
            } else {
                vec!["georgia.ttf", "segoeui.ttf"]
            }
        }
        "impact" => vec!["impact.ttf", "arialbd.ttf", "segoeuib.ttf"],
        _ => {
            // segoe_ui default
            if bold {
                vec!["segoeuib.ttf", "seguisb.ttf", "segoeui.ttf", "arialbd.ttf"]
            } else if light {
                vec!["segoeuil.ttf", "segoeuisl.ttf", "segoeui.ttf"]
            } else {
                vec!["segoeui.ttf", "arial.ttf"]
            }
        }
    }
}

/// Measures text width and height for layout/backdrop sizing.
pub fn measure_text(text: &str, font: &FontArc, font_size: f32) -> (f32, f32) {
    let scale = PxScale::from(font_size.max(8.0));
    let scaled = font.as_scaled(scale);
    let mut width = 0.0f32;
    let mut prev = None;
    for ch in text.chars() {
        let gid = font.glyph_id(ch);
        if let Some(p) = prev {
            width += scaled.kern(p, gid);
        }
        width += scaled.h_advance(gid);
        prev = Some(gid);
    }
    let height = scaled.ascent() - scaled.descent();
    (width.max(1.0), height.max(font_size * 0.8))
}

fn centered_glyphs<'a>(
    text: &'a str,
    font: &'a FontArc,
    font_size: f32,
    cx: f32,
    cy: f32,
) -> impl Iterator<Item = Glyph> + 'a {
    let scale = PxScale::from(font_size.max(8.0));
    let scaled = font.as_scaled(scale);
    let (width, _) = measure_text(text, font, font_size);
    let baseline_y = (cy + (scaled.ascent() + scaled.descent()) * 0.5).round();
    let mut cursor_x = (cx - width * 0.5).round();
    let mut prev = None;
    text.chars().map(move |ch| {
        let id = font.glyph_id(ch);
        if let Some(previous) = prev {
            cursor_x += scaled.kern(previous, id);
        }
        let glyph = id.with_scale_and_position(scale, ab_glyph::point(cursor_x, baseline_y));
        cursor_x += scaled.h_advance(id);
        prev = Some(id);
        glyph
    })
}

pub(super) fn centered_text_bounds(
    text: &str,
    font: &FontArc,
    font_size: f32,
    cy: f32,
) -> Option<Rect> {
    centered_glyphs(text, font, font_size, 0.0, cy)
        .filter_map(|glyph| font.outline_glyph(glyph))
        .map(|glyph| glyph.px_bounds())
        .reduce(|a, b| Rect {
            min: ab_glyph::point(a.min.x.min(b.min.x), a.min.y.min(b.min.y)),
            max: ab_glyph::point(a.max.x.max(b.max.x), a.max.y.max(b.max.y)),
        })
}

const LINEAR_STEPS: usize = 4095;

struct TextColorLut {
    linear: [f32; 256],
    srgb: [u8; LINEAR_STEPS + 1],
}

impl TextColorLut {
    fn shared() -> &'static Self {
        static LUT: OnceLock<TextColorLut> = OnceLock::new();
        LUT.get_or_init(|| Self {
            linear: std::array::from_fn(|value| {
                let srgb = value as f32 / 255.0;
                if srgb <= 0.04045 {
                    srgb / 12.92
                } else {
                    ((srgb + 0.055) / 1.055).powf(2.4)
                }
            }),
            srgb: std::array::from_fn(|value| {
                let linear = value as f32 / LINEAR_STEPS as f32;
                let srgb = if linear <= 0.003_130_8 {
                    linear * 12.92
                } else {
                    1.055 * linear.powf(1.0 / 2.4) - 0.055
                };
                (srgb * 255.0).round() as u8
            }),
        })
    }

    fn blend(&self, background: u8, foreground_linear: f32, alpha: f32) -> u8 {
        let background_linear = self.linear[background as usize];
        let linear =
            (background_linear + (foreground_linear - background_linear) * alpha).clamp(0.0, 1.0);
        self.srgb[(linear * LINEAR_STEPS as f32).round() as usize]
    }
}

/// Draws crisp antialiased TrueType text centered at `(cx, cy)` onto a premultiplied `tiny_skia::Pixmap`.
#[expect(
    clippy::too_many_arguments,
    reason = "drawing primitive with explicit font and position"
)]
pub fn draw_text_centered(
    pixmap: &mut Pixmap,
    text: &str,
    cx: f32,
    cy: f32,
    font_size: f32,
    family: &str,
    weight: u16,
    hex_color: &str,
) {
    draw_text_centered_faded(
        pixmap, text, cx, cy, font_size, family, weight, hex_color, None,
    );
}

#[expect(
    clippy::too_many_arguments,
    reason = "drawing primitive with explicit font, position and optional glyph opacity"
)]
pub(super) fn draw_text_centered_faded(
    pixmap: &mut Pixmap,
    text: &str,
    cx: f32,
    cy: f32,
    font_size: f32,
    family: &str,
    weight: u16,
    hex_color: &str,
    faded: Option<(char, f32)>,
) {
    draw_text_centered_styled(
        pixmap, text, cx, cy, font_size, family, weight, hex_color, None, faded,
    );
}

#[expect(
    clippy::too_many_arguments,
    reason = "text rendering primitive with optional gradient and character fade"
)]
pub(super) fn draw_text_centered_styled(
    pixmap: &mut Pixmap,
    text: &str,
    cx: f32,
    cy: f32,
    font_size: f32,
    family: &str,
    weight: u16,
    hex_color: &str,
    hex_end: Option<&str>,
    faded: Option<(char, f32)>,
) {
    let Some(font) = load_font(family, weight) else {
        return;
    };

    let [cr, cg, cb, ca] = parse_hex_color(hex_color);
    let end_rgba = hex_end
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(parse_hex_color);
    let rgb = [cr, cg, cb];
    let color_alpha = ca as f32 / 255.0;
    let lut = TextColorLut::shared();
    let linear = rgb.map(|channel| lut.linear[channel as usize]);
    let (total_w, _) = measure_text(text, &font, font_size);
    let grad_left = cx - total_w * 0.5;
    let grad_span = total_w.max(1.0);

    let pw = pixmap.width() as i32;
    let ph = pixmap.height() as i32;
    let data = pixmap.data_mut();

    for (glyph, ch) in centered_glyphs(text, &font, font_size, cx, cy).zip(text.chars()) {
        let opacity = faded
            .filter(|(character, _)| *character == ch)
            .map_or(1.0, |(_, alpha)| alpha);
        if opacity <= 0.0 {
            continue;
        }
        if let Some(outlined) = font.outline_glyph(glyph) {
            let bounds = outlined.px_bounds();
            outlined.draw(|gx, gy, cov| {
                let alpha = (cov * color_alpha * opacity).clamp(0.0, 1.0);
                if alpha <= 0.005 {
                    return;
                }
                let px = bounds.min.x as i32 + gx as i32;
                let py = bounds.min.y as i32 + gy as i32;
                if px < 0 || py < 0 || px >= pw || py >= ph {
                    return;
                }
                let (px_rgb, px_linear) = if let Some([er, eg, eb, _]) = end_rgba {
                    let t = ((px as f32 - grad_left) / grad_span).clamp(0.0, 1.0);
                    let r = (cr as f32 + (er as f32 - cr as f32) * t).round() as u8;
                    let g = (cg as f32 + (eg as f32 - cg as f32) * t).round() as u8;
                    let b = (cb as f32 + (eb as f32 - cb as f32) * t).round() as u8;
                    let c = [r, g, b];
                    (c, c.map(|channel| lut.linear[channel as usize]))
                } else {
                    (rgb, linear)
                };
                let idx = ((py as usize) * (pw as usize) + (px as usize)) * 4;
                let pixel = &mut data[idx..idx + 4];
                if pixel[3] == 255 {
                    // Linear-light blending keeps light, thin strokes visible on dark video.
                    for (dst, src) in pixel[..3].iter_mut().zip(px_linear) {
                        *dst = lut.blend(*dst, src, alpha);
                    }
                } else {
                    // The transparent mask used for layer bounds still needs premultiplied RGBA.
                    let inv = 1.0 - alpha;
                    for (dst, src) in pixel[..3].iter_mut().zip(px_rgb) {
                        *dst = (src as f32 * alpha + *dst as f32 * inv).round() as u8;
                    }
                    pixel[3] = (255.0 * alpha + pixel[3] as f32 * inv).round() as u8;
                }
            });
        }
    }
}
