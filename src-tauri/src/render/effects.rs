use super::*;
use crate::theme::SensorEffects;

// Work in premultiplied RGBA on the widget alone. The shared backdrop stays untouched.
pub(super) fn apply(widget: &mut Pixmap, layer: &Layer, fx: SensorEffects) {
    let (w, h) = (widget.width(), widget.height());
    let source = widget.data().to_vec();
    let depth = f32::from(fx.depth.min(100)) / 100.;
    let stride = w as usize;
    let input = source.as_chunks::<4>().0;
    let height_at = |j: usize| {
        let [r, g, b, a] = input[j];
        // Brightness also separates an opaque fill from the dark unfilled track.
        (f32::from(a) + f32::from(r.max(g).max(b))) * 0.5 / 255.
    };
    for (idx, px) in widget
        .data_mut()
        .as_chunks_mut::<4>()
        .0
        .iter_mut()
        .enumerate()
    {
        let a = f32::from(px[3]);
        if a > 0. {
            let col = idx % stride;
            let row = idx / stride;
            let mut light = 0.;
            for (step, weight) in [(1, 0.42), (2, 0.25), (3, 0.14)] {
                if row >= step && row + step < h as usize {
                    light +=
                        weight * (height_at(idx + step * stride) - height_at(idx - step * stride));
                }
                if col >= step && col + step < stride {
                    light += weight * 0.42 * (height_at(idx + step) - height_at(idx - step));
                }
            }
            if let Layer::BarGauge { y, height, .. } = layer {
                let v = (row as f32 + 0.5 - y) / height.max(1.);
                if (0.0..=1.0).contains(&v) {
                    // Rounded tube with a narrow specular highlight, even on thick bars.
                    let gloss = (1. - ((v - 0.24) / 0.23).abs()).max(0.);
                    light = light * 0.45 + 0.42 * gloss * gloss + 0.14 - 0.68 * v * v;
                }
            }
            let shade = (light * depth).clamp(-0.76, 0.78);
            for channel in &mut px[..3] {
                let c = f32::from(*channel);
                *channel = (c * (1. - shade.abs()) + a * shade.max(0.)).round() as u8;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sensors::{SensorCategory, SensorReading};

    #[test]
    fn flat_and_raised_finishes_keep_widget_geometry_and_roundtrip() {
        let mut sensors = SensorSnapshot::default();
        sensors.readings.push(SensorReading {
            id: "cpu.load".into(),
            name: "CPU".into(),
            category: SensorCategory::Cpu,
            value: 68.,
            unit: "%".into(),
            display_text: None,
        });
        let mut theme = Theme::default_starter();
        let base = serde_json::json!({
            "kind":"bar_gauge","id":"bar","sensor_id":"cpu.load","label":"",
            "x":20,"y":20,"width":200,"height":22,"min_value":0,"max_value":100,
            "color":"#14DDBD","track_color":"#26384C"
        });
        for (index, depth) in [0, 35, 100].into_iter().enumerate() {
            let mut spec = base.clone();
            if index > 0 {
                spec["effects"] = serde_json::json!({"depth":depth,"glow":85});
            }
            let layer: Layer = serde_json::from_value(spec).unwrap();
            let saved = serde_json::to_value(&layer).unwrap();
            assert_eq!(saved.get("effects").is_none(), index == 0);
            assert!(saved["effects"].get("glow").is_none());
            assert_eq!(layer, serde_json::from_value(saved).unwrap());
            theme.layers = vec![layer];
            let boxes = measure_layers(&theme, &sensors, 240, 62);
            let bounds = &boxes["bar"];
            assert_eq!(
                (bounds.left, bounds.top, bounds.width, bounds.height),
                (20, 20, 200, 22)
            );
            let overlay = render_overlay(240, 62, &theme, &sensors, &Default::default()).unwrap();
            let pixel = |y: usize| overlay.pixels()[y * 240 + 70];
            assert_eq!(pixel(17).alpha(), 0);
            assert_eq!(pixel(24).green() > pixel(39).green(), depth > 0);
            assert!(overlay
                .data()
                .as_chunks::<4>()
                .0
                .iter()
                .all(|p| p[..3].iter().all(|c| *c <= p[3])));
        }
    }
}
