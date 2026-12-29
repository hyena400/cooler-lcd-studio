use super::*;
use crate::theme::{Instrument, InstrumentShape::*};
use std::f32::consts::{PI, TAU};

pub(super) fn size(i: &Instrument) -> (f32, f32) {
    (i.width.clamp(1., 4096.), i.height.clamp(1., 4096.))
}

type Point = (f32, f32);
fn polar(x: f32, y: f32, r: f32, a: f32) -> Point {
    (x + r * a.cos(), y + r * a.sin())
}

struct Brush<'a> {
    pix: &'a mut Pixmap,
    color: &'a str,
    end: Option<&'a str>,
    family: &'a str,
    weight: u16,
    left: f32,
    width: f32,
}
impl Brush<'_> {
    fn path(&mut self, pts: &[Point], color: &str, width: f32) {
        if pts.len() < 2 {
            return;
        }
        let mut b = PathBuilder::new();
        b.move_to(pts[0].0, pts[0].1);
        for &(x, y) in &pts[1..] {
            b.line_to(x, y);
        }
        if width == 0. {
            b.close();
        }
        let Some(p) = b.finish() else { return };
        let paint = paint_gradient_or_hex(
            color,
            if color == self.color { self.end } else { None },
            self.left,
            0.,
            self.left + self.width,
            0.,
        );
        if width == 0. {
            self.pix
                .fill_path(&p, &paint, FillRule::Winding, Transform::identity(), None);
        } else {
            let stroke = Stroke {
                width: width.max(0.5),
                line_cap: LineCap::Round,
                line_join: tiny_skia::LineJoin::Round,
                ..Default::default()
            };
            self.pix
                .stroke_path(&p, &paint, &stroke, Transform::identity(), None);
        }
    }
    fn line(&mut self, a: Point, b: Point, width: f32, color: &str) {
        self.path(&[a, b], color, width)
    }
    fn dot(&mut self, x: f32, y: f32, r: f32, color: &str) {
        if let Some(path) = PathBuilder::from_circle(x, y, r) {
            self.pix.fill_path(
                &path,
                &paint_from_hex(color),
                FillRule::Winding,
                Transform::identity(),
                None,
            );
        }
    }
    fn text(&mut self, s: &str, pos: Point, font: f32, space: Point, color: &str) {
        if s.is_empty() || font <= 0. {
            return;
        }
        let (w, h) = layer_text_size(s, self.family, self.weight, font);
        let scale = (space.0 / w.max(1.)).min(space.1 / h.max(1.)).min(1.);
        draw_text_centered_styled(
            self.pix,
            s,
            pos.0,
            pos.1,
            font * scale,
            self.family,
            self.weight,
            color,
            None,
            None,
        );
    }
    // Trim by physical length so straight edges and rounded corners advance at the same speed.
    fn progress(&mut self, pts: &[Point], t: f32, p: f32, track: &str) {
        self.path(pts, track, t);
        if p <= 0. {
            return;
        }
        let len = |v: &[Point]| (v[1].0 - v[0].0).hypot(v[1].1 - v[0].1);
        let mut rem = pts.windows(2).map(len).sum::<f32>() * p;
        let mut part = vec![pts[0]];
        for v in pts.windows(2) {
            let d = len(v);
            if d > rem {
                part.push((
                    v[0].0 + (v[1].0 - v[0].0) * rem / d,
                    v[0].1 + (v[1].1 - v[0].1) * rem / d,
                ));
                break;
            }
            part.push(v[1]);
            rem -= d;
        }
        self.path(&part, self.color, t);
    }
}

pub(super) fn draw(
    pix: &mut Pixmap,
    layer: &Layer,
    i: &Instrument,
    sensors: &SensorSnapshot,
    p: f32,
    fg: &str,
    end: Option<&str>,
) {
    let Layer::RingGauge {
        x,
        y,
        sensor_id,
        track_color: track,
        show_percent,
        label,
        font_family,
        font_weight,
        min_value,
        max_value,
        ..
    } = layer
    else {
        return;
    };
    let (x, cy) = (*x, *y);
    let (w, full) = size(i);
    let mut b = Brush {
        pix,
        color: fg,
        end,
        family: font_family,
        weight: font_weight.unwrap_or(700),
        left: x - w / 2.,
        width: w,
    };
    let text = &i.text_color;
    let font = i.text_size.clamp(4., 144.);
    let label = label.trim();
    let caption = i.show_label && !label.is_empty() && i.shape != Card;
    let pad = if caption {
        (font * 0.68).min(full * 0.24)
    } else {
        0.
    };
    let (h, y) = (full - pad, cy + pad / 2.);
    let (l, top) = (x - w / 2., y - h / 2.);
    if caption {
        b.text(
            label,
            (x, top - pad / 2.),
            pad,
            (w * 0.96, pad * 0.92),
            text,
        );
    }
    let d = w.min(h);
    let t = i.stroke.clamp(0.6, (d * 0.18).max(0.6));
    let n = i.detail as usize;
    let value = if *show_percent {
        sensors
            .get(sensor_id)
            .map(ring_readout)
            .unwrap_or_else(|| "—".into())
    } else {
        String::new()
    };
    let graph = |count: usize| {
        let samples = sensors
            .history
            .get(sensor_id)
            .map(Vec::as_slice)
            .unwrap_or_default();
        let start = samples.len().saturating_sub(count);
        samples[start..]
            .iter()
            .map(|v| ((v - min_value) / (max_value - min_value).max(0.001)).clamp(0., 1.))
            .collect::<Vec<_>>()
    };
    match i.shape {
        Speedometer => {
            let r = ((w - t) / 2.).min(h * 0.66 - t / 2.);
            let base = top + h * 0.66;
            draw_arc(b.pix, x, base, r, t, 180., 360., track);
            if p > 0. {
                draw_arc_gradient(b.pix, x, base, r, t, 180., 180. + 180. * p, fg, end);
            }
            let count = n.clamp(4, 32);
            for j in 0..=count {
                let a = PI * (1. + j as f32 / count as f32);
                b.line(
                    polar(x, base, r * if j % 4 == 0 { 0.64 } else { 0.74 }, a),
                    polar(x, base, r * 0.89, a),
                    r * 0.025,
                    text,
                );
            }
            b.line(
                (x, base),
                polar(x, base, r * 0.98, PI * (1. + p)),
                r * 0.05,
                text,
            );
            b.dot(x, base, r * 0.105, text);
            b.dot(x, base, r * 0.08, track);
            b.text(
                &value,
                (x, top + h * 0.855),
                font,
                (w * 0.85, h * 0.25),
                text,
            );
        }
        Dual | Ticks => {
            let r = (d - t) / 2.;
            if i.shape == Dual {
                let sec = sensors.get(&i.second_id);
                let q = sec.map_or(0., |s| (s.value / i.second_max.max(1.)).clamp(0., 1.));
                let gap = (n as f32).min((r - t) * 0.45);
                let inner = r - t - gap;
                for (radius, f, col) in [(r, p, fg), (inner, q, i.second_color.as_str())] {
                    draw_arc(b.pix, x, y, radius, t, -90., 270., track);
                    if f > 0. {
                        draw_arc_gradient(
                            b.pix,
                            x,
                            y,
                            radius,
                            t,
                            -90.,
                            -90. + 360. * f,
                            col,
                            if radius == r { end } else { None },
                        );
                    }
                }
                let room = inner - t / 2.;
                b.text(
                    &value,
                    (x, y - room * 0.31),
                    font,
                    (room * 1.65, room * 0.59),
                    text,
                );
                if *show_percent {
                    let s = sec.map(ring_readout).unwrap_or_else(|| "—".into());
                    b.text(
                        &s,
                        (x, y + room * 0.36),
                        font * 0.76,
                        (room * 1.55, room * 0.48),
                        &i.second_color,
                    );
                }
            } else {
                let count = n.clamp(8, 72);
                for j in 0..count {
                    let a = TAU * (j as f32 / count as f32 - 0.25);
                    b.line(
                        polar(x, y, r * 0.78, a),
                        polar(x, y, r, a),
                        t,
                        if j < (count as f32 * p).round() as usize {
                            fg
                        } else {
                            track
                        },
                    );
                }
                b.text(&value, (x, y), font, (r * 1.3, r * 0.9), text);
            }
        }
        Column | Thermometer => {
            let tube = i.shape == Thermometer;
            let cx = l + w * 0.18;
            let r = d * if tube { 0.079 } else { 0.1 };
            let a = top + r + 0.03 * h;
            let z = top + h - if tube { r * 1.8 } else { r + 0.03 * h };
            let rim = t.min(r * 0.65);
            b.line((cx, a), (cx, z), 2. * r, text);
            b.line((cx, a), (cx, z), 2. * r - rim, track);
            if p > 0. {
                b.line((cx, z), (cx, z - (z - a) * p), 2. * r - rim, fg);
            }
            if tube {
                b.dot(cx, z, r * 1.75, text);
                b.dot(cx, z, r * 1.75 - rim / 2., fg);
            }
            if n > 0 {
                for j in 0..=n {
                    let yy = a + (z - a) * j as f32 / n as f32;
                    b.line(
                        (l + w * 0.34, yy),
                        (l + w * if j % 2 == 0 { 0.41 } else { 0.38 }, yy),
                        d * 0.009,
                        text,
                    );
                }
            }
            b.text(&value, (l + w * 0.71, y), font, (w * 0.54, h * 0.65), text);
        }
        Equalizer | Honeycomb | Matrix => {
            let count = n.clamp(4, 28);
            let header = if *show_percent { h * 0.36 } else { 0. };
            let dx = w / count as f32;
            let gh = h - header;
            b.text(
                &value,
                (x, top + header * 0.43),
                font,
                (w, header * 0.81),
                text,
            );
            if i.shape == Equalizer {
                let vals = graph(count);
                let stroke = t.min(dx * 0.93);
                for j in 0..count {
                    let cx = l + dx * (j as f32 + 0.5);
                    let q = vals
                        .get((j + vals.len()).saturating_sub(count))
                        .copied()
                        .unwrap_or(p);
                    let start = top + h - stroke / 2.;
                    b.line((cx, start), (cx, start - gh + stroke), stroke, track);
                    if q > 0. {
                        b.line((cx, start), (cx, start - (gh - stroke) * q), stroke, fg);
                    }
                }
            } else {
                let hex = i.shape == Honeycomb;
                let rows = (gh / dx * if hex { 1.14 } else { 1. })
                    .round()
                    .clamp(1., 14.) as usize;
                let dy = gh / rows as f32;
                let dx = w / (count as f32 + if hex { 0.5 } else { 0. });
                let r = (dx.min(dy) * 0.5 - t * 0.25).max(0.7);
                for j in 0..count {
                    for k in 0..rows {
                        let cx =
                            l + dx * (j as f32 + 0.5 + if hex && k % 2 == 1 { 0.5 } else { 0. });
                        let cy = top + header + dy * (k as f32 + 0.5);
                        let col = if j * rows + k < ((count * rows) as f32 * p).round() as usize {
                            fg
                        } else {
                            track
                        };
                        if hex {
                            let points = std::array::from_fn::<_, 6, _>(|v| {
                                polar(cx, cy, r, TAU * (v as f32 / 6. - 0.25))
                            });
                            b.path(&points, col, 0.);
                        } else {
                            b.dot(cx, cy, r, col);
                        }
                    }
                }
            }
        }
        Wave => {
            let r = (d - t) / 2.;
            b.dot(x, y, r, track);
            let phase = anim_seconds() * 2.;
            if p > 0. {
                for layer in 0..2 {
                    let mut points = Vec::with_capacity(130);
                    for j in 0..=64 {
                        let u = j as f32 / 32. - 1.;
                        let bound = (1. - u * u).max(0.).sqrt();
                        let amp = (n.min(15) as f32 * 0.02).min(p.min(1. - p));
                        let v = 1. - 2. * p + amp * (u * 4. + phase + layer as f32 * 2.).sin();
                        points.push((x + r * u, y + r * v.clamp(-bound, bound)));
                    }
                    for j in (0..=64).rev() {
                        let u = j as f32 / 32. - 1.;
                        points.push((x + r * u, y + r * (1. - u * u).max(0.).sqrt()));
                    }
                    let fill = lerp_hex_color(
                        fg,
                        if layer == 0 { "#FFFFFF" } else { "#002733" },
                        if layer == 0 { 0.32 } else { 0.38 },
                    );
                    b.path(&points, &fill, 0.);
                }
            }
            draw_arc(b.pix, x, y, r, t, 0., 360., fg);
            b.text(&value, (x, y), font, (d * 0.78, h * 0.44), text);
        }
        Split => {
            let yy = if *show_percent { top + h * 0.72 } else { y };
            let len = (w - t) / 2.;
            b.line((x - len, yy), (x + len, yy), t, track);
            if p > 0. {
                b.line((x - len * p, yy), (x + len * p, yy), t, fg);
            }
            if n > 0 {
                let a = (t / 2. + n as f32).min(h * 0.25);
                b.line((x, yy - a), (x, yy + a), 2., text);
            }
            b.text(&value, (x, top + h * 0.25), font, (w * 0.9, h * 0.42), text);
        }
        Led => {
            let number = sensors
                .get(sensor_id)
                .map(|s| format!("{:.0}", s.value))
                .unwrap_or_else(|| "-".into());
            let unit = sensors.get(sensor_id).map_or("", |s| s.unit.as_str());
            let count = number.len() as f32;
            let unit_w = if unit.is_empty() { 0. } else { 0.7 };
            let gap = (n.min(10) as f32).min(w / (count + 1.) * 0.35);
            let height = font
                .min(h * 0.95)
                .min((w - gap * count) / (count * 0.62 + unit_w));
            let dx = height * 0.62;
            let start = x - ((dx + gap) * count + height * unit_w) / 2.;
            let thick = t.min(height * 0.14);
            for (j, ch) in number.chars().enumerate() {
                let mask = ch.to_digit(10).map_or(64, |idx| {
                    [63, 6, 91, 79, 102, 109, 125, 7, 127, 111][idx as usize]
                });
                let a = start + j as f32 * (dx + gap) + thick / 2.;
                let z = a + dx - thick;
                let top = y - (height - thick) / 2.;
                let bot = y + (height - thick) / 2.;
                let g = thick * 0.72;
                let segs = [
                    ((a + g, top), (z - g, top)),
                    ((z, top + g), (z, y - g)),
                    ((z, y + g), (z, bot - g)),
                    ((a + g, bot), (z - g, bot)),
                    ((a, y + g), (a, bot - g)),
                    ((a, top + g), (a, y - g)),
                    ((a + g, y), (z - g, y)),
                ];
                for (idx, (a, z)) in segs.into_iter().enumerate() {
                    b.line(a, z, thick, if mask & (1 << idx) != 0 { fg } else { track });
                }
            }
            b.text(
                unit,
                (start + count * (dx + gap) + height * unit_w / 2., y),
                height * 0.75,
                (height * unit_w, h * 0.8),
                fg,
            );
        }
        Perimeter | Corner => {
            let rx = (w - t) / 2.;
            let ry = (h - t) / 2.;
            let r = (n as f32).min(rx.min(ry));
            let mut pts = vec![];
            let corner = i.shape == Corner;
            let sx = if corner && i.corner & 1 != 0 { -1. } else { 1. };
            let sy = if corner && i.corner >= 2 { -1. } else { 1. };
            if corner {
                pts.push((x - sx * rx, y + sy * ry));
            }
            const STEPS: usize = 12;
            for (j, (a, z)) in [(-1., -1.), (1., -1.), (1., 1.), (-1., 1.)]
                .into_iter()
                .enumerate()
            {
                if corner && j > 0 {
                    break;
                }
                for k in 0..=STEPS {
                    let angle = PI + PI / 2. * (j as f32 + k as f32 / STEPS as f32);
                    let (u, v) = polar(a * (rx - r), z * (ry - r), r, angle);
                    pts.push((x + sx * u, y + sy * v));
                }
            }
            if corner {
                pts.push((x + sx * rx, y - sy * ry));
            } else {
                // Begin at the bottom edge and follow the left side up, like the reference.
                pts.rotate_left(3 * (STEPS + 1));
                pts.insert(0, (x + rx * 0.45, y + ry));
                pts.push(pts[0]);
            }
            b.progress(&pts, t, p, track);
            let offset = if corner { 0.19 } else { 0. };
            b.text(
                &value,
                (x + sx * w * offset, y + sy * h * offset),
                font,
                (w * if corner { 0.58 } else { 0.76 }, h * 0.48),
                text,
            );
        }
        Chip => {
            let s = w.min(if *show_percent { h * 0.73 } else { h });
            let mid = top + s / 2.;
            let half = s * 0.34;
            let count = n.clamp(2, 8);
            for j in 0..count {
                let pos = half * ((2. * j as f32 + 1.) / count as f32 - 1.);
                for sign in [-1., 1.] {
                    let end = sign * (s - t) / 2.;
                    b.line((x + pos, mid + sign * half), (x + pos, mid + end), t, text);
                    b.line((x + sign * half, mid + pos), (x + end, mid + pos), t, text);
                }
            }
            let side = 2. * half;
            fill_rounded_rect(b.pix, x - half, mid - half, side, side, s * 0.05, text);
            let inside = half - t.min(half * 0.4);
            fill_rounded_rect(
                b.pix,
                x - inside,
                mid - inside,
                inside * 2.,
                inside * 2.,
                s * 0.03,
                track,
            );
            if p > 0. {
                fill_rounded_rect(
                    b.pix,
                    x - inside,
                    mid + inside - 2. * inside * p,
                    2. * inside,
                    2. * inside * p,
                    s * 0.02,
                    fg,
                );
            }
            b.text(&value, (x, top + h * 0.865), font, (w, h * 0.23), text);
        }
        Card => {
            fill_rounded_rect(b.pix, l, top, w, h, d * 0.11, track);
            let icon = widget_icon_kind(sensors, sensor_id);
            draw_device_kind_icon(
                b.pix,
                l + w * 0.19,
                top + h * 0.35,
                d * 0.34,
                if icon == "device" { "cpu" } else { icon },
                fg,
            );
            let name = if label.is_empty() { sensor_id } else { label };
            b.text(
                name,
                (l + w * 0.65, top + h * 0.17),
                font * 0.48,
                (w * 0.62, h * 0.20),
                text,
            );
            b.text(
                &value,
                (l + w * 0.65, top + h * 0.44),
                font,
                (w * 0.64, h * 0.31),
                text,
            );
            let mut values = graph(n.clamp(5, 60));
            if values.len() < 2 {
                values = vec![p, p];
            }
            let pts: Vec<_> = values
                .iter()
                .enumerate()
                .map(|(j, v)| {
                    (
                        l + w * (0.07 + 0.86 * j as f32 / (values.len() - 1) as f32),
                        top + h * (0.9 - v * 0.22),
                    )
                })
                .collect();
            b.path(&pts, fg, t.min(h * 0.12));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sensors::{SensorCategory, SensorReading};
    use serde_json::json;

    #[test]
    fn instrument_presets_roundtrip_and_fit() {
        let presets: Vec<serde_json::Value> =
            serde_json::from_str(include_str!("../../../src/lib/instruments.json")).unwrap();
        assert_eq!(presets.len(), 15);
        let mut sensors = SensorSnapshot::default();
        for (sensor, unit, value) in [("cpu.load", "%", 68.), ("cpu.temp", "°C", 56.)] {
            sensors.readings.push(SensorReading {
                id: sensor.into(),
                name: "CPU".into(),
                category: SensorCategory::Cpu,
                value,
                unit: unit.into(),
                display_text: None,
            });
        }
        sensors.history.insert(
            "cpu.load".into(),
            vec![
                43., 59., 63., 30., 48., 29., 45., 28., 41., 62., 50., 75., 40., 55., 60., 78.,
                40., 39., 44., 59., 52., 72., 80., 68.,
            ],
        );
        let mut sheet = Pixmap::new(1000, 450).unwrap();
        sheet.fill(Color::from_rgba8(7, 12, 19, 255));
        for (j, mut preset) in presets.into_iter().enumerate() {
            preset["text_color"] = json!("#FFFFFF");
            preset["second_id"] = json!("cpu.temp");
            preset["second_color"] = json!("#FFB020");
            preset["second_max"] = json!(100);
            let shape = preset["shape"].as_str().unwrap();
            let layer:Layer=serde_json::from_value(json!({
                "kind":"ring_gauge","id":"widget","sensor_id":if shape=="thermometer" {"cpu.temp"}else{"cpu.load"},
                "label":"CPU","x":100,"y":75,"radius":48,"thickness":8,"min_value":0,"max_value":100,
                "instrument_bank":{"original":{"x":35,"y":85,"color":"#12BCAA","track_color":"#121212","show_percent":false,"thermo_color":true}},
                "color":if shape=="thermometer"{"#FFB020"}else{"#29E7CC"},"track_color":"#203044","instrument":preset
            })).unwrap();
            let copy: Layer = serde_json::from_slice(&serde_json::to_vec(&layer).unwrap()).unwrap();
            assert_eq!(copy, layer);
            for level in [0., 100.] {
                let mut live = sensors.clone();
                for reading in &mut live.readings {
                    reading.value = level;
                }
                live.history.clear();
                let mut small = layer.clone();
                if let Layer::RingGauge {
                    instrument: Some(i),
                    rotation,
                    opacity,
                    ..
                } = &mut small
                {
                    i.width = 40.;
                    i.height = 28.;
                    i.stroke = 10.;
                    i.show_label = true;
                    *rotation = 35.;
                    *opacity = 75;
                }
                if let Layer::RingGauge { effects, .. } = &mut small {
                    effects.depth = 80;
                }
                let mut target = Pixmap::new(64, 64).unwrap();
                draw_layer(&mut target, &fit_layer(&small, &live, 64., 64.), &live);
                assert!(
                    target.pixels().iter().any(|px| px.alpha() > 0),
                    "{shape} at {level}"
                );
            }
            let mut canvas = Pixmap::new(200, 150).unwrap();
            draw_layer(&mut canvas, &layer, &sensors);
            assert!(
                canvas.pixels().iter().filter(|px| px.alpha() > 0).count() > 60,
                "{shape}"
            );
            sheet.draw_pixmap(
                (j % 5 * 200) as i32,
                (j / 5 * 150) as i32,
                canvas.as_ref(),
                &Default::default(),
                Transform::identity(),
                None,
            );
            for (x, y, angle) in [
                (0., 0., 0.),
                (320., 240., 0.),
                (0., 240., 45.),
                (320., 0., 90.),
            ] {
                let mut rotated = layer.clone();
                if let Layer::RingGauge {
                    x: px,
                    y: py,
                    rotation,
                    ..
                } = &mut rotated
                {
                    *px = x;
                    *py = y;
                    *rotation = angle;
                }
                let fit = fit_layer(&rotated, &sensors, 320., 240.);
                let (l, t, w, h) = rotated_layer_bounds(&fit, &sensors, 240.);
                let Layer::RingGauge { x, y, .. } = fit else {
                    unreachable!()
                };
                assert!(
                    x + l >= -0.01 && y + t >= -0.01 && x + l + w <= 320.01 && y + t + h <= 240.01,
                    "{shape}"
                );
            }
        }
        if let Ok(path) = std::env::var("LCD_TEST_SHEET") {
            sheet.save_png(path).unwrap();
        }
    }
}
