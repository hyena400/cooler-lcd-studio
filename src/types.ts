export type BackgroundSource =
  | { kind: 'solid'; color: string }
  | { kind: 'media'; path: string }
  | { kind: 'trcc_zt'; path: string };

export type GaugeStyle = 'horseshoe' | 'circle' | 'semi';
export type SensorShape = 'value' | 'bar' | GaugeStyle;

export const SENSOR_SHAPES = [
  ['value', 'Число'],
  ['circle', 'Кольцо'],
  ['horseshoe', 'Подкова'],
  ['semi', 'Полукруг'],
  ['bar', 'Шкала'],
] as const satisfies readonly (readonly [SensorShape, string])[];

export type QuotaShape = 'card' | 'ring' | 'horseshoe' | 'bar' | 'text';

export type Layer = { locked?: boolean; rotation?: number } & (
  | {
      kind: 'sensor_value';
      id: string;
      sensor_id: string;
      label: string;
      x: number;
      y: number;
      font_size: number;
      font_family?: string;
      font_weight?: number;
      color: string;
      label_color: string;
      show_unit: boolean;
      decimals: number;
      clock_show_seconds?: boolean;
      quota_shape?: QuotaShape;
      show_percent?: boolean;
      show_weekly_percent?: boolean;
      weekly_percent_font_size?: number | null;
      show_timer?: boolean;
      paired_quota?: boolean;
      concentric_quota?: boolean;
      quota_outer_stroke?: number | null;
      quota_inner_stroke?: number | null;
      quota_inner_offset_y?: number;
      quota_arc_gap?: number;
      quota_radius?: number | null;
      backdrop: boolean;
      backdrop_color?: string | null;
      backdrop_opacity?: number | null;
    }
  | {
      kind: 'text';
      id: string;
      content: string;
      x: number;
      y: number;
      font_size: number;
      font_family?: string;
      font_weight?: number;
      color: string;
      backdrop: boolean;
      backdrop_color?: string | null;
      backdrop_opacity?: number | null;
    }
  | {
      kind: 'ring_gauge';
      id: string;
      sensor_id: string;
      label?: string;
      style?: GaugeStyle;
      font_family?: string;
      font_weight?: number | null;
      font_size?: number | null;
      show_percent?: boolean;
      x: number;
      y: number;
      radius: number;
      thickness: number;
      min_value: number;
      max_value: number;
      color: string;
      track_color: string;
      backdrop?: boolean;
      backdrop_color?: string | null;
      backdrop_opacity?: number | null;
    }
  | {
      kind: 'music';
      id: string;
      x: number;
      y: number;
      width: number;
      font_size: number;
      font_family?: string;
      font_weight?: number;
      color: string;
      backdrop?: boolean;
      backdrop_color?: string | null;
      backdrop_opacity?: number | null;
    }
  | {
      kind: 'bar_gauge';
      id: string;
      sensor_id: string;
      x: number;
      y: number;
      width: number;
      height: number;
      min_value: number;
      max_value: number;
      color: string;
      track_color: string;
      backdrop?: boolean;
      backdrop_color?: string | null;
      backdrop_opacity?: number | null;
    });

export const BACKGROUND_LAYER_ID = '__background__';
export const CLOCK_SENSOR_ID = 'system.time';

export type SensorLayer = Extract<Layer, { sensor_id: string }>;

export type BackgroundFit = 'contain' | 'cover' | 'stretch';

export interface MediaTransform {
  offset_x: number;
  offset_y: number;
  scale: number;
  fit?: BackgroundFit;
}

export interface Theme {
  id: string;
  name: string;
  background: BackgroundSource;
  background_transform: MediaTransform;
  brightness: number;
  rotation: number;
  target_fps: number;
  layers: Layer[];
}

export interface AppSettings {
  active_theme_id: string;
  model_override_id: string | null;
  minimize_to_tray: boolean;
  throttle_on_fullscreen: boolean;
  autostart: boolean;
  screen_off?: boolean;
  paused?: boolean;
  auto_check_updates?: boolean;
}

export interface UpdateInfo {
  current_version: string;
  latest_version: string;
  update_available: boolean;
  release_url: string;
  download_url?: string | null;
  asset_name?: string | null;
  notes?: string | null;
}

export interface DisplayProfile {
  id: string;
  name: string;
  width: number;
  height: number;
  format: 'jpeg' | 'rgb565_le' | 'rgb565_be';
  default_rotation: number;
}

export type SensorCategory = 'cpu' | 'gpu' | 'memory' | 'storage' | 'ai' | 'system';

export interface SensorReading {
  id: string;
  name: string;
  category: SensorCategory;
  value: number;
  unit: string;
  display_text?: string | null;
}

export interface SensorSnapshot {
  readings: SensorReading[];
  music?: { title: string; artist: string; source: string; position: number; duration?: number | null } | null;
  quota_from_file?: boolean;
  quota_error?: string | null;
}

export interface DisplayStatus {
  connected: boolean;
  model_name: string;
  width: number;
  height: number;
  fps: number;
  paused: boolean;
  screen_off?: boolean;
  fullscreen_throttled: boolean;
  error: string | null;
}

export interface ContrastReport {
  layer_id: string;
  ratio: number;
  passes_aa: boolean;
}

export interface LayerBox {
  left: number;
  top: number;
  width: number;
  height: number;
  x: number;
  y: number;
}

export type LayerBoxes = Record<string, LayerBox>;

export interface PreviewPayload {
  boxes: LayerBoxes;
  media_error: string | null;
  jpeg_base64: string;
  frame_index: number;
  total_frames: number;
  contrast: ContrastReport[];
  status: DisplayStatus;
}

export interface DetectedUsbScreen {
  vid: string;
  pid: string;
  transport: string;
  product: string;
}

export interface HardwareDiagnostics {
  cpu_vendor: string;
  cpu_temp_source: string;
  gpu_backend: string;
  gpu_name: string | null;
  usb_screens: DetectedUsbScreen[];
  trcc_processes: string[];
  has_ffmpeg: boolean;
  has_python: boolean;
  has_pawnio: boolean;
  has_thermi: boolean;
}

export interface BootstrapState {
  installer_language?: 'en' | 'ru' | 'zh-CN' | null;
  themes: Theme[];
  active_theme: Theme;
  settings: AppSettings;
  profiles: DisplayProfile[];
  sensors: SensorSnapshot;
  status: DisplayStatus;
}
