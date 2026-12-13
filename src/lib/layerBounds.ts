import type { Layer } from '../types';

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

const BACKDROP_PADDING = 5;

export function getLayerBounds(layer: Layer): Bounds {
  const { left, top, width, height } = getLayerContentBounds(layer);
  const padding = layer.backdrop && (layer.backdrop_opacity ?? 65) > 0 ? BACKDROP_PADDING : 0;
  return { left: left - padding, top: top - padding, width: width + padding * 2, height: height + padding * 2 };
}

export function getLayerContentBounds(layer: Layer): Bounds {
  switch (layer.kind) {
    case 'ring_gauge': {
      const edge = layer.radius + (layer.glass ? layer.thickness * 0.9 + 10.75 : layer.thickness * 0.5);
      const arcBottom = layer.style === 'horseshoe' ? layer.radius * Math.sin(145 * Math.PI / 180)
        : layer.style === 'semi' ? 0 : layer.radius;
      const valueBottom = layer.show_percent === false ? 0
        : ringFontSize(layer) * 0.5;
      const backdropBottom = layer.backdrop && layer.style === 'semi' ? layer.radius * 0.34 : 0;
      const bottom = layer.glass ? edge : Math.max(arcBottom + layer.thickness / 2, valueBottom, backdropBottom);
      return { left: layer.x - edge, top: layer.y - edge, width: edge * 2, height: edge + bottom };
    }
    case 'bar_gauge':
      return {
        left: layer.x - (layer.glass || layer.backdrop ? 11 : 0),
        top: layer.y - (layer.glass || layer.backdrop ? 9 : 0),
        width: layer.width + (layer.glass || layer.backdrop ? 22 : 0),
        height: layer.height + (layer.glass || layer.backdrop ? 18 : 0),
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
          const top = radius + (layer.glass ? outer + 1 : outer / 2);
          const bottom = layer.glass ? top : Math.max(radius * 0.574 + outer / 2, radius * 0.44 + Math.max(4, dialFont * 0.26));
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
      const w = Math.max(80, layer.font_size * 2.6, layer.label.length * Math.max(11, layer.font_size * 0.34) * 0.55 + 34);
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
  const maxWidth = Math.max(1, width - 2);
  const maxHeight = Math.max(1, height - 2);
  let bounds = getLayerBounds(fitted);
  for (let attempt = 0; attempt < 8; attempt++) {
    const scale = Math.min(maxWidth / bounds.width, maxHeight / bounds.height);
    if (scale >= 1) break;
    switch (fitted.kind) {
      case 'ring_gauge':
        fitted = { ...fitted, radius: fitted.radius * scale, thickness: fitted.thickness * scale };
        break;
      case 'bar_gauge':
        fitted = { ...fitted, width: fitted.width * scale, height: fitted.height * scale };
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
  const left = Math.max(1, Math.min(bounds.left, width - 1 - bounds.width));
  const top = Math.max(1, Math.min(bounds.top, height - 1 - bounds.height));
  return { ...fitted, x: fitted.x + left - bounds.left, y: fitted.y + top - bounds.top } as T;
}
