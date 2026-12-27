import { useLocale } from "./lib/i18n";
import { useEffect, useLayoutEffect, useRef, useState } from 'react';
import pkg from '../package.json';
import { fitLayer, getLayerBounds, placeNewLayer } from './lib/layerBounds';
import { buildThemeFromPreset } from './lib/themePresets';
import { Inspector } from './components/Inspector';
import { LayerSidebar } from './components/LayerSidebar';
import { PresetPickerModal } from './components/PresetPickerModal';
import { ScreenStage } from './components/ScreenStage';
import { SettingsModal } from './components/SettingsModal';
import { TopBar } from './components/TopBar';
import {
  applyTheme,
  autoLayoutWidgets,
  checkForUpdates,
  deleteTheme,
  exportThemeFile,
  previewLayers,
  getBootstrapState,
  importBackgroundMedia,
  importThemeFile,
  installUpdate,
  isTauriRuntime,
  importTrccTheme,
  listenPreview,
  listenSensors,
  listenUpdateAvailable,
  pickMediaFile,
  pickTrccFile,
  setPaused,
  setScreenOff,
  stepFrame,
  updateSettings,
} from './lib/ipc';
import {
  BACKGROUND_LAYER_ID,
  CLOCK_SENSOR_ID,
  type AppSettings,
  type ContrastReport,
  type DisplayProfile,
  type DisplayStatus,
  type Layer,
  type LayerBoxes,
  type MediaTransform,
  type SensorSnapshot,
  type Theme,
  type UpdateInfo,
} from './types';

export function App() {
  const { t, setDefaultLanguage } = useLocale();
  const [themeToDelete, setThemeToDelete] = useState<Theme | null>(null);
  const [deletingTheme, setDeletingTheme] = useState(false);
  const deleteDialog = useRef<HTMLDialogElement>(null);
  useEffect(() => {
    if (themeToDelete) deleteDialog.current?.showModal();
  }, [themeToDelete]);
  const [themes, setThemes] = useState<Theme[]>([]);
  const [draft, setDraft] = useState<Theme | null>(null);
  const settingsQueue = useRef(Promise.resolve());
  const confirmedSettings = useRef<AppSettings | null>(null);
  const [settings, setSettings] = useState<AppSettings | null>(null);
  const [profiles, setProfiles] = useState<DisplayProfile[]>([]);
  const [sensors, setSensors] = useState<SensorSnapshot>({ readings: [] });
  const [status, setStatus] = useState<DisplayStatus>({
    connected: false,
    model_name: 'Cooler LCD Studio',
    width: 640,
    height: 480,
    fps: 0,
    paused: false,
    fullscreen_throttled: false,
    error: null,
  });
  const [hiddenQuotaIds, setHiddenQuotaIds] = useState<string[]>([]);
  const [boxes, setBoxes] = useState<LayerBoxes>({});
  const [draggingLayer, setDraggingLayer] = useState(false);
  const [previewBase64, setPreviewBase64] = useState<string | null>(null);
  const [frameIndex, setFrameIndex] = useState(0);
  const [totalFrames, setTotalFrames] = useState(1);
  const [contrast, setContrast] = useState<ContrastReport[]>([]);
  const [selectedLayerId, setSelectedLayerId] = useState<string | null>(null);
  const [showSettings, setShowSettings] = useState(false);
  const [showCreatePreset, setShowCreatePreset] = useState(false);
  const [uiTheme, setUiTheme] = useState<'light' | 'dark'>(() => {
    const saved = localStorage.getItem('cooler-lcd.ui-theme');
    return saved === 'light' ? 'light' : 'dark';
  });
  useEffect(() => {
    document.documentElement.dataset.uiTheme = uiTheme;
    localStorage.setItem('cooler-lcd.ui-theme', uiTheme);
  }, [uiTheme]);
  const [updateInfo, setUpdateInfo] = useState<UpdateInfo | null>(null);
  const [checkingUpdate, setCheckingUpdate] = useState(false);
  const [updating, setUpdating] = useState(false);
  const [updateStatus, setUpdateStatus] = useState<string | null>(null);
  const [aiLayoutBusy, setAiLayoutBusy] = useState(false);
  const [aiLayoutStatus, setAiLayoutStatus] = useState<string | null>(null);
  const [aiUndoSnapshot, setAiUndoSnapshot] = useState<{ before: Theme; after: Theme } | null>(null);
  const currentDraft = useRef(draft);
  const statusTimer = useRef<number | undefined>(undefined);
  useLayoutEffect(() => {
    currentDraft.current = draft;
    if (aiUndoSnapshot && draft !== aiUndoSnapshot.after) setAiUndoSnapshot(null);
  }, [draft, aiUndoSnapshot]);
  useEffect(() => () => window.clearTimeout(statusTimer.current), []);
  const showLayoutStatus = (message: string, duration?: number) => {
    window.clearTimeout(statusTimer.current);
    setAiLayoutStatus(message);
    if (duration) statusTimer.current = window.setTimeout(() => setAiLayoutStatus(null), duration);
  };

  const [error, setError] = useState<string | null>(null);
  const savedTheme = useRef<Theme | null>(null);
  const reportError = (reason: unknown) => setError(String(reason));
  const run = (action: () => Promise<unknown>) => {
    void action().catch(reportError);
  };

  useEffect(() => {
    let disposed = false;
    let lastMediaError: string | null = null;
    const subscriptions: Array<() => void> = [];
    const subscribe = (pending: Promise<() => void>) => {
      pending.then((stop) => {
        if (disposed) stop();
        else subscriptions.push(stop);
      }).catch((reason) => {
        if (!disposed) reportError(reason);
      });
    };

    getBootstrapState().then((boot) => {
      if (disposed) return;
      if (boot.installer_language) setDefaultLanguage(boot.installer_language);
      savedTheme.current = boot.active_theme;
      setThemes(boot.themes);
      setDraft(boot.active_theme);
      confirmedSettings.current = boot.settings;
      setSettings(boot.settings);
      setProfiles(boot.profiles);
      setSensors(boot.sensors);
      setStatus(boot.status);
      setSelectedLayerId(boot.active_theme.layers[0]?.id ?? BACKGROUND_LAYER_ID);
    }).catch((reason) => {
      if (!disposed) reportError(reason);
    });

    subscribe(listenPreview((payload) => {
      if (disposed) return;
      if (payload.media_error && payload.media_error !== lastMediaError) {
        reportError(payload.media_error);
      }
      lastMediaError = payload.media_error;
      setBoxes(payload.boxes);
      setHiddenQuotaIds(payload.hidden_quota_ids ?? []);
      setPreviewBase64(payload.jpeg_base64);
      setFrameIndex(payload.frame_index);
      setTotalFrames(payload.total_frames);
      setContrast(payload.contrast);
      setStatus(payload.status);
    }));
    subscribe(listenSensors((snap) => {
      if (!disposed) setSensors(snap);
    }));
    subscribe(listenUpdateAvailable((info) => {
      if (disposed) return;
      setUpdateInfo(info);
      if (info.update_available) {
        setUpdateStatus(
          info.download_url
            ? `${t("Доступна новая версия:")} ${info.latest_version}`
            : `${t("Найдена версия")} ${info.latest_version} (${t("опубликуйте .exe в GitHub Releases")})`,
        );
      }
    }));

    return () => {
      disposed = true;
      subscriptions.forEach((stop) => stop());
    };
  }, []);

  const pendingPreview = useRef<Theme | null>(null);
  const previewFrame = useRef<number | null>(null);

  useEffect(() => {
    pendingPreview.current = draft;
    if (previewFrame.current !== null || !isTauriRuntime()) return;
    previewFrame.current = requestAnimationFrame(() => {
      previewFrame.current = null;
      const next = pendingPreview.current;
      if (!next || next === savedTheme.current || next.id !== savedTheme.current?.id) return;
      void previewLayers(next.id, next.layers).catch(reportError);
    });
  }, [draft]);

  useEffect(() => () => {
    if (previewFrame.current !== null) cancelAnimationFrame(previewFrame.current);
    previewFrame.current = null;
  }, []);

  const saveQueue = useRef(Promise.resolve());
  const pendingSave = useRef<{ theme: Theme; done: Promise<void> } | null>(null);
  const [failedSave, setFailedSave] = useState<Theme | null>(null);
  const saveDraft = (theme: Theme): Promise<void> => {
    if (pendingSave.current?.theme === theme) return pendingSave.current.done;
    if (theme === savedTheme.current && !pendingSave.current) return Promise.resolve();
    const done = saveQueue.current.then(async () => {
      try {
        const updated = await applyTheme(theme);
        savedTheme.current = theme;
        setThemes(updated);
        setFailedSave(null);
      } catch (reason) {
        setFailedSave(theme);
        if (currentDraft.current === theme) void previewLayers(theme.id, null).catch(reportError);
        throw reason;
      } finally {
        if (pendingSave.current?.theme === theme) pendingSave.current = null;
      }
    });
    pendingSave.current = { theme, done };
    saveQueue.current = done.catch(() => {});
    return done;
  };

  useEffect(() => {
    if (!draft || draggingLayer || themeToDelete || draft === savedTheme.current) return;
    const timer = window.setTimeout(() => run(() => saveDraft(draft)), 120);
    return () => window.clearTimeout(timer);
  }, [draft, draggingLayer, themeToDelete]);

  if (!draft || !settings) {
    return (
      <div className="stage" style={{ height: '100vh' }}>
        <span style={{ color: 'var(--text-2)' }}>{error ?? t("Загрузка Cooler LCD Studio…")}</span>
        {error && <button className="btn" onClick={() => location.reload()}>{t("Повторить")}</button>}
      </div>
    );
  }

  const patchTheme = (patch: Partial<Theme>) => {
    setDraft((prev) => (prev?.id === draft.id ? { ...prev, ...patch } : prev));
  };

  const handleUpdateLayer = (updated: Layer) => {
    setDraft((prev) =>
      prev
        ? {
            ...prev,
            layers: prev.layers.map((l) => (l.id === updated.id ? (isTauriRuntime() ? updated : fitLayer(updated, status.width, status.height)) : l)),
          }
        : prev,
    );
  };

  const appendLayer = (layer: Layer) => {
    const occupied = draft.layers.filter(item => !item.hidden)
      .map(item => boxes[item.id] ?? getLayerBounds(fitLayer(item, status.width, status.height)));
    const fitted = placeNewLayer(layer, occupied, status.width, status.height);
    setDraft(prev => prev ? { ...prev, layers: [...prev.layers, fitted] } : prev);
    setSelectedLayerId(layer.id);
  };

  const handleCreateFromPreset = (presetId: string) => {
    const created = buildThemeFromPreset(
      presetId,
      status.width,
      status.height,
      draft.rotation ?? 0,
      themes.map((th) => th.name),
    );
    setDraft(created);
    setSelectedLayerId(BACKGROUND_LAYER_ID);
    setShowCreatePreset(false);
  };

  const handleAddSensor = () => {
    appendLayer({
      kind: 'sensor_value',
      id: `sensor_value-${Date.now()}`,
      sensor_id: 'cpu.temp',
      label: 'CPU',
      x: Math.round(status.width / 2),
      y: Math.round(status.height / 2),
      font_size: 44,
      font_family: 'segoe_ui',
      font_weight: 700,
      color: '#F4EFE6',
      label_color: '#B4BDD0',
      show_unit: true,
      decimals: 0,
      backdrop: false,
    });
  };

  const handleAddLayer = (kind: 'text' | 'music' | 'clock' | 'sparkline' | 'audio_visualizer' | 'analog_clock' | 'battery' | 'weather') => {
    const id = `${kind}-${Date.now()}`;
    const cx = Math.round(status.width / 2);
    const cy = Math.round(status.height / 2);
    let layer: Layer;
    switch (kind) {
      case 'weather':
        layer = {
          kind: 'sensor_value',
          id,
          sensor_id: 'weather.temp',
          label: '',
          x: cx,
          y: cy,
          font_size: 32,
          font_family: 'segoe_ui',
          font_weight: 700,
          color: '#F4EFE6',
          label_color: '#B4BDD0',
          show_unit: true,
          decimals: 0,
          backdrop: true,
          backdrop_opacity: 65,
        };
        break;
      case 'battery': {
        const devices = sensors.readings.filter(r => r.id.startsWith('battery.'));
        const firstBat = devices.find(r => !draft.layers.some(l => 'sensor_id' in l && l.sensor_id === r.id)) ?? devices[0];
        layer = {
          kind: 'ring_gauge',
          id,
          sensor_id: firstBat?.id ?? 'battery.unassigned',
          label: firstBat ? firstBat.name.replace(/^(?:🔋|🖱️?|⌨️?|🎧|🎮)\s*/, '') : t('Батарея'),
          style: 'horseshoe',
          x: cx,
          y: cy,
          radius: 58,
          thickness: 10,
          min_value: 0,
          max_value: 100,
          color: '#5EE3A8',
          track_color: '#FFFFFF24',
          show_percent: true,
          backdrop: true,
          backdrop_opacity: 65,
        };
        break;
      }
      case 'sparkline':
        layer = {
          kind: 'sparkline',
          id,
          sensor_id: 'cpu.temp',
          label: 'CPU',
          x: Math.round((status.width - 220) / 2),
          y: Math.round((status.height - 96) / 2),
          width: 220,
          height: 96,
          color: '#7AD3FF',
          fill_opacity: 28,
          show_value: true,
          thermo_color: false,
          font_size: 16,
          font_family: 'segoe_ui',
          font_weight: 700,
          backdrop: true,
          backdrop_opacity: 65,
        };
        break;
      case 'audio_visualizer':
        layer = {
          kind: 'audio_visualizer',
          id,
          style: 'bars',
          bars: 14,
          x: Math.round((status.width - 260) / 2),
          y: Math.round(status.height - 110),
          width: 260,
          height: 72,
          color: '#7AD3FF',
          secondary_color: '#5EE3A8',
          sensitivity: 1.0,
          backdrop: false,
        };
        break;
      case 'analog_clock':
        layer = {
          kind: 'analog_clock',
          id,
          x: cx,
          y: cy,
          radius: 76,
          color: '#F4EFE6',
          accent_color: '#7AD3FF',
          show_seconds: true,
          show_ticks: true,
          backdrop: true,
          backdrop_opacity: 55,
        };
        break;
      case 'text':
        layer = {
          kind: 'text',
          id,
          content: 'THERMALRIGHT',
          x: cx,
          y: cy,
          font_size: 28,
          font_family: 'segoe_ui',
          font_weight: 700,
          color: '#F4EFE6',
          backdrop: false,
        };
        break;
      case 'music': {
        const existing = draft.layers.find(item => item.kind === 'music');
        if (existing) {
          if (existing.hidden) handleUpdateLayer({ ...existing, hidden: false });
          setSelectedLayerId(existing.id);
          return;
        }
        layer = {
          kind: 'music',
          id,
          x: cx,
          y: Math.round(status.height * 0.63),
          width: Math.min(290, Math.round(status.width * 0.75)),
          font_size: Math.max(12, Math.min(23, Math.round(status.width / 18))),
          font_family: 'segoe_ui',
          font_weight: 700,
          color: '#F3F6FC',
          backdrop: true,
          backdrop_opacity: 80,
        };
        break;
      }
      case 'clock':
        layer = {
          kind: 'sensor_value',
          id,
          sensor_id: CLOCK_SENSOR_ID,
          label: '',
          x: cx,
          y: cy,
          font_size: 36,
          font_family: 'consolas',
          font_weight: 700,
          color: '#F4EFE6',
          label_color: '#B4BDD0',
          show_unit: false,
          decimals: 0,
          backdrop: false,
        };
        break;
    }
    appendLayer(layer);
  };

  const handleAddAiQuotaLayer = (service: 'chatgpt' | 'antigravity' | 'claude') => {
    const sensor_id = `ai.${service}.short`;
    const existing = draft.layers.find(layer =>
      layer.kind === 'sensor_value' && layer.sensor_id === sensor_id && layer.paired_quota,
    );
    if (existing) {
      if (existing.hidden) handleUpdateLayer({ ...existing, hidden: false });
      setSelectedLayerId(existing.id);
      return;
    }
    const presets = {
      chatgpt: { title: 'ChatGPT', color: '#5EE3A8', column: 0 },
      antigravity: { title: 'Antigravity', color: '#7AD3FF', column: 1 },
      claude: { title: 'Claude', color: '#FFD0A8', column: 2 },
    };
    const { title, color, column } = presets[service];
    const layer: Layer = {
      kind: 'sensor_value',
      id: `ai-${service}-${Date.now()}`,
      sensor_id,
      label: title,
      x: Math.round(status.width * (column + 0.5) / 3),
      y: Math.round(status.height / 2),
      font_size: Math.max(12, Math.min(28, Math.floor(status.width / 17))),
      font_family: 'calibri',
      font_weight: 700,
      color,
      label_color: '#E4EBFA',
      show_unit: true,
      decimals: 0,
      backdrop: false,
      quota_shape: 'horseshoe',
      paired_quota: true,
      concentric_quota: true,
    };
    appendLayer(layer);
  };

  const handleDeleteLayer = (id: string) => {
    const next = draft.layers.filter((l) => l.id !== id);
    patchTheme({ layers: next });
    if (selectedLayerId === id) {
      setSelectedLayerId(next[0]?.id ?? null);
    }
  };

  const handleDeleteTheme = async () => {
    if (!themeToDelete || deletingTheme) return;
    setDeletingTheme(true);
    try {
      if (draft.id !== themeToDelete.id) await saveDraft(draft);
      await saveQueue.current;
      const remaining = await deleteTheme(themeToDelete.id);
      setThemes(remaining);
      setSettings(prev => prev ? {
        ...prev,
        carousel_theme_ids: prev.carousel_theme_ids?.filter(id => id !== themeToDelete.id),
        ...(prev.game_theme_id === themeToDelete.id ? { game_theme_id: null, game_profile_enabled: false } : {}),
      } : prev);
      if (draft.id === themeToDelete.id && remaining[0]) {
        const replacement = remaining[0];
        savedTheme.current = replacement;
        setDraft(replacement);
        setSettings(prev => prev ? { ...prev, active_theme_id: replacement.id } : prev);
        setSelectedLayerId(replacement.layers[0]?.id ?? BACKGROUND_LAYER_ID);
      }
      setThemeToDelete(null);
    } finally {
      setDeletingTheme(false);
    }
  };

  const handlePickBackground = async () => {
    const picked = await pickMediaFile();
    if (!picked) return;
    const path = await importBackgroundMedia(picked);
    const isZt = path.toLowerCase().endsWith('.zt');
    patchTheme({
      background: isZt ? { kind: 'trcc_zt', path } : { kind: 'media', path },
      background_transform: {
        offset_x: 0,
        offset_y: 0,
        scale: 1,
        fit: 'contain',
      },
    });
    setSelectedLayerId(BACKGROUND_LAYER_ID);
  };

  const handleUpdateBackgroundTransform = (next: MediaTransform) => {
    patchTheme({ background_transform: next });
  };

  const handleImportTrcc = async () => {
    const path = await pickTrccFile();
    if (!path) return;
    await saveDraft(draft);
    const imported = await importTrccTheme(path);
    savedTheme.current = imported;
    setDraft(imported);
    setSelectedLayerId(imported.layers[0]?.id ?? BACKGROUND_LAYER_ID);
    setThemes((prev) => [imported, ...prev.filter((t) => t.id !== imported.id)]);
  };

  const handleExportTheme = async () => {
    await saveDraft(draft);
    await exportThemeFile(draft.id, draft.name);
  };

  const handleImportThemeJson = async () => {
    await saveDraft(draft);
    const imported = await importThemeFile();
    if (!imported) return;
    savedTheme.current = imported;
    setDraft(imported);
    setSelectedLayerId(imported.layers[0]?.id ?? BACKGROUND_LAYER_ID);
    setThemes((prev) => [imported, ...prev.filter((t) => t.id !== imported.id)]);
  };

  const handleTogglePause = async () => {
    const next = await setPaused(!status.paused);
    setStatus((prev) => ({ ...prev, paused: next }));
  };

  const handleToggleScreenOff = async () => {
    const next = await setScreenOff(!status.screen_off);
    setStatus((prev) => ({ ...prev, screen_off: next }));
  };

  const handleStepFrame = async (delta: number) => {
    await stepFrame(delta);
    setStatus((prev) => ({ ...prev, paused: true }));
  };

  const handleSaveSettings = async (next: AppSettings) => {
    setSettings(next);
    const save = settingsQueue.current.then(async () => {
      try {
        const updated = await updateSettings(next);
        confirmedSettings.current = updated;
        setSettings(current => current === next ? updated : current);
      } catch (reason) {
        setSettings(current => current === next ? confirmedSettings.current : current);
        throw reason;
      }
    });
    settingsQueue.current = save.catch(() => {});
    await save;
  };

  const handleAutoLayout = async () => {
    if (!draft || aiLayoutBusy || draft.layers.every(layer => layer.locked || layer.hidden)) return;
    setAiLayoutBusy(true);
    showLayoutStatus(t("ИИ анализирует фон и расставляет виджеты…"));
    try {
      const result = await autoLayoutWidgets(draft);
      if (currentDraft.current !== draft) {
        showLayoutStatus(t("Тема изменилась. Расстановка отменена."), 5000);
        return;
      }
      const after = { ...draft, layers: result.layers };
      setAiUndoSnapshot({ before: draft, after });
      setDraft(prev => prev === draft ? after : prev);
      const shortModel = result.model.split('/').pop()?.replace(':free', '') ?? 'AI';
      showLayoutStatus(shortModel === "local" ? t("ИИ недоступен. Расставлено на ПК.") : `${t("Готово")} (${shortModel})`, 5000);
    } catch (reason) {
      if (currentDraft.current !== draft) {
        showLayoutStatus('');
        return;
      }
      const msg = String(reason).replace(/^Error:\s*/, '');
      showLayoutStatus(msg, 7000);
    } finally {
      setAiLayoutBusy(false);
    }
  };

  const handleUndoAutoLayout = () => {
    if (!aiUndoSnapshot || aiUndoSnapshot.after !== draft || aiLayoutBusy) return;
    setDraft(prev => prev === aiUndoSnapshot.after ? { ...aiUndoSnapshot.before } : prev);
    setAiUndoSnapshot(null);
    showLayoutStatus(t("Расположение возвращено"), 3500);
  };

  const handleCheckUpdates = async () => {
    setCheckingUpdate(true);
    setUpdateStatus(null);
    try {
      const info = await checkForUpdates();
      setUpdateInfo(info);
      if (info.update_available) {
        setUpdateStatus(
          info.download_url
            ? `${t("Доступна новая версия:")} ${info.latest_version}`
            : `${t("Найдена версия")} ${info.latest_version} (${t("опубликуйте .exe в GitHub Releases")})`,
        );
      } else {
        setUpdateStatus(`${t("Установлена последняя версия")} (${info.current_version})`);
      }
    } catch (reason) {
      setUpdateStatus(String(reason));
    } finally {
      setCheckingUpdate(false);
    }
  };

  const handleInstallUpdate = async () => {
    if (!updateInfo?.download_url) return;
    setUpdating(true);
    setUpdateStatus(t("Скачивание и установка обновления…"));
    try {
      await installUpdate(updateInfo.download_url, updateInfo.asset_name);
    } catch (reason) {
      setUpdating(false);
      setUpdateStatus(String(reason));
      reportError(reason);
    }
  };

  const selectedLayer = draft.layers.find((l) => l.id === selectedLayerId) ?? null;

  return (
    <div className="app-shell">
      {error && (
        <div className="error-banner" role="alert">
          <span>{error}</span>
          <button className="btn" onClick={() => setError(null)}>{t("Закрыть")}</button>
        </div>
      )}
      <TopBar
        themeName={draft.name}
        appVersion={`v${pkg.version}`}
        uiTheme={uiTheme}
        screenOff={Boolean(status.screen_off)}
        status={status}
        updateInfo={updateInfo}
        updating={updating}
        onNameChange={(name) => patchTheme({ name })}
        onToggleUiTheme={() => setUiTheme((prev) => (prev === 'light' ? 'dark' : 'light'))}
        onToggleScreenOff={() => run(handleToggleScreenOff)}
        onInstallUpdate={() => run(handleInstallUpdate)}
        onOpenSettings={() => setShowSettings(true)}
      />

      <div className="workspace">
        <LayerSidebar
          background={draft.background}
          backgroundScale={draft.background_transform?.scale ?? 1}
          layers={draft.layers}
          selectedLayerId={selectedLayerId}
          sensors={sensors}
          themes={themes}
          activeThemeId={draft.id}
          onSelectLayer={setSelectedLayerId}
          onToggleVisibility={layer => handleUpdateLayer({ ...layer, hidden: !layer.hidden })}
          onToggleLayerLock={layer => handleUpdateLayer({ ...layer, locked: !layer.locked })}
          onDeleteLayer={handleDeleteLayer}
          onSelectTheme={theme => run(async () => {
            if (theme.id === draft.id) return;
            await saveDraft(draft);
            if (currentDraft.current !== draft) return;
            setDraft(theme);
            setSelectedLayerId(theme.layers[0]?.id ?? BACKGROUND_LAYER_ID);
          })}
          onCreateTheme={() => run(async () => {
            await saveDraft(draft);
            setShowCreatePreset(true);
          })}
          onDeleteTheme={setThemeToDelete}
          onImportTrcc={() => run(handleImportTrcc)}
          onExportTheme={() => run(handleExportTheme)}
          onImportThemeJson={() => run(handleImportThemeJson)}
        />

        <ScreenStage
          theme={draft}
          status={status}
          sensors={sensors}
          previewBase64={previewBase64}
          boxes={boxes}
          hiddenQuotaIds={hiddenQuotaIds}
          onDraggingLayer={setDraggingLayer}
          frameIndex={frameIndex}
          totalFrames={totalFrames}
          selectedLayerId={selectedLayerId}
          onSelectLayer={setSelectedLayerId}
          onUpdateLayer={handleUpdateLayer}
          onUpdateBackgroundTransform={handleUpdateBackgroundTransform}
          onTogglePause={() => run(handleTogglePause)}
          onStepFrame={(value) => run(() => handleStepFrame(value))}
          onAddSensor={handleAddSensor}
          onAddLayer={handleAddLayer}
          onAddAiQuotaLayer={handleAddAiQuotaLayer}
          onAutoLayout={() => run(handleAutoLayout)}
          onUndoAutoLayout={aiUndoSnapshot?.after === draft ? handleUndoAutoLayout : undefined}
          saveState={failedSave === draft ? 'failed' : draft === savedTheme.current ? 'saved' : 'saving'}
          onRetrySave={() => run(() => saveDraft(draft))}
          aiLayoutBusy={aiLayoutBusy}
          aiLayoutStatus={aiLayoutStatus}
        />

        <Inspector
          key={draft.id + "/" + selectedLayerId}
          theme={draft}
          screenWidth={status.width}
          screenHeight={status.height}
          selectedLayerId={selectedLayerId}
          layerBox={boxes[selectedLayerId ?? '']}
          selectedLayer={selectedLayer}
          sensors={sensors}
          contrastReports={contrast}
          weatherCity={settings.weather_city ?? ''}
          onChangeWeatherCity={(city) => run(() => handleSaveSettings({ ...settings, weather_city: city }))}
          onUpdateLayer={handleUpdateLayer}
          onUpdateBackgroundTransform={handleUpdateBackgroundTransform}
          onPickBackground={() => run(handlePickBackground)}
          onUpdateTheme={patchTheme}
        />
      </div>

      {themeToDelete && (
        <dialog ref={deleteDialog} className="modal theme-delete-dialog" aria-labelledby="delete-theme-title"
          onCancel={event => {
            event.preventDefault();
            if (!deletingTheme) setThemeToDelete(null);
          }}>
          <h2 id="delete-theme-title">{t("Точно удалить?")}</h2>
          <p>{t("Тема «{name}» будет удалена.", { name: themeToDelete.name })}</p>
          <div className="theme-delete-actions">
            <button type="button" className="btn" autoFocus disabled={deletingTheme}
              onClick={() => setThemeToDelete(null)}>{t("Отмена")}</button>
            <button type="button" className="btn theme-delete" disabled={deletingTheme}
              onClick={() => run(handleDeleteTheme)}>{t("Удалить")}</button>
          </div>
        </dialog>
      )}

      {showCreatePreset && (
        <PresetPickerModal
          onPick={handleCreateFromPreset}
          onClose={() => setShowCreatePreset(false)}
        />
      )}

      {showSettings && (
        <SettingsModal
          settings={settings}
          appVersion={`v${pkg.version}`}
          sensors={sensors}
          profiles={profiles}
          themes={themes}
          updateInfo={updateInfo}
          checkingUpdate={checkingUpdate}
          updating={updating}
          updateStatus={updateStatus}
          onCheckUpdates={() => run(handleCheckUpdates)}
          onInstallUpdate={() => run(handleInstallUpdate)}
          onSave={(value) => run(() => handleSaveSettings(value))}
          onClose={() => setShowSettings(false)}
        />
      )}
    </div>
  );
}
