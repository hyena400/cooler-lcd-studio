import { invoke } from '@tauri-apps/api/core';
import { listen, type UnlistenFn } from '@tauri-apps/api/event';
import { open, save } from '@tauri-apps/plugin-dialog';
import pkg from '../../package.json';
import { CLOCK_SENSOR_ID } from '../types';
import type {
  Layer,
  AppSettings,
  BootstrapState,
  GifResult,
  HardwareDiagnostics,
  PreviewPayload,
  SensorSnapshot,
  Theme,
  UpdateInfo,
  WirelessBattery,
} from '../types';

export function isTauriRuntime(): boolean {
  return typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window;
}

const DEMO_THEME: Theme = {
  id: 'starter-obsidian',
  name: 'Obsidian Telemetry',
  background: { kind: 'solid', color: '#12151C' },
  background_transform: { offset_x: 0, offset_y: 0, scale: 1, fit: 'contain' },
  brightness: 100,
  rotation: 0,
  target_fps: 24,
  layers: [
    {
      kind: 'ring_gauge',
      id: 'ring-cpu',
      sensor_id: 'cpu.temp',
      x: 165,
      y: 240,
      radius: 96,
      thickness: 14,
      min_value: 20,
      max_value: 100,
      color: '#7AD3FF',
      track_color: '#252A36',
    },
    {
      kind: 'sensor_value',
      id: 'val-cpu',
      sensor_id: 'cpu.temp',
      label: 'CPU',
      x: 165,
      y: 240,
      font_size: 46,
      color: '#F4EFE6',
      label_color: '#9AA3B5',
      show_unit: true,
      decimals: 0,
      backdrop: false,
    },
    {
      kind: 'ring_gauge',
      id: 'ring-gpu',
      sensor_id: 'gpu.temp',
      x: 475,
      y: 240,
      radius: 96,
      thickness: 14,
      min_value: 20,
      max_value: 95,
      color: '#FFB020',
      track_color: '#252A36',
    },
    {
      kind: 'sensor_value',
      id: 'val-gpu',
      sensor_id: 'gpu.temp',
      label: 'GPU',
      x: 475,
      y: 240,
      font_size: 46,
      color: '#F4EFE6',
      label_color: '#9AA3B5',
      show_unit: true,
      decimals: 0,
      backdrop: false,
    },
    {
      kind: 'bar_gauge',
      id: 'bar-ram',
      sensor_id: 'ram.load',
      x: 120,
      y: 410,
      width: 400,
      height: 12,
      min_value: 0,
      max_value: 100,
      color: '#5DD39E',
      track_color: '#252A36',
    },
  ],
};

const DEMO_BOOTSTRAP: BootstrapState = {
  themes: [DEMO_THEME],
  active_theme: DEMO_THEME,
  settings: {
    active_theme_id: DEMO_THEME.id,
    model_override_id: null,
    minimize_to_tray: true,
    throttle_on_fullscreen: true,
    autostart: false,
  },
  profiles: [
    {
      id: 'mjolnir_vision_360',
      name: 'Mjolnir Vision 360 / Pro',
      width: 640,
      height: 480,
      format: 'jpeg',
      default_rotation: 0,
    },
    {
      id: 'grand_vision',
      name: 'Grand Vision / Hyper Vision',
      width: 480,
      height: 480,
      format: 'jpeg',
      default_rotation: 0,
    },
    {
      id: 'frozen_warframe_ultra',
      name: 'Frozen Warframe Ultra (180°)',
      width: 480,
      height: 480,
      format: 'jpeg',
      default_rotation: 180,
    },
    {
      id: 'rgb565_320x320',
      name: 'Thermalright 320×320 (RGB565)',
      width: 320,
      height: 320,
      format: 'rgb565_le',
      default_rotation: 0,
    },
  ],
  sensors: {
    readings: [
      { id: 'cpu.temp', name: 'CPU Temp', category: 'cpu', value: 54, unit: '°C' },
      { id: 'cpu.load', name: 'CPU Load', category: 'cpu', value: 28, unit: '%' },
      { id: 'gpu.temp', name: 'GPU Temp', category: 'gpu', value: 47, unit: '°C' },
      { id: 'gpu.load', name: 'GPU Load', category: 'gpu', value: 35, unit: '%' },
      { id: 'ram.load', name: 'RAM Usage', category: 'memory', value: 62, unit: '%' },
      { id: 'disk.usage', name: 'Disk Usage', category: 'storage', value: 48, unit: '%' },
    ],
  },
  status: {
    connected: false,
    model_name: 'Mjolnir Vision 360 / Pro (Preview)',
    width: 640,
    height: 480,
    fps: 24,
    paused: false,
    fullscreen_throttled: false,
    error: 'Демо-режим браузера (запустите через Tauri для USB)',
  },
};

export async function getBootstrapState(): Promise<BootstrapState> {
  if (!isTauriRuntime()) return { ...DEMO_BOOTSTRAP, sensors: demoSensors() };
  return invoke<BootstrapState>('get_bootstrap_state');
}

function demoSensors(): SensorSnapshot {
  const now = new Date();
  const localTime = [now.getHours(), now.getMinutes(), now.getSeconds()];
  return {
    readings: [...DEMO_BOOTSTRAP.sensors.readings, {
      id: CLOCK_SENSOR_ID, name: 'Время', category: 'system', unit: '',
      value: localTime[0] * 3600 + localTime[1] * 60 + localTime[2],
      display_text: localTime.map(n => String(n).padStart(2, '0')).join(':'),
    }],
  };
}

export async function previewLayers(themeId: string, layers: Layer[] | null): Promise<void> {
  if (isTauriRuntime()) await invoke('preview_layers', { themeId, layers });
}

export async function applyTheme(theme: Theme): Promise<Theme[]> {
  if (!isTauriRuntime()) return [theme];
  return invoke<Theme[]>('apply_theme', { theme });
}

export async function deleteTheme(themeId: string): Promise<Theme[]> {
  if (!isTauriRuntime()) return [DEMO_THEME];
  return invoke<Theme[]>('delete_theme', { themeId });
}

export async function setPaused(paused: boolean): Promise<boolean> {
  if (!isTauriRuntime()) return paused;
  return invoke<boolean>('set_paused', { paused });
}

export async function setScreenOff(off: boolean): Promise<boolean> {
  if (!isTauriRuntime()) return off;
  return invoke<boolean>('set_screen_off', { off });
}

export async function stepFrame(delta: number): Promise<void> {
  if (!isTauriRuntime()) return;
  await invoke<void>('step_frame', { delta });
}

export async function relaunchAsAdmin(): Promise<void> {
  if (!isTauriRuntime()) return;
  await invoke<void>('relaunch_as_admin');
}

export async function updateSettings(settings: AppSettings): Promise<AppSettings> {
  if (!isTauriRuntime()) return settings;
  return invoke<AppSettings>('update_settings', { settings });
}

export async function checkForUpdates(): Promise<UpdateInfo> {
  if (!isTauriRuntime()) {
    return {
      current_version: `v${pkg.version}`,
      latest_version: `v${pkg.version}`,
      update_available: false,
      release_url: 'https://github.com/hyena400/cooler-lcd-studio/releases',
    };
  }
  return invoke<UpdateInfo>('check_for_updates');
}

export async function installUpdate(
  downloadUrl: string,
  assetName?: string | null,
): Promise<void> {
  if (!isTauriRuntime()) return;
  await invoke<void>('install_update', { downloadUrl, assetName: assetName ?? null });
}

export async function importTrccTheme(path: string): Promise<Theme> {
  if (!isTauriRuntime()) {
    return {
      ...DEMO_THEME,
      id: 'trcc-demo',
      name: 'TRCC · Imported',
      background: { kind: 'trcc_zt', path },
    };
  }
  return invoke<Theme>('import_trcc_theme', { path });
}

export async function pickMediaFile(): Promise<string | null> {
  if (!isTauriRuntime()) return null;
  const selected = await open({
    multiple: false,
    filters: [
      {
        name: 'Media & TRCC Themes',
        extensions: ['png', 'bmp', 'jpg', 'jpeg', 'webp', 'gif', 'mp4', 'webm', 'mov', 'mkv', 'avi', 'zt'],
      },
    ],
  });
  return typeof selected === 'string' ? selected : null;
}

export async function pickTrccFile(): Promise<string | null> {
  if (!isTauriRuntime()) return null;
  const selected = await open({
    multiple: false,
    filters: [{ name: 'TRCC Theme (Theme.zt)', extensions: ['zt'] }],
  });
  return typeof selected === 'string' ? selected : null;
}

export async function listenPreview(
  cb: (payload: PreviewPayload) => void,
): Promise<UnlistenFn> {
  if (!isTauriRuntime()) return () => {};
  return listen<PreviewPayload>('preview-frame', (e) => cb(e.payload));
}

export async function listenSensors(
  cb: (snapshot: SensorSnapshot) => void,
): Promise<UnlistenFn> {
  if (!isTauriRuntime()) {
    const timer = window.setInterval(() => cb(demoSensors()), 1000);
    return () => window.clearInterval(timer);
  }
  return listen<SensorSnapshot>('sensors-updated', (e) => cb(e.payload));
}

export async function listenUpdateAvailable(
  cb: (info: UpdateInfo) => void,
): Promise<UnlistenFn> {
  if (!isTauriRuntime()) return () => {};
  return listen<UpdateInfo>('update-available', (e) => cb(e.payload));
}

export async function getDiagnostics(): Promise<HardwareDiagnostics> {
  if (!isTauriRuntime()) {
    return {
      cpu_vendor: 'AMD / Intel (Demo)',
      cpu_temp_source: 'Demo',
      gpu_backend: 'NVIDIA NVML (Demo)',
      gpu_name: 'Demo GPU',
      usb_screens: [],
      trcc_processes: [],
      has_ffmpeg: true,
      has_python: true,
      has_pawnio: false,
      has_thermi: false,
    };
  }
  return invoke<HardwareDiagnostics>('get_diagnostics');
}

export async function stopTrcc(): Promise<number> {
  if (!isTauriRuntime()) return 0;
  return invoke<number>('stop_trcc');
}

export async function refreshWirelessBatteries(): Promise<WirelessBattery[]> {
  if (!isTauriRuntime()) return [];
  return invoke<WirelessBattery[]>('refresh_wireless_batteries');
}

export async function exportThemeFile(themeId: string, themeName: string): Promise<boolean> {
  if (!isTauriRuntime()) return false;
  const dest = await save({
    defaultPath: `${themeName.replace(/[^\w\-а-яА-ЯёЁ ]+/g, '_')}.clcd.json`,
    filters: [{ name: 'Cooler LCD Theme', extensions: ['json'] }],
  });
  if (!dest) return false;
  await invoke('export_theme', { themeId, destPath: dest });
  return true;
}

export async function importThemeFile(): Promise<Theme | null> {
  if (!isTauriRuntime()) return null;
  const path = await open({
    multiple: false,
    filters: [{ name: 'Cooler LCD Theme', extensions: ['json'] }],
  });
  if (typeof path !== 'string') return null;
  return invoke<Theme>('import_theme_json', { path });
}

export interface CitySuggestion {
  name: string;
  admin1: string;
  country: string;
}

export async function searchWeatherCities(query: string): Promise<CitySuggestion[]> {
  if (!isTauriRuntime()) return [];
  return invoke<CitySuggestion[]>('search_weather_cities', { query });
}

export async function searchGifs(query: string): Promise<GifResult[]> {
  if (!isTauriRuntime()) return [];
  return invoke<GifResult[]>('search_gifs', { query });
}

export async function downloadGifBackground(url: string): Promise<string> {
  if (!isTauriRuntime()) return '';
  return invoke<string>('download_gif_background', { url });
}

export async function importBackgroundMedia(path: string): Promise<string> {
  if (!isTauriRuntime()) return path;
  return invoke<string>('import_background_media', { path });
}

export interface AiLayoutResult {
  layers: Layer[];
  model: string;
}

export async function autoLayoutWidgets(theme: Theme): Promise<AiLayoutResult> {
  if (!isTauriRuntime()) {
    return { layers: theme.layers, model: 'demo' };
  }
  return invoke<AiLayoutResult>('auto_layout_widgets', { theme });
}
