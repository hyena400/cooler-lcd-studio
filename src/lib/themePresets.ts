import { CLOCK_SENSOR_ID, type Layer, type Theme } from '../types';

export type PresetCategory = 'dashboard' | 'gif' | 'lifestyle';

export interface ThemePresetMeta {
  id: string;
  title: string;
  subtitle: string;
  category: PresetCategory;
  tag: string;
}

export const THEME_PRESETS: ThemePresetMeta[] = [
  // Dashboards (5)
  {
    id: 'dual-ring',
    title: 'Dual Ring',
    subtitle: 'Два крупных кольца CPU и GPU по центру + часы сверху',
    category: 'dashboard',
    tag: 'Кольца',
  },
  {
    id: 'hero-cpu',
    title: 'Hero CPU',
    subtitle: 'Одно большое центральное кольцо CPU °C + время и GPU',
    category: 'dashboard',
    tag: 'Фокус',
  },
  {
    id: 'telemetry-bars',
    title: 'Telemetry Bars',
    subtitle: 'Приборная панель: шкалы CPU / GPU / RAM + температуры',
    category: 'dashboard',
    tag: 'Шкалы',
  },
  {
    id: 'quad-grid',
    title: 'Quad 2×2',
    subtitle: 'Симметрично: CPU слева, GPU справа, время по центру',
    category: 'dashboard',
    tag: 'Сетка',
  },
  {
    id: 'live-graphs',
    title: 'Live Graphs',
    subtitle: 'Крупные температуры сверху + 2 широких графика снизу',
    category: 'dashboard',
    tag: 'Графики',
  },
  // GIF / Video Overlays (4)
  {
    id: 'gif-corners',
    title: 'По 4 углам',
    subtitle: 'CPU, GPU, Время и Погода в углах — центр чистый под GIF',
    category: 'gif',
    tag: 'Под GIF',
  },
  {
    id: 'gif-top',
    title: 'Верхняя полоса',
    subtitle: 'Компактная строка сверху — 80% экрана свободно под видео',
    category: 'gif',
    tag: 'Под GIF',
  },
  {
    id: 'gif-bottom',
    title: 'Нижние подковы',
    subtitle: '4 подковы вдоль нижнего края — верх и центр под GIF',
    category: 'gif',
    tag: 'Под GIF',
  },
  {
    id: 'gif-sidebar',
    title: 'Боковая колонка',
    subtitle: 'Аккуратный столбец слева — правая часть под анимацию',
    category: 'gif',
    tag: 'Под GIF',
  },
  // Lifestyle / Clocks / AI (3)
  {
    id: 'analog-classic',
    title: 'Стрелочные часы',
    subtitle: 'Крупный аналоговый циферблат + CPU и GPU внизу',
    category: 'lifestyle',
    tag: 'Часы',
  },
  {
    id: 'media-weather',
    title: 'Музыка и Погода',
    subtitle: 'Часы и погода сверху, плеер музыки по центру, ПК снизу',
    category: 'lifestyle',
    tag: 'Медиа',
  },
  {
    id: 'ai-studio',
    title: 'AI Студия + ПК',
    subtitle: 'Двойные подковы ChatGPT и Antigravity + CPU / GPU / Время',
    category: 'lifestyle',
    tag: 'AI',
  },
];

function uniqueName(base: string, existingNames: string[]): string {
  let suffix = 1;
  let candidate = base;
  const lowerSet = new Set(existingNames.map((n) => n.toLowerCase()));
  while (lowerSet.has(candidate.toLowerCase())) {
    suffix += 1;
    candidate = `${base} ${suffix}`;
  }
  return candidate;
}

function makeRing(
  id: string,
  sensor_id: string,
  x: number,
  y: number,
  radius: number,
  color: string,
  style: 'circle' | 'horseshoe' = 'horseshoe',
  backdrop = true,
  thermoColor = false,
): Layer {
  return {
    kind: 'ring_gauge',
    id,
    sensor_id,
    label: '',
    style,
    font_family: 'segoe_ui',
    font_weight: 700,
    show_percent: true,
    x: Math.round(x),
    y: Math.round(y),
    radius: Math.round(radius),
    thickness: Math.max(5, Math.round(radius * 0.17)),
    min_value: 0,
    max_value: 100,
    color,
    track_color: '#FFFFFF24',
    thermo_color: thermoColor,
    backdrop,
    backdrop_opacity: 65,
  };
}

function makeValue(
  id: string,
  sensor_id: string,
  x: number,
  y: number,
  fontSize: number,
  color: string,
  backdrop = false,
): Layer {
  return {
    kind: 'sensor_value',
    id,
    sensor_id,
    label: '',
    x: Math.round(x),
    y: Math.round(y),
    font_size: Math.round(fontSize),
    font_family: 'segoe_ui',
    font_weight: 700,
    color,
    label_color: '#B4BDD0',
    show_unit: sensor_id !== CLOCK_SENSOR_ID,
    decimals: 0,
    clock_show_seconds: false,
    backdrop,
    backdrop_opacity: 68,
  };
}

function makeBar(
  id: string,
  sensor_id: string,
  label: string,
  x: number,
  y: number,
  width: number,
  height: number,
  color: string,
): Layer {
  return {
    kind: 'bar_gauge',
    id,
    sensor_id,
    label,
    x: Math.round(x),
    y: Math.round(y),
    width: Math.round(width),
    height: Math.round(height),
    min_value: 0,
    max_value: 100,
    color,
    track_color: '#FFFFFF22',
    backdrop: true,
    backdrop_opacity: 65,
  };
}

export function buildThemeFromPreset(
  presetId: string,
  width: number,
  height: number,
  rotation: number,
  existingNames: string[],
): Theme {
  const ts = Date.now();
  const w = Math.max(240, width);
  const h = Math.max(240, height);
  const minSide = Math.min(w, h);
  const fsMd = Math.max(16, Math.min(26, Math.round(w * 0.062)));
  const fsLg = Math.max(22, Math.min(36, Math.round(w * 0.088)));

  let layers: Layer[] = [];
  let title = 'Новая тема';
  let bgColor = '#0E121A';

  switch (presetId) {
    case 'dual-ring': {
      title = 'Dual Ring';
      bgColor = '#0B0F17';
      const r = Math.round(minSide * 0.25);
      layers = [
        makeValue(`clk-${ts}`, CLOCK_SENSOR_ID, w * 0.5, h * 0.13, fsLg * 0.9, '#F8FAFC', false),
        makeRing(`cpu-${ts}`, 'cpu.temp', w * 0.28, h * 0.54, r, '#FFB020', 'circle', false),
        makeRing(`gpu-${ts}`, 'gpu.temp', w * 0.72, h * 0.54, r, '#7AD3FF', 'circle', false),
        makeValue(`ram-${ts}`, 'ram.usage', w * 0.5, h * 0.89, fsMd * 0.88, '#5EE3A8', false),
      ];
      break;
    }
    case 'hero-cpu': {
      title = 'Hero CPU';
      bgColor = '#0D1018';
      const r = Math.round(minSide * 0.30);
      layers = [
        makeValue(`clk-${ts}`, CLOCK_SENSOR_ID, w * 0.5, h * 0.11, fsMd * 1.05, '#E2E8F0', false),
        makeRing(`cpu-${ts}`, 'cpu.temp', w * 0.5, h * 0.50, r, '#FFB020', 'horseshoe', false, true),
        makeValue(`cpul-${ts}`, 'cpu.load', w * 0.20, h * 0.88, fsMd * 0.9, '#FF8C42', false),
        makeValue(`gput-${ts}`, 'gpu.temp', w * 0.80, h * 0.88, fsMd * 0.9, '#7AD3FF', false),
      ];
      break;
    }
    case 'telemetry-bars': {
      title = 'Telemetry Bars';
      bgColor = '#0D0E14';
      const barW = Math.round(w * 0.84);
      const barH = Math.max(12, Math.round(h * 0.065));
      const bx = Math.round((w - barW) / 2);
      layers = [
        makeValue(`clk-${ts}`, CLOCK_SENSOR_ID, w * 0.22, h * 0.13, fsMd * 1.1, '#F8FAFC', false),
        makeValue(`wth-${ts}`, 'weather.temp', w * 0.78, h * 0.13, fsMd, '#F4EFE6', false),
        makeBar(`b-cpu-${ts}`, 'cpu.load', 'CPU', bx, h * 0.32, barW, barH, '#FFB020'),
        makeBar(`b-gpu-${ts}`, 'gpu.load', 'GPU', bx, h * 0.50, barW, barH, '#7AD3FF'),
        makeBar(`b-ram-${ts}`, 'ram.usage', 'RAM', bx, h * 0.68, barW, barH, '#5EE3A8'),
        makeValue(`cput-${ts}`, 'cpu.temp', w * 0.26, h * 0.88, fsMd, '#FFB020', false),
        makeValue(`gput-${ts}`, 'gpu.temp', w * 0.74, h * 0.88, fsMd, '#7AD3FF', false),
      ];
      break;
    }
    case 'quad-grid': {
      title = 'Quad 2×2';
      bgColor = '#0F131C';
      const r = Math.round(minSide * 0.19);
      layers = [
        makeRing(`cput-${ts}`, 'cpu.temp', w * 0.24, h * 0.28, r, '#FFB020', 'horseshoe', true),
        makeRing(`gput-${ts}`, 'gpu.temp', w * 0.76, h * 0.28, r, '#7AD3FF', 'horseshoe', true),
        makeValue(`clk-${ts}`, CLOCK_SENSOR_ID, w * 0.5, h * 0.50, fsMd * 1.05, '#F8FAFC', false),
        makeRing(`cpul-${ts}`, 'cpu.load', w * 0.24, h * 0.74, r, '#FF8C42', 'horseshoe', true),
        makeRing(`gpul-${ts}`, 'gpu.load', w * 0.76, h * 0.74, r, '#B794FF', 'horseshoe', true),
      ];
      break;
    }
    case 'live-graphs': {
      title = 'Live Graphs';
      bgColor = '#0C1018';
      const gw = Math.round(w * 0.44);
      const gh = Math.round(h * 0.42);
      const gy = Math.round(h * 0.50);
      layers = [
        makeValue(`cput-${ts}`, 'cpu.temp', w * 0.22, h * 0.18, fsMd * 1.15, '#FFB020', false),
        makeValue(`clk-${ts}`, CLOCK_SENSOR_ID, w * 0.50, h * 0.18, fsLg * 0.9, '#F8FAFC', false),
        makeValue(`gput-${ts}`, 'gpu.temp', w * 0.78, h * 0.18, fsMd * 1.15, '#7AD3FF', false),
        {
          kind: 'sparkline',
          id: `sp-cpu-${ts}`,
          sensor_id: 'cpu.temp',
          label: 'CPU',
          x: Math.round(w * 0.04),
          y: gy,
          width: gw,
          height: gh,
          color: '#FFB020',
          font_size: 13,
          backdrop: true,
          backdrop_opacity: 72,
        },
        {
          kind: 'sparkline',
          id: `sp-gpu-${ts}`,
          sensor_id: 'gpu.temp',
          label: 'GPU',
          x: Math.round(w * 0.52),
          y: gy,
          width: gw,
          height: gh,
          color: '#7AD3FF',
          font_size: 13,
          backdrop: true,
          backdrop_opacity: 72,
        },
      ];
      break;
    }
    case 'gif-corners': {
      title = 'По 4 углам';
      bgColor = '#12151C';
      layers = [
        makeValue(`cput-${ts}`, 'cpu.temp', w * 0.17, h * 0.11, fsMd * 0.95, '#FFB020', true),
        makeValue(`gput-${ts}`, 'gpu.temp', w * 0.83, h * 0.11, fsMd * 0.95, '#7AD3FF', true),
        makeValue(`clk-${ts}`, CLOCK_SENSOR_ID, w * 0.17, h * 0.89, fsMd * 1.0, '#F8FAFC', true),
        makeValue(`wth-${ts}`, 'weather.temp', w * 0.81, h * 0.89, fsMd * 0.95, '#F4EFE6', true),
      ];
      break;
    }
    case 'gif-top': {
      title = 'Верхняя полоса';
      bgColor = '#12151C';
      const y = h * 0.11;
      layers = [
        makeValue(`cput-${ts}`, 'cpu.temp', w * 0.17, y, fsMd * 0.95, '#FFB020', true),
        makeValue(`clk-${ts}`, CLOCK_SENSOR_ID, w * 0.50, y, fsMd * 1.1, '#F8FAFC', true),
        makeValue(`gput-${ts}`, 'gpu.temp', w * 0.83, y, fsMd * 0.95, '#7AD3FF', true),
      ];
      break;
    }
    case 'gif-bottom': {
      title = 'Нижние подковы';
      bgColor = '#12151C';
      const r = Math.max(20, Math.min(34, Math.round(w * 0.095)));
      const by = h - r - 10;
      layers = [
        makeRing(`cput-${ts}`, 'cpu.temp', w * 0.14, by, r, '#FFB020', 'horseshoe', true),
        makeRing(`cpul-${ts}`, 'cpu.load', w * 0.38, by, r, '#FF8C42', 'horseshoe', true),
        makeRing(`gput-${ts}`, 'gpu.temp', w * 0.62, by, r, '#7AD3FF', 'horseshoe', true),
        makeRing(`gpul-${ts}`, 'gpu.load', w * 0.86, by, r, '#B794FF', 'horseshoe', true),
      ];
      break;
    }
    case 'gif-sidebar': {
      title = 'Боковая колонка';
      bgColor = '#12151C';
      const sx = w * 0.18;
      layers = [
        makeValue(`clk-${ts}`, CLOCK_SENSOR_ID, sx, h * 0.16, fsMd * 1.0, '#F8FAFC', true),
        makeValue(`cput-${ts}`, 'cpu.temp', sx, h * 0.40, fsMd * 0.92, '#FFB020', true),
        makeValue(`gput-${ts}`, 'gpu.temp', sx, h * 0.62, fsMd * 0.92, '#7AD3FF', true),
        makeValue(`ram-${ts}`, 'ram.usage', sx, h * 0.84, fsMd * 0.92, '#5EE3A8', true),
      ];
      break;
    }
    case 'analog-classic': {
      title = 'Стрелочные часы';
      bgColor = '#0D1017';
      layers = [
        {
          kind: 'analog_clock',
          id: `aclk-${ts}`,
          x: Math.round(w * 0.5),
          y: Math.round(h * 0.44),
          radius: Math.round(minSide * 0.30),
          color: '#F8FAFC',
          accent_color: '#7AD3FF',
          show_seconds: true,
          show_ticks: true,
          backdrop: false,
        },
        makeValue(`cput-${ts}`, 'cpu.temp', w * 0.22, h * 0.88, fsMd * 0.92, '#FFB020', false),
        makeValue(`gput-${ts}`, 'gpu.temp', w * 0.78, h * 0.88, fsMd * 0.92, '#7AD3FF', false),
      ];
      break;
    }
    case 'media-weather': {
      title = 'Музыка и Погода';
      bgColor = '#10141E';
      layers = [
        makeValue(`clk-${ts}`, CLOCK_SENSOR_ID, w * 0.28, h * 0.15, fsLg * 0.95, '#F8FAFC', false),
        makeValue(`wth-${ts}`, 'weather.temp', w * 0.74, h * 0.15, fsMd * 1.05, '#F4EFE6', false),
        {
          kind: 'music',
          id: `mus-${ts}`,
          x: Math.round(w * 0.5),
          y: Math.round(h * 0.54),
          width: Math.round(w * 0.84),
          font_size: Math.max(12, Math.round(w * 0.044)),
          font_family: 'segoe_ui',
          font_weight: 700,
          color: '#F3F6FC',
          backdrop: true,
          backdrop_opacity: 78,
        },
        makeValue(`cput-${ts}`, 'cpu.temp', w * 0.24, h * 0.89, fsMd * 0.9, '#FFB020', false),
        makeValue(`gput-${ts}`, 'gpu.temp', w * 0.76, h * 0.89, fsMd * 0.9, '#7AD3FF', false),
      ];
      break;
    }
    case 'ai-studio': {
      title = 'AI Студия + ПК';
      bgColor = '#0D111A';
      layers = [
        {
          kind: 'sensor_value',
          id: `ai-gpt-${ts}`,
          sensor_id: 'ai.chatgpt.short',
          label: 'ChatGPT',
          x: Math.round(w * 0.28),
          y: Math.round(h * 0.36),
          font_size: Math.max(26, Math.round(w * 0.10)),
          font_family: 'segoe_ui',
          font_weight: 700,
          color: '#5EE3A8',
          label_color: '#E4EBFA',
          show_unit: true,
          decimals: 0,
          quota_shape: 'horseshoe',
          show_percent: true,
          show_weekly_percent: true,
          show_timer: true,
          paired_quota: true,
          concentric_quota: true,
          backdrop: false,
        },
        {
          kind: 'sensor_value',
          id: `ai-agy-${ts}`,
          sensor_id: 'ai.antigravity.short',
          label: 'Antigravity',
          x: Math.round(w * 0.72),
          y: Math.round(h * 0.36),
          font_size: Math.max(26, Math.round(w * 0.10)),
          font_family: 'segoe_ui',
          font_weight: 700,
          color: '#7AD3FF',
          label_color: '#E4EBFA',
          show_unit: true,
          decimals: 0,
          quota_shape: 'horseshoe',
          show_percent: true,
          show_weekly_percent: true,
          show_timer: true,
          paired_quota: true,
          concentric_quota: true,
          backdrop: false,
        },
        makeValue(`cput-${ts}`, 'cpu.temp', w * 0.18, h * 0.87, fsMd * 0.92, '#FFB020', true),
        makeValue(`clk-${ts}`, CLOCK_SENSOR_ID, w * 0.50, h * 0.87, fsMd * 1.0, '#F8FAFC', true),
        makeValue(`gput-${ts}`, 'gpu.temp', w * 0.82, h * 0.87, fsMd * 0.92, '#7AD3FF', true),
      ];
      break;
    }
    default: {
      title = 'Новая тема';
      layers = [
        makeValue(`clk-${ts}`, CLOCK_SENSOR_ID, w * 0.5, h * 0.22, fsLg, '#F3F6FC', false),
      ];
      break;
    }
  }

  return {
    id: `theme-${ts}`,
    name: uniqueName(title, existingNames),
    background: { kind: 'solid', color: bgColor },
    background_transform: { offset_x: 0, offset_y: 0, scale: 1, fit: 'cover' },
    brightness: 100,
    rotation,
    target_fps: 24,
    layers,
  };
}
