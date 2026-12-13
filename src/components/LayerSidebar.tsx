import { useLocale } from "../lib/i18n";
import {
  Activity,
  Bot,
  Circle,
  Film,
  FolderOpen,
  Image as ImageIcon,
  Minus,
  Trash2,
  X,
  Type,
} from 'lucide-react';
import {
  BACKGROUND_LAYER_ID,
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
  onAddLayer: (kind: Layer['kind']) => void;
  onAddAiQuotaLayer: (service: 'chatgpt' | 'antigravity' | 'claude') => void;
  onDeleteLayer: (id: string) => void;
  onSelectTheme: (theme: Theme) => void;
  onDeleteTheme: (theme: Theme) => void;
  onImportTrcc: () => void;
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
  onAddLayer,
  onAddAiQuotaLayer,
  onDeleteLayer,
  onSelectTheme,
  onDeleteTheme,
  onImportTrcc,
}: LayerSidebarProps) {
  const { t } = useLocale();
  const formatLive = (layer: Layer): string => {
    if (layer.kind === 'text') return layer.content.slice(0, 10);
    const reading = sensors.readings.find((r) => r.id === layer.sensor_id);
    if (!reading) return '--';
    if (reading.display_text) return reading.display_text;
    return `${Math.round(reading.value)}${reading.unit}`;
  };

  const labelOf = (layer: Layer): string => {
    switch (layer.kind) {
      case 'sensor_value':
        return layer.label || layer.sensor_id;
      case 'text':
        return t("Текст");
      case 'ring_gauge':
        return `${t("Кольцо")} · ${layer.sensor_id}`;
      case 'bar_gauge':
        return `${t("Шкала")} · ${layer.sensor_id}`;
    }
  };

  const bgInfo = backgroundLabel(background, t);

  return (
    <aside className="panel panel-left">
      <div className="panel-section">
        <h2 className="section-title">{t("Слои")}</h2>
        <div className="layer-list">
          {layers.map((layer) => (
            <div
              key={layer.id}
              className={`layer-row ${selectedLayerId === layer.id ? 'selected' : ''}`}
              onClick={() => onSelectLayer(layer.id)}
              role="button"
              tabIndex={0}
              onKeyDown={(e) => e.key === 'Enter' && onSelectLayer(layer.id)}
            >
              <span className="layer-meta">
                {layer.kind === 'sensor_value' && <Activity size={13} />}
                {layer.kind === 'text' && <Type size={13} />}
                {layer.kind === 'ring_gauge' && <Circle size={13} />}
                {layer.kind === 'bar_gauge' && <Minus size={13} />}
                <span>{labelOf(layer)}</span>
              </span>
              <span className="layer-meta">
                <span className="layer-val tabular">{formatLive(layer)}</span>
                <button
                  className="btn btn-icon"
                  style={{ padding: 2, border: 'none', background: 'transparent' }}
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
          ))}

          {/* Background image/video layer at bottom of the layer stack */}
          <div
            className={`layer-row ${selectedLayerId === BACKGROUND_LAYER_ID ? 'selected' : ''}`}
            onClick={() => onSelectLayer(BACKGROUND_LAYER_ID)}
            role="button"
            tabIndex={0}
            onKeyDown={(e) => e.key === 'Enter' && onSelectLayer(BACKGROUND_LAYER_ID)}
            style={{
              marginTop: 4,
              borderTop: '1px solid var(--border)',
              paddingTop: 8,
            }}
          >
            <span className="layer-meta" style={{ overflow: 'hidden' }}>
              {bgInfo.isVideo ? <Film size={13} /> : <ImageIcon size={13} />}
              <span
                style={{
                  overflow: 'hidden',
                  textOverflow: 'ellipsis',
                  whiteSpace: 'nowrap',
                }}
                title={bgInfo.title}
              >
                {bgInfo.title}
              </span>
            </span>
            <span className="layer-val tabular">{Math.round(backgroundScale * 100)}%</span>
          </div>
        </div>

        <div className="add-grid">
          <button className="btn" onClick={() => onAddLayer('sensor_value')}>
            <Activity size={13} /> {t("Сенсор")} </button>
          <button className="btn" onClick={() => onAddLayer('text')}>
            <Type size={13} /> {t("Текст")} </button>
          <button className="btn" onClick={() => onAddLayer('ring_gauge')}>
            <Circle size={13} /> {t("Кольцо")} </button>
          <button className="btn" onClick={() => onAddLayer('bar_gauge')}>
            <Minus size={13} /> {t("Шкала")} </button>
          <h3 className="section-title" style={{ gridColumn: 'span 2', margin: '10px 0 2px' }}>{t("AI Токены")}</h3>
          <button className="btn" onClick={() => onAddAiQuotaLayer('chatgpt')}>
            <Bot size={13} /> ChatGPT
          </button>
          <button className="btn" onClick={() => onAddAiQuotaLayer('antigravity')}>
            <Bot size={13} /> Antigravity
          </button>
          <button className="btn" onClick={() => onAddAiQuotaLayer('claude')}>
            <Bot size={13} /> Claude
          </button>
        </div>
      </div>

      <div className="panel-section" style={{ flex: 1 }}>
        <h2 className="section-title">{t("Мои темы")}</h2>
        <div className="theme-chip-list">
          {themes.map((theme) => (
            <div className="theme-row" key={theme.id}>
              <button
                type="button"
                className={`theme-chip ${theme.id === activeThemeId ? 'active' : ''}`}
                onClick={() => onSelectTheme(theme)}
              >
                <span>{theme.name}</span>
                <span className="layer-val">{theme.layers.length + 1} {t("сл.")}</span>
              </button>
              <button type="button" className="btn theme-delete"
                aria-label={t("Удалить тему «{name}»", { name: theme.name })} title={t("Удалить тему")}
                onClick={() => onDeleteTheme(theme)}>
                <X size={15} aria-hidden="true" />
              </button>
            </div>
          ))}
        </div>

        <button className="btn" style={{ width: '100%', marginTop: 10 }} onClick={onImportTrcc}>
          <FolderOpen size={14} /> {t("Импорт TRCC Theme.zt")} </button>
      </div>
    </aside>
  );
}
