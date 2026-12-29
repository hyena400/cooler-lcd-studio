import { CLOCK_SENSOR_ID, type Layer, type SensorLayer, type SensorShape } from '../types';

interface Bounds {
  left: number;
  top: number;
  width: number;
  height: number;
}

export function weeklyHorseshoe(layer: Extract<Layer, { kind: 'sensor_value' }>, radius: number, outerStroke: number) {
  const automatic = Math.max(3, layer.font_size * 0.16);
  const preferredStroke = layer.quota_inner_stroke
    ?? (layer.concentric_quota ? automatic : Math.max(2, automatic * 0.8));
  if (layer.concentric_quota) {
    const innerEdge = radius - outerStroke / 2;
    const stroke = Math.min(preferredStroke, Math.max(1, innerEdge - 2));
    const gap = Math.min(Math.max(0, layer.quota_arc_gap ?? 2), 24, Math.max(0, innerEdge - stroke - 2));
    return { radius: innerEdge - stroke / 2 - gap, stroke, y: 0 };
  }
  return { radius, stroke: preferredStroke, y: radius * 1.65 + (layer.quota_inner_offset_y ?? 0) };
}

export function ringFontSize(layer: Extract<Layer, { kind: 'ring_gauge' }>) {
  const inner = Math.max(0, layer.radius - layer.thickness / 2);
  return Math.min(Math.max(8, layer.font_size ?? inner * 0.72), Math.max(8, Math.min(72, inner * 0.95)));
}

export function sensorScaleMax(unit: string) {
  switch (unit) {
    case 'MHz': return 6000;
    case 'W': return 600;
    case 'GB': return 64;
    default: return 100;
  }
}

type Ring = Extract<SensorLayer, {kind: 'ring_gauge'}>;

export function saveInstrument(layer: Ring) {
  const {instrument, color, color_end, track_color, show_percent, thermo_color} = layer;
  return { ...layer.instrument_bank, [instrument?.shape ?? 'original']: {
    x: layer.x, y: layer.y, instrument, color, color_end, track_color, show_percent: show_percent !== false, thermo_color: !!thermo_color,
  }};
}

export function reshapeSensorWidget(layer: SensorLayer, shape: SensorShape, unit: string): SensorLayer {
  if (layer.kind === 'ring_gauge' && layer.instrument) {
    const instrument_bank = saveInstrument(layer);
    const position = layer.locked ? { x:layer.x, y:layer.y } : {};
    layer = {...layer, ...instrument_bank.original, ...position, instrument: undefined, instrument_bank};
  }
  if (shape === 'value' && layer.kind === 'sensor_value') return layer;
  if (shape === 'bar' && layer.kind === 'bar_gauge') return layer;
  if (shape === 'sparkline' && layer.kind === 'sparkline') return layer;
  if (shape !== 'value' && shape !== 'bar' && shape !== 'sparkline' && layer.kind === 'ring_gauge') {
    return { ...layer, style: shape, instrument: undefined };
  }

  const { id, sensor_id, color, color_end, locked, hidden, opacity, rotation, effects, backdrop, backdrop_color, backdrop_opacity, thermo_color } = layer;
  const common = { id, sensor_id, color, color_end, locked, hidden, opacity, rotation, effects, backdrop, backdrop_color, backdrop_opacity, thermo_color };
  const x = layer.kind === 'bar_gauge' || layer.kind === 'sparkline' ? layer.x + layer.width / 2 : layer.x;
  const y = layer.kind === 'bar_gauge' || layer.kind === 'sparkline' ? layer.y + layer.height / 2 : layer.y;
  const min_value = layer.kind === 'sensor_value' || layer.kind === 'sparkline' ? 0 : layer.min_value;
  const max_value = layer.kind === 'sensor_value' || layer.kind === 'sparkline' ? sensorScaleMax(unit) : layer.max_value;
  const track_color = layer.kind === 'sensor_value' || layer.kind === 'sparkline' ? '#FFFFFF24' : layer.track_color;
  const fontSize = layer.kind === 'sensor_value' ? layer.font_size
    : layer.kind === 'ring_gauge' ? ringFontSize(layer)
    : layer.kind === 'sparkline' ? Math.max(24, layer.font_size * 2) : 32;

  const preservedLabel = 'label' in layer ? (layer.label ?? '') : '';

  if (shape === 'sparkline') {
    const width = layer.kind === 'bar_gauge' ? Math.max(120, layer.width)
      : layer.kind === 'ring_gauge' ? Math.max(140, layer.radius * 2.2) : 200;
    const height = layer.kind === 'ring_gauge' ? Math.max(70, layer.radius * 1.1) : 90;
    return {
      ...common,
      kind: 'sparkline',
      x: x - width / 2,
      y: y - height / 2,
      width,
      height,
      label: preservedLabel,
      fill_opacity: 28,
      show_value: true,
      font_size: 16,
      font_family: layer.kind === 'bar_gauge' ? 'segoe_ui' : layer.font_family ?? 'segoe_ui',
      font_weight: layer.kind === 'bar_gauge' ? 700 : layer.font_weight ?? 700,
    };
  }

  if (shape === 'bar') {
    const width = layer.kind === 'ring_gauge' ? layer.radius * 2
      : layer.kind === 'sparkline' ? layer.width : Math.max(100, fontSize * 3);
    const height = layer.kind === 'ring_gauge' ? layer.thickness : 14;
    return { ...common, kind: 'bar_gauge', label: preservedLabel, x: x - width / 2, y: y - height / 2,
      width, height, min_value, max_value, track_color };
  }

  const label = preservedLabel;
  const font_family = layer.kind === 'bar_gauge' ? undefined : layer.font_family;
  const font_weight = layer.kind === 'bar_gauge' ? undefined : layer.font_weight ?? undefined;
  if (shape === 'value') {
    return {
      ...common, kind: 'sensor_value', x, y, label, font_family, font_weight,
      font_size: fontSize,
      label_color: '#B4BDD0', show_unit: true, decimals: 0, backdrop: backdrop ?? false,
    };
  }

  return {
    ...common, kind: 'ring_gauge', x, y, label, font_family, font_weight, style: shape,
    radius: layer.kind === 'bar_gauge' ? Math.min(220, layer.width / 2)
      : layer.kind === 'sparkline' ? Math.min(140, layer.width / 2.2) : Math.max(28, fontSize * 1.35),
    thickness: layer.kind === 'bar_gauge' ? layer.height : 14,
    font_size: layer.kind === 'sensor_value' ? layer.font_size : undefined,
    min_value, max_value, track_color,
  };
}

export function getUnrotatedLayerBounds(layer: Layer): Bounds {
  const { left, top, width, height } = getLayerContentBounds(layer);
  const padding = layer.backdrop && (layer.backdrop_opacity ?? 65) > 0
    ? Math.max(3, Math.min(10, Math.min(width, height) * 0.075)) : 0;
  return { left: left - padding, top: top - padding, width: width + padding * 2, height: height + padding * 2 };
}

export function overlapArea(a: Bounds, b: Bounds) {
  const w = Math.min(a.left + a.width, b.left + b.width) - Math.max(a.left, b.left);
  const h = Math.min(a.top + a.height, b.top + b.height) - Math.max(a.top, b.top);
  return Math.max(0, w) * Math.max(0, h);
}

// Keep the preferred position when possible. Only the new layer can move.
export function placeNewLayer(layer: Layer, occupied: Bounds[], width: number, height: number) {
  const fitted = fitLayer(layer, width, height);
  const box = getLayerBounds(fitted);
  const cost = (candidate: Bounds) => occupied.reduce((sum, other) => sum + overlapArea(candidate, other), 0);
  let best = box;
  let score = cost(box);
  if (!score) return fitted;
  let distance = 0;
  for (let row = 0; row <= 10; row++) {
    for (let col = 0; col <= 10; col++) {
      const left = Math.round((width - box.width) * col / 10);
      const top = Math.round((height - box.height) * row / 10);
      const next = { ...box, left, top };
      const area = cost(next);
      const delta = Math.hypot(left - box.left, top - box.top);
      if (area < score || (area === score && delta < distance)) {
        best = next;
        score = area;
        distance = delta;
      }
    }
  }
  return fitLayer({ ...fitted, x: fitted.x + best.left - box.left, y: fitted.y + best.top - box.top }, width, height);
}

export function getLayerBounds(layer: Layer): Bounds {
  const bounds = getUnrotatedLayerBounds(layer);
  if (!layer.rotation) return bounds;
  const angle = layer.rotation * Math.PI / 180;
  const sin = Math.abs(Math.sin(angle));
  const cos = Math.abs(Math.cos(angle));
  const width = bounds.width * cos + bounds.height * sin;
  const height = bounds.width * sin + bounds.height * cos;
  return {
    left: bounds.left + (bounds.width - width) / 2,
    top: bounds.top + (bounds.height - height) / 2,
    width,
    height,
  };
}

export function layerRotateTransform(layer: Layer): string | undefined {
  if (!layer.rotation) return undefined;
  const { left, top, width, height } = getUnrotatedLayerBounds(layer);
  return `rotate(${layer.rotation} ${left + width / 2} ${top + height / 2})`;
}

export function clampBoundsToScreen(bounds: Bounds, screenWidth: number, screenHeight: number) {
  return {
    left: Math.max(0, Math.min(bounds.left, screenWidth - bounds.width)),
    top: Math.max(0, Math.min(bounds.top, screenHeight - bounds.height)),
  };
}

export function getLayerContentBounds(layer: Layer): Bounds {
  switch (layer.kind) {
    case 'ring_gauge': {
      if (layer.instrument) {
        const { width, height } = layer.instrument;
        return { left: layer.x - width / 2, top: layer.y - height / 2, width, height };
      }
      const edge = layer.radius + layer.thickness * 0.5;
      const arcBottom = layer.style === 'horseshoe' ? layer.radius * Math.sin(145 * Math.PI / 180)
        : layer.style === 'semi' ? 0 : layer.radius;
      const valueBottom = layer.show_percent === false ? 0
        : ringFontSize(layer) * 0.5;
      const backdropBottom = layer.backdrop && layer.style === 'semi' ? layer.radius * 0.34 : 0;
      const bottom = Math.max(arcBottom + layer.thickness / 2, valueBottom, backdropBottom);
      return { left: layer.x - edge, top: layer.y - edge, width: edge * 2, height: edge + bottom };
    }
    case 'music': {
      const width = Math.max(72, layer.width);
      const height = Math.min(Math.max(36, Math.min(112, layer.font_size * 3.8)), width * 0.48);
      return { left: layer.x - width / 2, top: layer.y - height / 2, width, height };
    }
    case 'bar_gauge': {
      const caption = layer.label?.trim() ? 19 : 0;
      return { left: layer.x, top: layer.y - caption, width: layer.width, height: layer.height + caption };
    }
    case 'sparkline':
      return {
        left: layer.x,
        top: layer.y,
        width: layer.width,
        height: layer.height,
      };
    case 'audio_visualizer':
      if (layer.style === 'ring') {
        const d = Math.min(layer.width, layer.height);
        return { left: layer.x - d / 2, top: layer.y - d / 2, width: d, height: d };
      }
      return { left: layer.x, top: layer.y, width: layer.width, height: layer.height };
    case 'analog_clock':
      return {
        left: layer.x - layer.radius,
        top: layer.y - layer.radius,
        width: layer.radius * 2,
        height: layer.radius * 2,
      };
    case 'sensor_value': {
      if (layer.sensor_id.startsWith('ai.')) {
        const ring = layer.quota_shape === 'ring' || layer.quota_shape === 'horseshoe';
        const bar = layer.quota_shape === 'bar';
        const combined = ['short', 'weekly', 'monthly', 'claude_gpt_short', 'claude_gpt_weekly'].includes(layer.sensor_id.split('.')[2]);
        const labelWidth = layer.label.length * Math.max(11, Math.min(26, layer.font_size * 0.34)) * 0.48 + 34;
        const textWidth = ring ? layer.font_size * 2.6 + 34 : layer.font_size * (combined ? 7.2 : 4.4) + 34;
        const width = Math.max(textWidth, labelWidth, bar ? layer.font_size * 4.5 : 0, ring ? layer.font_size * 3.9 : 0);
        if (layer.quota_shape === 'horseshoe') {
          const radius = layer.quota_radius == null ? width * 0.45 : Math.max(24, Math.min(160, layer.quota_radius));
          const dialFont = layer.quota_radius == null ? layer.font_size : Math.min(layer.font_size, radius / 1.75);
          const automaticStroke = Math.max(3, layer.font_size * 0.16);
          const outer = layer.quota_outer_stroke ?? automaticStroke;
          const top = radius + outer / 2;
          const bottom = Math.max(radius * 0.574 + outer / 2, radius * 0.44 + Math.max(4, dialFont * 0.26));
          if (layer.paired_quota) {
            const { radius: innerRadius, stroke: inner, y: innerY } = weeklyHorseshoe(layer, radius, outer);
            const edge = Math.max(top, innerRadius + inner / 2);
            const upper = Math.min(-top, innerY - innerRadius - inner / 2);
            const lower = Math.max(bottom, innerY + innerRadius * 0.574 + inner / 2);
            return { left: layer.x - edge, top: layer.y + upper, width: edge * 2, height: lower - upper };
          }
          return { left: layer.x - top, top: layer.y + (layer.label ? 8 : 0) - top, width: top * 2, height: top + bottom };
        }
        if (layer.quota_shape === 'ring' && layer.quota_radius != null) {
          const edge = Math.max(24, Math.min(160, layer.quota_radius)) + (layer.quota_outer_stroke ?? Math.max(3, layer.font_size * 0.16)) + 1;
          return { left: layer.x - edge, top: layer.y + (layer.label ? 8 : 0) - edge, width: edge * 2, height: edge * 2 };
        }
        const height = ring ? width : layer.font_size * (bar ? 2.1 : 1.65) + 20;
        return { left: layer.x - width / 2, top: layer.y + 8 - height / 2, width, height };
      }
      const clockWidth = layer.clock_show_seconds === false ? 3 : 4.8;
      const valueWidth = layer.sensor_id === CLOCK_SENSOR_ID ? layer.font_size * clockWidth : layer.font_size * 2.6;
      const w = Math.max(80, valueWidth, layer.label.length * Math.max(11, layer.font_size * 0.34) * 0.55 + 34);
      const h = Math.max(44, layer.font_size * 1.55 + 14);
      return { left: layer.x - w / 2, top: layer.y - h / 2 - (layer.label ? 8 : 0), width: w, height: h };
    }
    case 'text': {
      const w = Math.max(60, layer.content.length * layer.font_size * 0.58 + 20);
      const h = Math.max(32, layer.font_size * 1.3);
      return { left: layer.x - w / 2, top: layer.y - h / 2, width: w, height: h };
    }
  }
}

export function fitLayer<T extends Layer>(layer: T, width: number, height: number): T {
  let fitted: Layer = { ...layer };
  const maxWidth = Math.max(1, width);
  const maxHeight = Math.max(1, height);
  let bounds = getLayerBounds(fitted);
  for (let attempt = 0; attempt < 8; attempt++) {
    const scale = Math.min(maxWidth / bounds.width, maxHeight / bounds.height);
    if (scale >= 1) break;
    switch (fitted.kind) {
      case 'ring_gauge':
        if (fitted.instrument) {
          const i = fitted.instrument;
          fitted = { ...fitted, instrument: { ...i, width: i.width * scale, height: i.height * scale,
            stroke: i.stroke * scale, text_size: i.text_size * scale } };
        } else fitted = { ...fitted, radius: fitted.radius * scale, thickness: fitted.thickness * scale };
        break;
      case 'music':
        fitted = { ...fitted, width: Math.max(72, fitted.width * scale), font_size: Math.max(8, fitted.font_size * scale) };
        break;
      case 'bar_gauge':
      case 'sparkline':
      case 'audio_visualizer':
        fitted = { ...fitted, width: fitted.width * scale, height: fitted.height * scale };
        break;
      case 'analog_clock':
        fitted = { ...fitted, radius: Math.max(20, fitted.radius * scale) };
        break;
      case 'sensor_value':
        fitted = { ...fitted, font_size: Math.max(8, fitted.font_size * scale),
          quota_radius: fitted.quota_radius == null ? fitted.quota_radius : Math.max(24, fitted.quota_radius * scale) };
        break;
      default:
        fitted = { ...fitted, font_size: Math.max(8, fitted.font_size * scale) };
    }
    bounds = getLayerBounds(fitted);
  }
  const { left, top } = clampBoundsToScreen(bounds, width, height);
  return { ...fitted, x: fitted.x + left - bounds.left, y: fitted.y + top - bounds.top } as T;
}
