use super::*;
use std::collections::HashMap;

#[derive(Default)]
pub(crate) struct QuotaCycle {
    groups: Vec<(String, Vec<String>, Vec<String>)>,
    slots: HashMap<String, (String, u64)>,
    pub hidden: Vec<String>,
    slides: HashMap<String, f32>,
}

fn overlap(a: Rect, b: Rect) -> bool {
    let width = (a.right().min(b.right()) - a.left().max(b.left())).max(0.);
    let height = (a.bottom().min(b.bottom()) - a.top().max(b.top())).max(0.);
    width * height >= 0.6 * (a.width() * a.height()).min(b.width() * b.height())
}

impl QuotaCycle {
    // Rebuild only when measurements change. Keep the current slot across sensor refreshes.
    pub fn measure(&mut self, theme: &Theme, sensors: &SensorSnapshot, w: u32, h: u32) {
        let mut groups: Vec<Vec<(&str, &str, Rect, bool)>> = vec![];
        for layer in theme.layers.iter().filter(|layer| !layer.hidden()) {
            let Layer::SensorValue { sensor_id, id, .. } = layer else {
                continue;
            };
            let Some(provider) = sensor_id
                .strip_prefix("ai.")
                .and_then(|s| s.split_once('.'))
                .map(|v| v.0)
            else {
                continue;
            };
            let fitted = fit_layer(layer, sensors, w as f32, h as f32);
            let (left, top, width, height) = rotated_layer_bounds(&fitted, sensors, h as f32);
            let Layer::SensorValue { x, y, .. } = fitted else {
                continue;
            };
            let Some(rect) = Rect::from_xywh(x + left, y + top, width, height) else {
                continue;
            };
            let live = sensors
                .get(sensor_id)
                .is_some_and(|r| matches!(r.unit.as_str(), "%" | "m"));
            let item = (id.as_str(), provider, rect, live);
            if let Some(group) = groups.iter_mut().find(|g| {
                g.iter()
                    .all(|(_, p, r, _)| *p != provider && overlap(*r, rect))
            }) {
                group.push(item);
            } else {
                groups.push(vec![item]);
            }
        }
        self.groups.clear();
        for group in groups.into_iter().filter(|g| g.len() > 1) {
            let mut ids = vec![];
            ids.extend(group.iter().filter(|v| v.3).map(|v| v.0.to_owned()));
            self.groups.push((
                group[0].0.to_owned(),
                group.iter().map(|v| v.0.to_owned()).collect(),
                ids,
            ));
        }
        self.slots
            .retain(|key, _| self.groups.iter().any(|g| g.0 == *key && !g.2.is_empty()));
    }

    pub fn tick(&mut self, now: u64) -> bool {
        const SLIDE: u64 = 420;
        const HOLD: u64 = 5000;
        let mut slides = HashMap::new();
        let mut hidden = vec![];
        for (key, all, active) in &self.groups {
            let Some(first) = active.first() else {
                hidden.extend(all.iter().cloned());
                continue;
            };
            let (id, start) = self
                .slots
                .entry(key.clone())
                .or_insert_with(|| (first.clone(), now));
            if !active.contains(id) {
                id.clone_from(first);
                *start = now;
            }
            let mut age = now.saturating_sub(*start);
            if age >= HOLD + 2 * SLIDE && active.len() > 1 {
                let next = (active.iter().position(|v| v == id).unwrap_or(0) + 1) % active.len();
                id.clone_from(&active[next]);
                *start = now;
                age = 0;
            }
            hidden.extend(all.iter().filter(|v| *v != id).cloned());
            let ease = |ms: u64| {
                let t = ms as f32 / SLIDE as f32;
                t * t * (3. - 2. * t)
            };
            if age < SLIDE {
                slides.insert(id.clone(), ease(age) - 1.);
            } else if active.len() > 1 && age > HOLD + SLIDE {
                slides.insert(id.clone(), ease(age - HOLD - SLIDE));
            } else if active.len() == 1 && age >= SLIDE {
                *start = now - SLIDE;
            }
        }
        let changed = self.hidden != hidden || self.slides != slides;
        self.hidden = hidden;
        self.slides = slides;
        changed
    }

    // Crop the translated layer to its own viewport so it never sweeps across neighbours.
    pub(super) fn draw(
        &self,
        out: &mut Pixmap,
        layer: &Layer,
        sensors: &SensorSnapshot,
        backdrop: Option<&(tiny_skia::Path, Color)>,
    ) -> bool {
        let Some(offset) = self.slides.get(layer.id()) else {
            return false;
        };
        let Layer::SensorValue { x, .. } = layer else {
            return false;
        };
        let (l, _, w, _) = rotated_layer_bounds(layer, sensors, out.height() as f32);
        let left = (x + l - 2.).floor().max(0.) as i32;
        let right = (x + l + w + 2.).ceil().min(out.width() as f32) as i32;
        let dx = ((right - left) as f32 * offset).round() as i32;
        let start = left + (-dx).max(0);
        let width = right - left - dx.abs();
        // Merged panels also cover neighbouring widgets. Leave their common background in place.
        if layer.rotation() == 0. {
            if let Some((path, color)) = backdrop {
                fill_backdrop_path(out, path, *color);
            }
        }
        if width <= 0 {
            return true;
        }
        let Some(mut buf) = Pixmap::new(out.width(), out.height()) else {
            return false;
        };
        draw_positioned_layer(&mut buf, layer, sensors, |pixmap| {
            if layer.rotation() != 0. {
                if let Some((path, color)) = backdrop {
                    fill_backdrop_path(pixmap, path, *color);
                }
            }
        });
        if let Some(part) = tiny_skia::IntRect::from_xywh(start, 0, width as u32, out.height())
            .and_then(|r| buf.clone_rect(r))
        {
            out.draw_pixmap(
                start + dx,
                0,
                part.as_ref(),
                &PixmapPaint::default(),
                Transform::identity(),
                None,
            );
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sensors::{SensorCategory, SensorReading};
    fn sample() -> (Theme, SensorSnapshot) {
        let mut t = Theme::default_starter();
        let mut s = SensorSnapshot::default();
        let base: Layer = serde_json::from_value(serde_json::json!({
            "kind":"sensor_value","id":"test","sensor_id":"ai.chatgpt.short",
            "x":85,"y":85,"label":"AI","font_size":36,"color":"#FFFFFF",
            "label_color":"#FFFFFF","show_unit":true,"decimals":0,"backdrop":false
        }))
        .unwrap();
        t.layers.clear();
        for provider in ["chatgpt", "antigravity", "claude"] {
            let mut l = base.clone();
            let sensor = format!("ai.{provider}.short");
            if let Layer::SensorValue {
                id,
                sensor_id,
                x,
                y,
                quota_shape,
                ..
            } = &mut l
            {
                *id = provider.into();
                *sensor_id = sensor.clone();
                *x = 85.;
                *y = 85.;
                *quota_shape = QuotaShape::Horseshoe;
            }
            t.layers.push(l);
            s.readings.push(SensorReading {
                id: sensor,
                name: provider.into(),
                value: 0.,
                unit: "%".into(),
                category: SensorCategory::Ai,
                display_text: None,
            });
        }
        (t, s)
    }
    #[test]
    fn three_slide_right_in_order_even_with_refresh() {
        let (t, s) = sample();
        let mut c = QuotaCycle::default();
        c.measure(&t, &s, 480, 240);
        c.tick(210);
        c.tick(420);
        assert_eq!(c.slides["chatgpt"], -0.5);
        c.measure(&t, &s, 480, 240);
        c.tick(5840);
        assert_eq!(c.slides["chatgpt"], 0.5);
        for (i, id) in ["antigravity", "claude", "chatgpt"].iter().enumerate() {
            c.tick(6050 + i as u64 * 5840);
            assert_eq!(c.slides[*id], -1.);
            assert_eq!(c.hidden.len(), 2);
            assert!(!c.hidden.iter().any(|v| v == id));
        }
    }
    #[test]
    fn valid_zero_remains_alone_and_inactive_services_are_hidden() {
        let (t, mut s) = sample();
        let mut c = QuotaCycle::default();
        s.readings.pop();
        s.readings[0].unit.clear();
        c.measure(&t, &s, 480, 240);
        c.tick(0);
        c.tick(420);
        assert!(!c.tick(90000));
        assert!(c.slides.is_empty());
        assert_eq!(c.hidden, ["chatgpt", "claude"]);
        s.readings.clear();
        c.measure(&t, &s, 480, 240);
        c.tick(91000);
        assert_eq!(c.hidden.len(), 3);
    }
    #[test]
    fn separate_widgets_and_disconnected_provider() {
        let (mut t, mut s) = sample();
        let mut c = QuotaCycle::default();
        if let Layer::SensorValue { x, .. } = &mut t.layers[2] {
            *x = 400.;
        }
        c.measure(&t, &s, 480, 240);
        c.tick(0);
        c.tick(500);
        assert_eq!(c.hidden, ["antigravity"]);
        s.readings.remove(0);
        c.measure(&t, &s, 480, 240);
        c.tick(800);
        assert_eq!(c.hidden, ["chatgpt"]);
        c.tick(1500);
        assert!(!c.tick(60000));
    }
}
