import { useState } from 'react';
import { useLocale } from "../lib/i18n";
import {
  Activity,
  Eye,
  EyeOff,
  AudioWaveform,
  Bot,
  Circle,
  Clock,
  Clock3,
  Download,
  Film,
  FolderOpen,
  Image as ImageIcon,
  Layers,
  Lock,
  LockOpen,
  Minus,
  Music2,
  Palette,
  Plus,
  Trash2,
  TrendingUp,
  Type,
  Upload,
  X,
} from 'lucide-react';
import {
  BACKGROUND_LAYER_ID,
  CLOCK_SENSOR_ID,
  type BackgroundSource,
  type Layer,
  type SensorSnapshot,
  type Theme,
} from '../types';

interface LayerSidebarProps {
  background: BackgroundSource;
  backgroundScale: number;
  layers: Layer[];
  selectedLayerId: string | null;
  sensors: SensorSnapshot;
  themes: Theme[];
  activeThemeId: string;
  onSelectLayer: (id: string) => void;
  onToggleVisibility: (layer: Layer) => void;
  onToggleLayerLock: (layer: Layer) => void;
  onDeleteLayer: (id: string) => void;
  onSelectTheme: (theme: Theme) => void;
  onCreateTheme: () => void;
  onDeleteTheme: (theme: Theme) => void;
  onImportTrcc: () => void;
  onExportTheme: () => void;
  onImportThemeJson: () => void;
}

function backgroundLabel(bg: BackgroundSource, t: (message: string) => string): { title: string; isVideo: boolean } {
  if (bg.kind === 'solid') {
    return { title: `${t("Фон")} · ${bg.color}`, isVideo: false };
  }
  const fileName = bg.path.split(/[\\/]/).pop() ?? bg.path;
  const lower = fileName.toLowerCase();
  const isVideo =
    bg.kind === 'trcc_zt' ||
    lower.endsWith('.mp4') ||
    lower.endsWith('.webm') ||
    lower.endsWith('.mov') ||
    lower.endsWith('.gif');
  return { title: `${t("Фон")} · ${fileName}`, isVideo };
}

export function LayerSidebar({
  background,
  backgroundScale,
  layers,
  selectedLayerId,
  sensors,
  themes,
  activeThemeId,
  onSelectLayer,
  onToggleVisibility,
  onToggleLayerLock,
  onDeleteLayer,
  onSelectTheme,
  onCreateTheme,
  onDeleteTheme,
  onImportTrcc,
  onExportTheme,
  onImportThemeJson,
}: LayerSidebarProps) {
  const { t } = useLocale();
  const [tab, setTab] = useState<'layers' | 'themes'>('layers');

  const formatLive = (layer: Layer): string => {
    if (layer.kind === 'text') return layer.content.slice(0, 10);
    if (layer.kind === 'music') return sensors.music?.source ?? t('Пауза');
    if (layer.kind === 'audio_visualizer') return t('Звук');
    if (layer.kind === 'analog_clock') return t('Часы');
    const reading = sensors.readings.find((r) => r.id === layer.sensor_id);
    if (!reading) return '--';
    if (
      layer.kind === 'sensor_value' &&
      layer.sensor_id === CLOCK_SENSOR_ID &&
      layer.clock_show_seconds === false
    ) {
      return reading.display_text?.slice(0, 5) ?? '--';
    }
    if (reading.display_text) return reading.display_text;
    return `${Math.round(reading.value)}${reading.unit}`;
  };

  const labelOf = (layer: Layer): string => {
    if (layer.kind === 'text') return layer.content.trim() || t('Текст');
    if (layer.kind === 'music') return t('Музыка');
    if (layer.kind === 'audio_visualizer') return t('Эквалайзер');
    if (layer.kind === 'analog_clock') return t('Стрелочные часы');
    if ('sensor_id' in layer && layer.sensor_id === CLOCK_SENSOR_ID) return t('Время');
    if ('sensor_id' in layer && layer.sensor_id === 'weather.temp') return t('Погода');
    if (layer.kind === 'sensor_value' && layer.sensor_id.startsWith('ai.')) {
      return layer.label || layer.sensor_id;
    }
    const reading = sensors.readings.find((r) => r.id === layer.sensor_id);
    return reading?.name || ('label' in layer && layer.label) || t('Датчик');
  };

  const bgInfo = backgroundLabel(background, t);

  return (
    <aside className="panel panel-left">
      <div className="panel-header">
        <div className="tab-bar" role="tablist">
          <button
            type="button"
            role="tab"
            aria-selected={tab === 'layers'}
            className={`tab-btn ${tab === 'layers' ? 'active' : ''}`}
            onClick={() => setTab('layers')}
          >
            <Layers size={13} />
            {t("Слои")}
            <span className="tab-count tabular">{layers.length + 1}</span>
          </button>
          <button
            type="button"
            role="tab"
            aria-selected={tab === 'themes'}
            className={`tab-btn ${tab === 'themes' ? 'active' : ''}`}
            onClick={() => setTab('themes')}
          >
            <Palette size={13} />
            {t("Темы")}
            <span className="tab-count tabular">{themes.length}</span>
          </button>
        </div>
      </div>

      <div className="panel-scroll">
        {tab === 'layers' ? (
          <div className="layer-list">
            {layers.map((layer) => {
              const label = labelOf(layer);
              const isAi =
                layer.kind === 'sensor_value' && layer.sensor_id.startsWith('ai.');
              return (
                <div
                  key={layer.id}
                  className={`layer-row ${selectedLayerId === layer.id ? 'selected' : ''}`}
                  data-hidden={!!layer.hidden}
                  title={label}
                  onClick={() => onSelectLayer(layer.id)}
                  role="button"
                  tabIndex={0}
                  onKeyDown={(e) => e.target === e.currentTarget && e.key === 'Enter' && onSelectLayer(layer.id)}
                >
                  <span className="layer-meta" style={{ borderInlineStartColor: layer.color }}>
                    {layer.kind === 'sensor_value' &&
                      (layer.sensor_id === CLOCK_SENSOR_ID ? (
                        <Clock size={13} />
                      ) : isAi ? (
                        <Bot size={13} />
                      ) : (
                        <Activity size={13} />
                      ))}
                    {layer.kind === 'text' && <Type size={13} />}
                    {layer.kind === 'music' && <Music2 size={13} />}
                    {layer.kind === 'ring_gauge' && <Circle size={13} />}
                    {layer.kind === 'bar_gauge' && <Minus size={13} />}
                    {layer.kind === 'sparkline' && <TrendingUp size={13} />}
                    {layer.kind === 'audio_visualizer' && <AudioWaveform size={13} />}
                    {layer.kind === 'analog_clock' && <Clock3 size={13} />}
                    <span title={label}>{label}
                      <small className="layer-val tabular">{layer.hidden ? t("Скрыт") : formatLive(layer)}</small>
                    </span>
                  </span>
                  <span className="layer-meta">
                    <button type="button" className="btn layer-action"
                      aria-label={t(layer.hidden ? "Показать виджет" : "Скрыть виджет")}
                      title={t(layer.hidden ? "Показать виджет" : "Скрыть виджет")}
                      onClick={event => { event.stopPropagation(); onToggleVisibility(layer); }}>
                      {layer.hidden ? <EyeOff size={15} /> : <Eye size={15} />}
                    </button>
                    <button
                      type="button"
                      className={`btn layer-action ${layer.locked ? 'locked' : ''}`}
                      aria-label={t(layer.locked ? 'Разблокировать слой' : 'Закрепить слой')}
                      title={t(layer.locked ? 'Разблокировать слой' : 'Закрепить слой')}
                      onClick={(event) => {
                        event.stopPropagation();
                        onToggleLayerLock(layer);
                      }}
                    >
                      {layer.locked ? <Lock size={12} /> : <LockOpen size={12} />}
                    </button>
                    <button
                      type="button"
                      className="btn layer-action"
                      title={t("Удалить слой")}
                      onClick={(e) => {
                        e.stopPropagation();
                        onDeleteLayer(layer.id);
                      }}
                    >
                      <Trash2 size={12} />
                    </button>
                  </span>
                </div>
              );
            })}

            <div
              className={`layer-row bg-row ${selectedLayerId === BACKGROUND_LAYER_ID ? 'selected' : ''}`}
              onClick={() => onSelectLayer(BACKGROUND_LAYER_ID)}
              role="button"
              tabIndex={0}
              onKeyDown={(e) => e.target === e.currentTarget && e.key === 'Enter' && onSelectLayer(BACKGROUND_LAYER_ID)}
            >
              <span className="layer-meta">
                {bgInfo.isVideo ? <Film size={13} /> : <ImageIcon size={13} />}
                <span title={bgInfo.title}>{bgInfo.title}</span>
              </span>
              <span className="layer-val tabular">{Math.round(backgroundScale * 100)}%</span>
            </div>
          </div>
        ) : (
          <>
            <button
              type="button"
              className="btn btn-primary"
              style={{ width: '100%', marginBottom: 8 }}
              onClick={onCreateTheme}
            >
              <Plus size={14} /> {t("Создать тему")}
            </button>
            <div className="theme-chip-list">
              {themes.map((theme) => (
                <div className="theme-row" key={theme.id}>
                  <button
                    type="button"
                    className={`theme-chip ${theme.id === activeThemeId ? 'active' : ''}`}
                    onClick={() => onSelectTheme(theme)}
                  >
                    <span>{theme.name}</span>
                    <span className="layer-val tabular">
                      {theme.layers.length + 1} {t("сл.")}
                    </span>
                  </button>
                  <button
                    type="button"
                    className="btn theme-delete"
                    aria-label={t("Удалить тему «{name}»", { name: theme.name })}
                    title={t("Удалить тему")}
                    onClick={() => onDeleteTheme(theme)}
                  >
                    <X size={14} aria-hidden="true" />
                  </button>
                </div>
              ))}
            </div>

            <div style={{ display: 'flex', flexDirection: 'column', gap: 6 }}>
              <button className="btn" style={{ width: '100%' }} onClick={onExportTheme}>
                <Download size={14} /> {t("Сохранить тему в файл")}
              </button>
              <button className="btn" style={{ width: '100%' }} onClick={onImportThemeJson}>
                <Upload size={14} /> {t("Загрузить тему из файла")}
              </button>
              <button className="btn" style={{ width: '100%' }} onClick={onImportTrcc}>
                <FolderOpen size={14} /> {t("Импорт TRCC Theme.zt")}
              </button>
            </div>
          </>
        )}
      </div>
    </aside>
  );
}
