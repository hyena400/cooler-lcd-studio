import { InstrumentFields, InstrumentPicker } from './InstrumentPicker';
import { useEffect, useState } from 'react';
import { useLocale } from "../lib/i18n";
import { getLayerBounds, reshapeSensorWidget, ringFontSize, sensorScaleMax } from '../lib/layerBounds';
import {
  downloadGifBackground,
  refreshWirelessBatteries,
  searchGifs,
  searchWeatherCities,
  type CitySuggestion,
} from '../lib/ipc';
import {
  AlertTriangle,
  Image as ImageIcon,
  ArrowUp,
  ArrowDown,
  RefreshCw,
  RotateCcw,
  Search,
  X,
} from 'lucide-react';
import {
  BACKGROUND_LAYER_ID,
  CLOCK_SENSOR_ID,
  type ContrastReport,
  type GifResult,
  type Layer,
  type LayerBox,
  type MediaTransform,
  type SensorSnapshot,
  type QuotaShape,
  type Theme,
} from '../types';

function ShapePreview({ shape }: { shape: QuotaShape }) {
  return (
    <svg aria-hidden="true" viewBox="0 0 42 24" width="42" height="24" fill="none"
      stroke="currentColor" strokeWidth="2.5" strokeLinecap="round" strokeLinejoin="round">
      {shape === 'ring' && <circle cx="21" cy="12" r="9" strokeWidth="3" />}
      {shape === 'horseshoe' && <path d="M13 19a10 10 0 1 1 16 0" />}
      {shape === 'bar' && <><path d="M5 12h32" strokeWidth="5" opacity=".3" /><path d="M5 12h21" strokeWidth="5" /></>}
      {shape === 'card' && <path d="M5 4h32v16H5z M10 9h8 M10 15h18" />}
      {shape === 'text' &&
        <text x="21" y="17" textAnchor="middle" fill="currentColor" stroke="none" fontWeight="600" fontSize="16">72</text>}
    </svg>
  );
}

const THEME_PALETTES = [
  { name: 'Crimson', primary: '#FF2E54', secondary: '#FF8C42', light: '#F8FAFC' },
  { name: 'Violet', primary: '#9B7BFF', secondary: '#7AD3FF', light: '#F8FAFC' },
  { name: 'Cyber Neon', primary: '#00F5D4', secondary: '#FF3EA5', light: '#FFE66D' },
  { name: 'Arctic Ice', primary: '#7AD3FF', secondary: '#A5F3FC', light: '#F8FAFC' },
  { name: 'Emerald', primary: '#5EE3A8', secondary: '#38BDF8', light: '#F8FAFC' },
  { name: 'Amber Carbon', primary: '#FFB020', secondary: '#FF6B35', light: '#F4EFE6' },
] as const;

const SWATCHES = [
  { name: 'Кость', hex: '#F4EFE6' },
  { name: 'Янтарь', hex: '#FFB020' },
  { name: 'Лёд', hex: '#7AD3FF' },
  { name: 'Коралл', hex: '#FF6B5A' },
  { name: 'Мята', hex: '#5EE3A8' },
  { name: 'Фиолет', hex: '#B794FF' },
];

const BG_SWATCHES = [
  { name: 'Обсидиан', hex: '#12151C' },
  { name: 'Чёрный', hex: '#000000' },
  { name: 'Графит', hex: '#1E2430' },
  { name: 'Индиго', hex: '#161B33' },
];

const FONTS = [
  { id: 'segoe_ui', label: 'Segoe UI (чистый)' },
  { id: 'bahnschrift', label: 'Bahnschrift (технический)' },
  { id: 'consolas', label: 'Consolas (моноширинный)' },
  { id: 'arial', label: 'Arial (классический)' },
  { id: 'calibri', label: 'Calibri (мягкий)' },
  { id: 'georgia', label: 'Georgia (с засечками)' },
  { id: 'impact', label: 'Impact (массивный)' },
];

type InspectorTab = 'values' | 'style' | 'position';

interface InspectorProps {
  theme: Theme;
  screenWidth: number;
  screenHeight: number;
  selectedLayerId: string | null;
  selectedLayer: Layer | null;
  layerBox?: LayerBox;
  sensors: SensorSnapshot;
  contrastReports: ContrastReport[];
  weatherCity: string;
  onChangeWeatherCity: (city: string) => void;
  onUpdateLayer: (updated: Layer) => void;
  onUpdateBackgroundTransform: (next: MediaTransform) => void;
  onPickBackground: () => void;
  onUpdateTheme: (patch: Partial<Theme>) => void;
}

function Toggle({
  checked,
  onChange,
  ariaLabel,
}: {
  checked: boolean;
  onChange: (checked: boolean) => void;
  ariaLabel?: string;
}) {
  return (
    <label className="switch">
      <input
        type="checkbox"
        checked={checked}
        aria-label={ariaLabel}
        onChange={(e) => onChange(e.target.checked)}
      />
      <span className="switch-track" />
    </label>
  );
}

function SurfaceControls({ layer, onChange }: { layer: Layer; onChange: (layer: Layer) => void }) {
  const { t } = useLocale();
  const depth = layer.effects?.depth ?? 0;
  const [lastDepth, setDepth] = useState(depth || 35);

  function update(value: number) {
    if (value) setDepth(value);
    onChange({ ...layer, effects: value ? { depth: value } : undefined });
  }

  return <section className="card surface-controls">
    <h3 className="card-title">{t("Поверхность")}</h3>
    <div className="surface-options">
      {[false, true].map(raised => <button key={String(raised)} type="button" className="btn"
        aria-pressed={raised === (depth > 0)} onClick={() => update(raised ? lastDepth : 0)}>
        <span className="surface-sample" aria-hidden="true">
          <span style={{ backgroundColor: layer.color }}>
            {raised && <span style={{ opacity: (depth || lastDepth) / 100 }} />}
          </span>
        </span>
        {t(raised ? "Объёмный" : "Плоский")}
      </button>)}
    </div>
    {depth > 0 && <label className="field">
      <span className="field-label">
        {t("Глубина")}<span className="field-value tabular">{depth}%</span>
      </span>
      <input type="range" min={1} max={100} value={depth}
        onChange={event => update(Number(event.target.value))} />
    </label>}
  </section>;
}

export function Inspector({
  theme,
  screenWidth,
  screenHeight,
  selectedLayerId,
  selectedLayer,
  layerBox,
  sensors,
  contrastReports,
  weatherCity,
  onChangeWeatherCity,
  onUpdateLayer,
  onUpdateBackgroundTransform,
  onPickBackground,
  onUpdateTheme,
}: InspectorProps) {
  const { t } = useLocale();
  const [tab, setTab] = useState<InspectorTab>('values');
  const [gifQuery, setGifQuery] = useState('');
  const [gifResults, setGifResults] = useState<GifResult[]>([]);
  const [gifBusy, setGifBusy] = useState(false);
  const [gifError, setGifError] = useState<string | null>(null);
  const [scanMessage, setScanMessage] = useState<string | null>(null);
  const [scanningBatteries, setScanningBatteries] = useState(false);
  const [citySuggestions, setCitySuggestions] = useState<CitySuggestion[]>([]);
  const [cityMenuOpen, setCityMenuOpen] = useState(false);

  useEffect(() => {
    if (!cityMenuOpen) return;
    const q = weatherCity.trim();
    if (q.length < 2) {
      setCitySuggestions([]);
      return;
    }
    let cancelled = false;
    const timer = window.setTimeout(() => {
      void searchWeatherCities(q)
        .then((list) => {
          if (!cancelled) setCitySuggestions(list);
        })
        .catch(() => {
          if (!cancelled) setCitySuggestions([]);
        });
    }, 220);
    return () => {
      cancelled = true;
      window.clearTimeout(timer);
    };
  }, [weatherCity, cityMenuOpen]);

  const moveLayer = (front: boolean) => {
    if (!selectedLayer) return;
    const rest = theme.layers.filter(layer => layer.id !== selectedLayer.id);
    onUpdateTheme({ layers: front ? [...rest, selectedLayer] : [selectedLayer, ...rest] });
  };

  const tint = theme.tint;
  const isBgSelected = selectedLayerId === BACKGROUND_LAYER_ID;
  const isMediaBackground = theme.background.kind !== 'solid';
  const bgTransform = theme.background_transform ?? {
    offset_x: 0,
    offset_y: 0,
    scale: 1,
    fit: 'contain' as const,
  };
  const currentFit = bgTransform.fit ?? 'contain';

  const isBatteryWidget =
    selectedLayer != null &&
    'sensor_id' in selectedLayer &&
    selectedLayer.sensor_id.startsWith('battery.');

  const isWeatherWidget =
    selectedLayer != null &&
    'sensor_id' in selectedLayer &&
    selectedLayer.sensor_id === 'weather.temp';

  const isRegularSensor =
    selectedLayer != null &&
    !isBatteryWidget &&
    !isWeatherWidget &&
    (selectedLayer.kind === 'ring_gauge' ||
      selectedLayer.kind === 'bar_gauge' ||
      selectedLayer.kind === 'sparkline' ||
      (selectedLayer.kind === 'sensor_value' &&
        !selectedLayer.sensor_id.startsWith('ai.') &&
        selectedLayer.sensor_id !== CLOCK_SENSOR_ID));

  const quotaLayer =
    selectedLayer?.kind === 'sensor_value' && selectedLayer.sensor_id.startsWith('ai.')
      ? selectedLayer
      : null;
  const quotaDial =
    quotaLayer?.quota_shape === 'ring' || quotaLayer?.quota_shape === 'horseshoe';
  const quotaMetric = quotaLayer?.sensor_id.split('.')[2] ?? '';
  const quotaHasTimer = /(?:^|_)(short|weekly|monthly|reset)$/.test(quotaMetric);
  const canShowWeeklyPct =
    quotaLayer != null &&
    (quotaLayer.sensor_id.endsWith('short') ||
      quotaLayer.sensor_id.endsWith('.pct') ||
      quotaLayer.sensor_id.endsWith('.reset'));
  const canPairHorseshoes =
    quotaLayer?.quota_shape === 'horseshoe' && /(?:^|_)short$/.test(quotaMetric);
  const pairedHorseshoes = canPairHorseshoes && quotaLayer?.paired_quota === true;

  const instrument = selectedLayer?.kind === 'ring_gauge' ? selectedLayer.instrument : undefined;
  const ringTextVisible =
    selectedLayer?.kind === 'ring_gauge' && selectedLayer.show_percent !== false;

  const contrast = selectedLayer
    ? contrastReports.find((c) => c.layer_id === selectedLayer.id)
    : undefined;

  const handleGifSearch = async () => {
    const q = gifQuery.trim();
    if (!q || gifBusy) return;
    setGifBusy(true);
    setGifError(null);
    try {
      const items = await searchGifs(q);
      setGifResults(items);
      if (items.length === 0) {
        setGifError(t("Ничего не найдено. Попробуйте другой запрос на английском."));
      }
    } catch (err) {
      setGifError(String(err));
    } finally {
      setGifBusy(false);
    }
  };

  const handlePickGif = async (gifUrl: string) => {
    setGifBusy(true);
    setGifError(null);
    try {
      const localPath = await downloadGifBackground(gifUrl);
      if (localPath) {
        onUpdateTheme({
          background: { kind: 'media', path: localPath },
          background_transform: { offset_x: 0, offset_y: 0, scale: 1, fit: 'cover' },
        });
      }
    } catch (err) {
      setGifError(String(err));
    } finally {
      setGifBusy(false);
    }
  };

  const renderColorPicker = (
    title: string,
    value: string,
    onChange: (hex: string) => void,
  ) => (
    <div className="field">
      <div className="field-label">
        <span>{title}</span>
        <span className="field-value tabular">{value.toUpperCase()}</span>
      </div>
      <div className="swatches">
        {SWATCHES.map((s) => (
          <button
            key={s.hex}
            type="button"
            className={`swatch ${value.toUpperCase() === s.hex ? 'active' : ''}`}
            style={{ background: s.hex }}
            title={t(s.name)}
            onClick={() => onChange(s.hex)}
          />
        ))}
        <input
          type="color"
          className="color-picker-native"
          value={value.slice(0, 7)}
          title={t("Выбрать любой цвет")}
          onChange={(e) => onChange(e.target.value)}
        />
      </div>
    </div>
  );

  const layerTitle = (layer: Layer) => {
    if (layer.kind === 'music') return t("Музыка");
    if (layer.kind === 'text') return t("Текст");
    if (layer.kind === 'sparkline') return t("График");
    if (layer.kind === 'audio_visualizer') return t("Эквалайзер");
    if (layer.kind === 'analog_clock') return t("Стрелки");
    if ('sensor_id' in layer && layer.sensor_id === CLOCK_SENSOR_ID) return t("Время");
    if ('label' in layer && layer.label) return layer.label;
    return t("Сенсор");
  };

  const nonAiSensors = sensors.readings.filter(
    (r) =>
      r.category !== 'ai' &&
      r.id !== CLOCK_SENSOR_ID &&
      r.id !== 'weather.temp' &&
      !r.id.startsWith('battery.'),
  );
  const batterySensors = sensors.readings.filter((r) => r.id.startsWith('battery.'));

  const instrumentReadings = [...nonAiSensors, ...batterySensors];
  const handleScanBatteries = async () => {
    if (scanningBatteries) return;
    setScanningBatteries(true);
    try {
      setScanMessage(null);
      const devices = await refreshWirelessBatteries();
      setScanMessage(devices.length ? t("Найдено устройств — {count}", { count: String(devices.length) }) : t("Проверьте питание и подключение устройства."));
    } catch {
      setScanMessage(t("Не удалось обновить заряд. Повторите поиск."));
    } finally {
      setScanningBatteries(false);
    }
  };

  return (
    <aside key={selectedLayerId} className="panel panel-right">
      <div className="panel-header" style={{ display: 'flex', flexDirection: 'column', gap: 8 }}>
        <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between' }}>
          <h2 className="section-title">
            {isBgSelected ? t("Фон экрана") : t("Настройки виджета")}
          </h2>
          {selectedLayer && !isBgSelected && (
            <span className="layer-val" style={{ fontSize: 11.5 }}>
              {layerTitle(selectedLayer)}
            </span>
          )}
        </div>

        {!isBgSelected && selectedLayer && (
          <div className="tab-bar" role="tablist">
            {(
              [
                ['values', t("Данные")],
                ['style', t("Стиль")],
                ['position', t("Позиция")],
              ] as const
            ).map(([id, label]) => (
              <button
                key={id}
                type="button"
                role="tab"
                aria-selected={tab === id}
                className={`tab-btn ${tab === id ? 'active' : ''}`}
                onClick={() => setTab(id)}
              >
                {label}
              </button>
            ))}
          </div>
        )}
      </div>

      <div className="panel-scroll">
        {isBgSelected ? (
          <>
            <section className="card">
              <div className="card-header">
                <h3 className="card-title">{t("Картинка, видео или GIF")}</h3>
              </div>
              <button className="btn btn-primary" style={{ width: '100%' }} onClick={onPickBackground}>
                <ImageIcon size={14} /> {t("Выбрать файл с компьютера")}
              </button>

              <div className="field" style={{ marginTop: 4 }}>
                <div className="field-label">
                  <span>{t("Поиск живых GIF (Tenor)")}</span>
                </div>
                <div style={{ display: 'flex', gap: 6 }}>
                  <input
                    className="input"
                    placeholder={t("Например: cyberpunk, anime, space…")}
                    value={gifQuery}
                    onChange={(e) => setGifQuery(e.target.value)}
                    onKeyDown={(e) => {
                      if (e.key === 'Enter') void handleGifSearch();
                    }}
                  />
                  <button
                    type="button"
                    className="btn"
                    disabled={gifBusy || !gifQuery.trim()}
                    onClick={() => void handleGifSearch()}
                  >
                    <Search size={13} />
                  </button>
                </div>
                {gifBusy && (
                  <div className="gif-loading-row">
                    <span>{t("Загрузка GIF…")}</span>
                    <div className="gif-progress-track" aria-hidden="true">
                      <div className="gif-progress-bar" />
                    </div>
                  </div>
                )}
                {gifError && (
                  <p className="quota-note" style={{ color: 'var(--danger)', marginTop: 4 }}>
                    {gifError}
                  </p>
                )}
                {gifResults.length > 0 && (
                  <div
                    style={{
                      display: 'grid',
                      gridTemplateColumns: 'repeat(2, minmax(0, 1fr))',
                      gridAutoRows: '86px',
                      gap: 8,
                      marginTop: 8,
                      padding: 2,
                      maxHeight: 280,
                      overflowY: 'auto',
                    }}
                  >
                    {gifResults.map((gif) => (
                      <button
                        key={gif.id}
                        type="button"
                        disabled={gifBusy}
                        title={gif.title}
                        onClick={() => void handlePickGif(gif.gif_url)}
                        style={{
                          padding: 0,
                          width: '100%',
                          height: '86px',
                          border: '1px solid var(--border-control)',
                          borderRadius: 8,
                          overflow: 'hidden',
                          background: '#0d0f14',
                          cursor: gifBusy ? 'wait' : 'pointer',
                          display: 'block',
                        }}
                      >
                        <img
                          src={gif.preview_url}
                          alt={gif.title}
                          loading="lazy"
                          style={{ width: '100%', height: '100%', objectFit: 'cover', display: 'block' }}
                        />
                      </button>
                    ))}
                  </div>
                )}
              </div>

              {isMediaBackground && (
                <>
                  <div className="field">
                    <div className="field-label">
                      <span>{t("Как разместить на экране")}</span>
                    </div>
                    <div className="segmented">
                      {(
                        [
                          ['contain', t("Вписать")],
                          ['cover', t("Заполнить")],
                          ['stretch', t("Растянуть")],
                        ] as const
                      ).map(([mode, label]) => (
                        <button
                          key={mode}
                          type="button"
                          className={`btn ${currentFit === mode ? 'active' : ''}`}
                          onClick={() =>
                            onUpdateBackgroundTransform({
                              ...bgTransform,
                              fit: mode,
                              offset_x: 0,
                              offset_y: 0,
                              scale: 1,
                            })
                          }
                        >
                          {label}
                        </button>
                      ))}
                    </div>
                  </div>

                  <div className="field">
                    <div className="field-label">
                      <span>{t("Приближение (масштаб)")}</span>
                      <span className="field-value tabular">
                        {Math.round(bgTransform.scale * 100)}%
                      </span>
                    </div>
                    <input
                      type="range"
                      min={20}
                      max={300}
                      value={Math.round(bgTransform.scale * 100)}
                      onChange={(e) =>
                        onUpdateBackgroundTransform({
                          ...bgTransform,
                          scale: Number(e.target.value) / 100,
                        })
                      }
                    />
                  </div>

                  <button
                    className="btn"
                    style={{ width: '100%' }}
                    onClick={() =>
                      onUpdateBackgroundTransform({
                        offset_x: 0,
                        offset_y: 0,
                        scale: 1,
                        fit: currentFit,
                      })
                    }
                  >
                    <RotateCcw size={13} /> {t("Сбросить масштаб и сдвиг")}
                  </button>
                </>
              )}
            </section>

            <section className="card">
              <div className="card-header">
                <h3 className="card-title">{t("Цветовая гамма темы")}</h3>
              </div>
              <div style={{ display: 'grid', gridTemplateColumns: 'repeat(2, minmax(0, 1fr))', gap: 6 }}>
                {THEME_PALETTES.map((pal) => (
                  <button
                    key={pal.name}
                    type="button"
                    className="btn"
                    style={{ justifyContent: 'space-between', padding: '6px 8px', fontSize: 11.5 }}
                    onClick={() => {
                      const nextLayers = theme.layers.map((layer) => {
                        if ('sensor_id' in layer) {
                          if (layer.sensor_id === CLOCK_SENSOR_ID || layer.sensor_id === 'weather.temp') {
                            return { ...layer, color: pal.light };
                          }
                          if (layer.sensor_id.startsWith('gpu.')) {
                            return { ...layer, color: pal.secondary };
                          }
                          if (!layer.sensor_id.startsWith('battery.')) {
                            return { ...layer, color: pal.primary };
                          }
                          return layer;
                        }
                        if (layer.kind === 'analog_clock') {
                          return { ...layer, color: pal.light, accent_color: pal.primary };
                        }
                        if (layer.kind === 'text' || layer.kind === 'music') {
                          return { ...layer, color: pal.light };
                        }
                        return layer;
                      });
                      onUpdateTheme({ layers: nextLayers });
                    }}
                  >
                    <span>{pal.name}</span>
                    <span style={{ display: 'inline-flex', gap: 3 }}>
                      <span style={{ width: 9, height: 9, borderRadius: 99, background: pal.primary }} />
                      <span style={{ width: 9, height: 9, borderRadius: 99, background: pal.secondary }} />
                    </span>
                  </button>
                ))}
              </div>
            </section>

            <section className="card">
              <div className="card-header">
                <h3 className="card-title">{t("Однотонный фон")}</h3>
              </div>
              <div className="swatches">
                {BG_SWATCHES.map((s) => (
                  <button
                    key={s.hex}
                    type="button"
                    className={`swatch ${
                      theme.background.kind === 'solid' &&
                      theme.background.color.toUpperCase() === s.hex
                        ? 'active'
                        : ''
                    }`}
                    style={{ background: s.hex }}
                    title={t(s.name)}
                    onClick={() =>
                      onUpdateTheme({ background: { kind: 'solid', color: s.hex } })
                    }
                  />
                ))}
                <input
                  type="color"
                  className="color-picker-native"
                  value={theme.background.kind === 'solid' ? theme.background.color.slice(0, 7) : '#12151C'}
                  title={t("Выбрать любой цвет")}
                  onChange={(e) =>
                    onUpdateTheme({ background: { kind: 'solid', color: e.target.value } })
                  }
                />
              </div>
            </section>

            <section className="card">
              <div className="card-header">
                <label className="checkbox-row" style={{ width: '100%' }}>
                  {t("Тонировка фона")}
                  <input type="checkbox" checked={!!tint}
                    onChange={event => onUpdateTheme({ tint: event.target.checked
                      ? { color: '#000000', opacity: 35, gradient: false } : null })} />
                </label>
              </div>
              {tint && <>
                <label className="field-label">
                  {t("Цвет тонировки")}
                  <input type="color" className="color-picker-native" value={tint.color}
                    onChange={event => onUpdateTheme({ tint: { ...tint, color: event.target.value } })} />
                </label>
                <label className="field">
                  <span className="field-label">{t("Интенсивность")}<span>{tint.opacity}%</span></span>
                  <input type="range" min={0} max={100} value={tint.opacity}
                    onChange={event => onUpdateTheme({ tint: { ...tint, opacity: Number(event.target.value) } })} />
                </label>
                <label className="checkbox-row">
                  {t("Плавное усиление к низу")}
                  <input type="checkbox" checked={tint.gradient}
                    onChange={event => onUpdateTheme({ tint: { ...tint, gradient: event.target.checked } })} />
                </label>
              </>}
            </section>

            <section className="card">
              <div className="card-header">
                <h3 className="card-title">{t("Экран СЖО")}</h3>
              </div>
              <div className="field">
                <div className="field-label">
                  <span>{t("Яркость экрана")}</span>
                  <span className="field-value tabular">{theme.brightness}%</span>
                </div>
                <input
                  id="display-brightness"
                  type="range"
                  min={10}
                  max={100}
                  value={theme.brightness}
                  onChange={(e) => onUpdateTheme({ brightness: Number(e.target.value) })}
                />
              </div>

              <div className="field">
                <div className="field-label">
                  <span>{t("Поворот всего экрана")}</span>
                </div>
                <div className="segmented">
                  {[0, 90, 180, 270].map((deg) => (
                    <button
                      key={deg}
                      type="button"
                      className={`btn ${theme.rotation === deg ? 'active' : ''}`}
                      onClick={() => onUpdateTheme({ rotation: deg })}
                    >
                      {deg}°
                    </button>
                  ))}
                </div>
              </div>
            </section>
          </>
        ) : !selectedLayer ? (
          <div className="card">
            <p className="quota-note">
              {t("Нажмите на любой виджет на экране или в списке слева, чтобы настроить его.")}
            </p>
          </div>
        ) : (
          <>
            {selectedLayer.hidden && (
              <button type="button" className="btn" style={{ marginTop: 12 }}
                onClick={() => onUpdateLayer({ ...selectedLayer, hidden: false })}>
                {t("Показать виджет")}
              </button>
            )}
            {!selectedLayer.hidden && contrast && !contrast.passes_aa && (
              <div className="card" style={{ borderColor: 'rgba(245, 158, 11, 0.35)' }}>
                <div className="contrast-badge warn">
                  <AlertTriangle size={12} /> {t("Текст плохо виден на фоне")} ({contrast.ratio.toFixed(1)}:1)
                </div>
              </div>
            )}

            {/* ==================== TAB 1: ЧТО ПОКАЗАТЬ ==================== */}
            {tab === 'values' && (
              <>
                {quotaLayer && (
                  <>
                    <section className="card">
                      <div className="card-header">
                        <h3 className="card-title">{t("Сервис и период лимита")}</h3>
                      </div>
                      <div className="field">
                        <div className="field-label">
                          <span>{t("Какой лимит показывать")}</span>
                        </div>
                        <select
                          className="select"
                          value={quotaLayer.sensor_id}
                          onChange={(e) => {
                            const names: Record<string, string> = { chatgpt: 'ChatGPT', antigravity: 'Antigravity', claude: 'Claude' };
                            const sensor_id = e.target.value;
                            const automaticLabel = quotaLayer.label === names[quotaLayer.sensor_id.split('.')[1]];
                            onUpdateLayer({ ...quotaLayer, sensor_id,
                              label: automaticLabel ? names[sensor_id.split('.')[1]] : quotaLayer.label });
                          }}
                        >
                          {[
                            ['chatgpt', 'ChatGPT'],
                            ['antigravity', 'Antigravity'],
                            ['claude', 'Claude'],
                          ].flatMap(([svc, name]) => [
                            <option key={`ai.${svc}.short`} value={`ai.${svc}.short`}>
                              {name} {t("· 5 ч")}
                            </option>,
                            <option key={`ai.${svc}.weekly`} value={`ai.${svc}.weekly`}>
                              {name} {t("· Неделя")}
                            </option>,
                            ...(svc !== 'claude'
                              ? [
                                  <option key={`ai.${svc}.monthly`} value={`ai.${svc}.monthly`}>
                                    {name} {t("· Месяц")}
                                  </option>,
                                ]
                              : []),
                          ])}
                        </select>
                      </div>

                      <div className="field">
                        <div className="field-label">
                          <span>{t("Подпись")}</span>
                        </div>
                        <input
                          className="input"
                          value={quotaLayer.label}
                          onChange={(e) => onUpdateLayer({ ...quotaLayer, label: e.target.value })}
                        />
                      </div>
                    </section>

                    {quotaDial && (
                      <section className="card">
                        <div className="card-header">
                          <h3 className="card-title">{t("Остаток лимита (%)")}</h3>
                          <Toggle
                            checked={quotaLayer.show_percent !== false}
                            ariaLabel={t("Показывать остаток лимита")}
                            onChange={(checked) =>
                              onUpdateLayer({ ...quotaLayer, show_percent: checked })
                            }
                          />
                        </div>
                        {quotaLayer.show_percent !== false && (
                          <div className="field">
                            <div className="field-label">
                              <span>{t("Размер цифр")}</span>
                              <span className="field-value tabular">
                                {Math.round(quotaLayer.font_size)} px
                              </span>
                            </div>
                            <input
                              type="range"
                              min={12}
                              max={96}
                              value={Math.round(quotaLayer.font_size)}
                              onChange={(e) =>
                                onUpdateLayer({ ...quotaLayer, font_size: Number(e.target.value) })
                              }
                            />
                          </div>
                        )}
                      </section>
                    )}

                    {canShowWeeklyPct && (
                      <section className="card">
                        <div className="card-header">
                          <h3 className="card-title">{t("Недельный лимит (%)")}</h3>
                          <Toggle
                            checked={quotaLayer.show_weekly_percent !== false}
                            ariaLabel={t("Показывать проценты недельного лимита")}
                            onChange={(checked) =>
                              onUpdateLayer({ ...quotaLayer, show_weekly_percent: checked })
                            }
                          />
                        </div>
                        {quotaLayer.show_weekly_percent !== false && (
                          <div className="field">
                            <div className="field-label">
                              <span>{t("Размер цифр недельного лимита")}</span>
                              <span className="field-value tabular">
                                {quotaLayer.weekly_percent_font_size != null
                                  ? `${Math.round(quotaLayer.weekly_percent_font_size)} px`
                                  : t("Авто")}
                              </span>
                            </div>
                            <input
                              type="range"
                              min={8}
                              max={64}
                              value={Math.round(
                                quotaLayer.weekly_percent_font_size ??
                                  Math.max(8, Math.min(28, quotaLayer.font_size * 0.52)),
                              )}
                              onChange={(e) =>
                                onUpdateLayer({
                                  ...quotaLayer,
                                  weekly_percent_font_size: Number(e.target.value),
                                })
                              }
                            />
                          </div>
                        )}
                        {canPairHorseshoes && (
                          <>
                            <div className="toggle-row">
                              <span>{t("Вторая дуга для недельного лимита")}</span>
                              <Toggle
                                checked={pairedHorseshoes}
                                onChange={(checked) =>
                                  onUpdateLayer({
                                    ...quotaLayer,
                                    paired_quota: checked,
                                    concentric_quota: checked ? quotaLayer.concentric_quota ?? true : false,
                                  })
                                }
                              />
                            </div>
                            {pairedHorseshoes && (
                              <div className="segmented">
                                <button
                                  type="button"
                                  className={`btn ${quotaLayer.concentric_quota ? 'active' : ''}`}
                                  onClick={() => onUpdateLayer({ ...quotaLayer, concentric_quota: true })}
                                >
                                  {t("Внутри")}
                                </button>
                                <button
                                  type="button"
                                  className={`btn ${!quotaLayer.concentric_quota ? 'active' : ''}`}
                                  onClick={() => onUpdateLayer({ ...quotaLayer, concentric_quota: false })}
                                >
                                  {t("Снизу")}
                                </button>
                              </div>
                            )}
                          </>
                        )}
                      </section>
                    )}

                    {quotaDial && quotaHasTimer && (
                      <section className="card">
                        <div className="card-header">
                          <h3 className="card-title">{t("Таймер до обновления лимита")}</h3>
                          <Toggle
                            checked={quotaLayer.show_timer !== false}
                            onChange={(checked) =>
                              onUpdateLayer({ ...quotaLayer, show_timer: checked })
                            }
                          />
                        </div>
                      </section>
                    )}
                  </>
                )}

                {isBatteryWidget && 'sensor_id' in selectedLayer && (
                  <section className="card">
                    <div className="card-header">
                      <h3 className="card-title">{t("Беспроводное устройство")}</h3>
                      <button
                        type="button"
                        className="btn"
                        disabled={scanningBatteries}
                        onClick={() => void handleScanBatteries()}
                      >
                        <RefreshCw size={12} />
                        {scanningBatteries ? t("Поиск…") : t("Найти")}
                      </button>
                    </div>

                    {scanMessage && <p className="quota-note" role="status">{scanMessage}</p>}
                    {!batterySensors.some(r => r.id === selectedLayer.sensor_id) && batterySensors.length > 0 && (
                      <p className="quota-note">{t("Выберите устройство из списка. Пока нет данных, виджет виден только в редакторе.")}</p>
                    )}
                    {batterySensors.length > 0 ? (
                      <div className="field">
                        <div className="field-label">
                          <span>{t("Какое устройство показывать")}</span>
                        </div>
                        <select
                          className="select"
                          value={selectedLayer.sensor_id}
                          onChange={(e) => {
                            const nextId = e.target.value;
                            const reading = batterySensors.find((r) => r.id === nextId);
                            onUpdateLayer({
                              ...selectedLayer,
                              sensor_id: nextId,
                              ...('label' in selectedLayer && reading
                                ? { label: reading.name.replace(/^(?:🔋|🖱️?|⌨️?|🎧|🎮)\s*/, '') }
                                : {}),
                            } as Layer);
                          }}
                        >
                          {!batterySensors.some((r) => r.id === selectedLayer.sensor_id) && (
                            <option value={selectedLayer.sensor_id}>
                              {('label' in selectedLayer && selectedLayer.label
                                ? selectedLayer.label
                                : selectedLayer.sensor_id)}{' '}
                              ({t("отключено")})
                            </option>
                          )}
                          {batterySensors.map((r) => (
                            <option key={r.id} value={r.id}>
                              {r.name} ({r.display_text ?? `${r.value.toFixed(0)}%`})
                            </option>
                          ))}
                        </select>
                      </div>
                    ) : (
                      <p className="quota-note" style={{ margin: 0 }}>
                        {t("Устройства не найдены. Включите устройство, проверьте Bluetooth или USB-приёмник и нажмите «Найти».")}
                      </p>
                    )}

                    <div className="field">
                      <div className="field-label">
                        <span>{t("Подпись")}</span>
                      </div>
                      <div style={{ display: 'flex', gap: 6 }}>
                        <input
                          className="input"
                          value={'label' in selectedLayer ? (selectedLayer.label ?? '') : ''}
                          placeholder={t("Без подписи")}
                          onChange={(e) =>
                            onUpdateLayer({ ...selectedLayer, label: e.target.value } as Layer)
                          }
                        />
                        {'label' in selectedLayer && selectedLayer.label && (
                          <button
                            type="button"
                            className="btn btn-icon"
                            title={t("Убрать текст")}
                            onClick={() =>
                              onUpdateLayer({ ...selectedLayer, label: '' } as Layer)
                            }
                          >
                            <X size={13} />
                          </button>
                        )}
                      </div>
                    </div>

                    {selectedLayer.kind === 'ring_gauge' && instrument?.shape !== 'led' && (
                      <div className="toggle-row">
                        <span>{t("Показывать проценты внутри")}</span>
                        <Toggle
                          checked={selectedLayer.show_percent !== false}
                          onChange={(checked) =>
                            onUpdateLayer({ ...selectedLayer, show_percent: checked })
                          }
                        />
                      </div>
                    )}

                    <p className="quota-note" style={{ margin: 0 }}>
                      {t("USB и геймпады проверяются каждые 5 секунд, Bluetooth — раз в минуту. Пока устройство спит, отображается последний заряд.")}
                    </p>
                  </section>
                )}

                {isWeatherWidget && 'sensor_id' in selectedLayer && (
                  <section className="card">
                    <div className="card-header">
                      <h3 className="card-title">{t("Погода")}</h3>
                    </div>

                    <div className="field">
                      <div className="field-label">
                        <span>{t("Город для виджета Погоды")}</span>
                      </div>
                      <div className="city-autocomplete">
                        <input
                          className="input"
                          value={weatherCity}
                          placeholder={t("Начните вводить город…")}
                          onFocus={() => setCityMenuOpen(true)}
                          onBlur={() => window.setTimeout(() => setCityMenuOpen(false), 160)}
                          onChange={(e) => {
                            setCityMenuOpen(true);
                            onChangeWeatherCity(e.target.value);
                          }}
                        />
                        {cityMenuOpen && citySuggestions.length > 0 && (
                          <div className="city-suggestions" role="listbox">
                            {citySuggestions.map((c, idx) => {
                              const region = [c.admin1, c.country].filter(Boolean).join(', ');
                              return (
                                <button
                                  key={`${c.name}-${region}-${idx}`}
                                  type="button"
                                  className="city-suggestion-item"
                                  onMouseDown={(e) => {
                                    e.preventDefault();
                                    onChangeWeatherCity(c.name);
                                    setCitySuggestions([]);
                                    setCityMenuOpen(false);
                                  }}
                                >
                                  <span className="city-suggestion-name">{c.name}</span>
                                  {region && <span className="city-suggestion-sub">{region}</span>}
                                </button>
                              );
                            })}
                          </div>
                        )}
                      </div>
                      <p className="quota-note" style={{ margin: 0 }}>
                        {t("Обновляется автоматически каждые 15 минут (Open-Meteo).")}
                      </p>
                    </div>

                    <div className="field">
                      <div className="field-label">
                        <span>{t("Подпись")}</span>
                      </div>
                      <div style={{ display: 'flex', gap: 6 }}>
                        <input
                          className="input"
                          value={'label' in selectedLayer ? (selectedLayer.label ?? '') : ''}
                          placeholder={t("Без подписи")}
                          onChange={(e) =>
                            onUpdateLayer({ ...selectedLayer, label: e.target.value } as Layer)
                          }
                        />
                        {'label' in selectedLayer && selectedLayer.label && (
                          <button
                            type="button"
                            className="btn btn-icon"
                            title={t("Убрать текст")}
                            onClick={() =>
                              onUpdateLayer({ ...selectedLayer, label: '' } as Layer)
                            }
                          >
                            <X size={13} />
                          </button>
                        )}
                      </div>
                    </div>

                    <div className="field">
                      <div className="field-label">
                        <span>{t("Вид погоды")}</span>
                      </div>
                      <div className="segmented">
                        <button
                          type="button"
                          className={`btn ${selectedLayer.kind === 'sensor_value' && !selectedLayer.backdrop ? 'active' : ''}`}
                          onClick={() =>
                            onUpdateLayer({
                              ...reshapeSensorWidget(selectedLayer, 'value', ''),
                              backdrop: false,
                            })
                          }
                        >
                          {t("Строка")}
                        </button>
                        <button
                          type="button"
                          className={`btn ${selectedLayer.kind === 'sensor_value' && selectedLayer.backdrop ? 'active' : ''}`}
                          onClick={() =>
                            onUpdateLayer({
                              ...reshapeSensorWidget(selectedLayer, 'value', ''),
                              backdrop: true,
                            })
                          }
                        >
                          {t("Карточка")}
                        </button>
                        <button
                          type="button"
                          className={`btn ${selectedLayer.kind === 'ring_gauge' ? 'active' : ''}`}
                          onClick={() =>
                            onUpdateLayer(reshapeSensorWidget(selectedLayer, 'circle', ''))
                          }
                        >
                          {t("Кольцо")}
                        </button>
                      </div>
                    </div>

                    {selectedLayer.kind === 'sensor_value' && (
                      <div className="toggle-row">
                        <span>{t("Показывать единицы (°C, %, Вт)")}</span>
                        <Toggle
                          checked={selectedLayer.show_unit}
                          onChange={(checked) =>
                            onUpdateLayer({ ...selectedLayer, show_unit: checked })
                          }
                        />
                      </div>
                    )}
                  </section>
                )}

                {isRegularSensor && 'sensor_id' in selectedLayer && (
                  <section className="card">
                    <div className="card-header">
                      <h3 className="card-title">{t("Датчик компьютера")}</h3>
                    </div>

                    <div className="field">
                      <select
                        aria-label={t("Датчик компьютера")}
                        className="select"
                        value={selectedLayer.sensor_id}
                        onChange={(e) => {
                          const nextId = e.target.value;
                          const reading = nonAiSensors.find((r) => r.id === nextId);
                          onUpdateLayer({
                            ...selectedLayer,
                            sensor_id: nextId,
                            ...('max_value' in selectedLayer && reading
                              ? { min_value: 0, max_value: sensorScaleMax(reading.unit) }
                              : {}),
                            ...('label' in selectedLayer && reading &&
                              selectedLayer.label === nonAiSensors.find(r => r.id === selectedLayer.sensor_id)?.name
                              ? { label: reading.name }
                              : {}),
                          } as Layer);
                        }}
                      >
                        {nonAiSensors.map((r) => (
                          <option key={r.id} value={r.id}>
                            {r.name} ({r.display_text ?? `${r.value.toFixed(0)}${r.unit}`})
                          </option>
                        ))}
                      </select>
                    </div>

                    {(selectedLayer.kind !== 'ring_gauge' || instrument || selectedLayer.show_percent !== false) && (
                      <div className="field">
                        <div className="field-label">
                          <span>{t("Подпись")}</span>
                        </div>
                        <div style={{ display: 'flex', gap: 6 }}>
                          <input
                            className="input"
                            value={'label' in selectedLayer ? (selectedLayer.label ?? '') : ''}
                            placeholder={t("Без подписи")}
                            onChange={(e) =>
                              onUpdateLayer({ ...selectedLayer, label: e.target.value } as Layer)
                            }
                          />
                          {'label' in selectedLayer && selectedLayer.label && (
                            <button
                              type="button"
                              className="btn btn-icon"
                              title={t("Убрать текст")}
                              onClick={() =>
                                onUpdateLayer({ ...selectedLayer, label: '' } as Layer)
                              }
                            >
                              <X size={13} />
                            </button>
                          )}
                        </div>
                      </div>
                    )}

                    {(selectedLayer.kind === 'ring_gauge' || selectedLayer.kind === 'bar_gauge') &&
                      !['%', '°C'].includes(nonAiSensors.find(r => r.id === selectedLayer.sensor_id)?.unit ?? '%') && (
                        <label className="field">
                          <span className="field-label">{t("Максимум шкалы")}</span>
                          <input type="number" min={selectedLayer.min_value + 1} className="input"
                            key={selectedLayer.sensor_id + ':' + selectedLayer.max_value}
                            defaultValue={selectedLayer.max_value}
                            onBlur={e => {
                              const max = e.currentTarget.valueAsNumber;
                              if (Number.isFinite(max) && max > selectedLayer.min_value) {
                                if (max !== selectedLayer.max_value) onUpdateLayer({ ...selectedLayer, max_value: max });
                              } else e.currentTarget.value = String(selectedLayer.max_value);
                            }}
                            onKeyDown={e => { if (e.key === 'Enter') e.currentTarget.blur(); }}
                          />
                        </label>
                      )}

                    <button className="btn" type="button" onClick={() => setTab('style')}>
                      {t("Выбрать форму и цвет")}
                    </button>

                    {selectedLayer.kind === 'sensor_value' && (
                      <div className="toggle-row">
                        <span>{t("Показывать единицы (°C, %, Вт)")}</span>
                        <Toggle
                          checked={selectedLayer.show_unit}
                          onChange={(checked) =>
                            onUpdateLayer({ ...selectedLayer, show_unit: checked })
                          }
                        />
                      </div>
                    )}

                    {selectedLayer.kind === 'ring_gauge' && instrument?.shape !== 'led' && (
                      <div className="toggle-row">
                        <span>{t("Показывать цифры внутри")}</span>
                        <Toggle
                          checked={selectedLayer.show_percent !== false}
                          onChange={(checked) =>
                            onUpdateLayer({ ...selectedLayer, show_percent: checked })
                          }
                        />
                      </div>
                    )}

                    {selectedLayer.kind === 'sparkline' && (
                      <div className="toggle-row">
                        <span>{t("Показывать текущее значение сверху")}</span>
                        <Toggle
                          checked={selectedLayer.show_value !== false}
                          onChange={(checked) =>
                            onUpdateLayer({ ...selectedLayer, show_value: checked })
                          }
                        />
                      </div>
                    )}
                  </section>
                )}

                {selectedLayer.kind === 'sensor_value' &&
                  selectedLayer.sensor_id === CLOCK_SENSOR_ID && (
                    <section className="card">
                      <div className="card-header">
                        <h3 className="card-title">{t("Часы")}</h3>
                      </div>
                      <div className="segmented">
                        <button type="button" className="btn active">
                          {t("Цифровые")}
                        </button>
                        <button
                          type="button"
                          className="btn"
                          onClick={() =>
                            onUpdateLayer({
                              kind: 'analog_clock',
                              id: selectedLayer.id,
                              x: selectedLayer.x,
                              y: selectedLayer.y,
                              radius: 44,
                              color: selectedLayer.color,
                              accent_color: '#7AD3FF',
                              show_seconds: selectedLayer.clock_show_seconds !== false,
                              show_ticks: true,
                              show_digital: false,
                              backdrop: selectedLayer.backdrop,
                              backdrop_color: selectedLayer.backdrop_color,
                              backdrop_opacity: selectedLayer.backdrop_opacity,
                              rotation: selectedLayer.rotation,
                              hidden: selectedLayer.hidden, opacity: selectedLayer.opacity, locked: selectedLayer.locked,
                            })
                          }
                        >
                          {t("Стрелки")}
                        </button>
                        <button
                          type="button"
                          className="btn"
                          onClick={() =>
                            onUpdateLayer({
                              kind: 'analog_clock',
                              id: selectedLayer.id,
                              x: selectedLayer.x,
                              y: selectedLayer.y,
                              radius: 46,
                              color: selectedLayer.color,
                              accent_color: '#7AD3FF',
                              show_seconds: selectedLayer.clock_show_seconds !== false,
                              show_ticks: true,
                              show_digital: true,
                              backdrop: selectedLayer.backdrop,
                              backdrop_color: selectedLayer.backdrop_color,
                              backdrop_opacity: selectedLayer.backdrop_opacity,
                              rotation: selectedLayer.rotation,
                              hidden: selectedLayer.hidden, opacity: selectedLayer.opacity, locked: selectedLayer.locked,
                            })
                          }
                        >
                          {t("Гибрид")}
                        </button>
                      </div>
                      <div className="toggle-row">
                        <span>{t("Показывать секунды")}</span>
                        <Toggle
                          checked={selectedLayer.clock_show_seconds !== false}
                          onChange={(checked) =>
                            onUpdateLayer({ ...selectedLayer, clock_show_seconds: checked })
                          }
                        />
                      </div>
                      <div className="field">
                        <div className="field-label">
                          <span>{t("Подпись сверху")}</span>
                        </div>
                        <input
                          className="input"
                          value={selectedLayer.label}
                          placeholder={t("Оставьте пустым, если не нужна")}
                          onChange={(e) => onUpdateLayer({ ...selectedLayer, label: e.target.value })}
                        />
                      </div>
                    </section>
                  )}

                {selectedLayer.kind === 'analog_clock' && (
                  <section className="card">
                    <div className="card-header">
                      <h3 className="card-title">{t("Часы")}</h3>
                    </div>
                    <div className="segmented">
                      <button
                        type="button"
                        className="btn"
                        onClick={() =>
                          onUpdateLayer({
                            kind: 'sensor_value',
                            id: selectedLayer.id,
                            sensor_id: CLOCK_SENSOR_ID,
                            label: '',
                            x: selectedLayer.x,
                            y: selectedLayer.y,
                            font_size: 28,
                            font_family: 'segoe_ui',
                            font_weight: 700,
                            color: selectedLayer.color,
                            label_color: '#B4BDD0',
                            show_unit: false,
                            decimals: 0,
                            clock_show_seconds: selectedLayer.show_seconds !== false,
                            backdrop: Boolean(selectedLayer.backdrop),
                            backdrop_color: selectedLayer.backdrop_color,
                            backdrop_opacity: selectedLayer.backdrop_opacity,
                            rotation: selectedLayer.rotation,
                            hidden: selectedLayer.hidden, opacity: selectedLayer.opacity, locked: selectedLayer.locked,
                          })
                        }
                      >
                        {t("Цифровые")}
                      </button>
                      <button
                        type="button"
                        className={`btn ${!selectedLayer.show_digital ? 'active' : ''}`}
                        onClick={() => onUpdateLayer({ ...selectedLayer, show_digital: false })}
                      >
                        {t("Стрелки")}
                      </button>
                      <button
                        type="button"
                        className={`btn ${selectedLayer.show_digital ? 'active' : ''}`}
                        onClick={() => onUpdateLayer({ ...selectedLayer, show_digital: true })}
                      >
                        {t("Гибрид")}
                      </button>
                    </div>
                    <div className="toggle-row">
                      <span>{t("Показывать секундную стрелку")}</span>
                      <Toggle
                        checked={selectedLayer.show_seconds !== false}
                        onChange={(checked) =>
                          onUpdateLayer({ ...selectedLayer, show_seconds: checked })
                        }
                      />
                    </div>
                    <div className="toggle-row">
                      <span>{t("Показывать деления циферблата")}</span>
                      <Toggle
                        checked={selectedLayer.show_ticks !== false}
                        onChange={(checked) =>
                          onUpdateLayer({ ...selectedLayer, show_ticks: checked })
                        }
                      />
                    </div>
                  </section>
                )}

                {selectedLayer.kind === 'text' && (
                  <section className="card">
                    <div className="card-header">
                      <h3 className="card-title">{t("Свой текст")}</h3>
                    </div>
                    <div className="field">
                      <div className="field-label">
                        <span>{t("Что написать на экране")}</span>
                      </div>
                      <input
                        className="input"
                        value={selectedLayer.content}
                        onChange={(e) => onUpdateLayer({ ...selectedLayer, content: e.target.value })}
                      />
                    </div>
                  </section>
                )}

                {selectedLayer.kind === 'music' && (
                  <section className="card">
                    <div className="card-header">
                      <h3 className="card-title">{t("Плеер музыки")}</h3>
                    </div>
                    <p className="quota-note">
                      {t("Показывает обложку, название трека и прогресс, когда играет музыка (Яндекс Музыка, браузер, Spotify и др.).")}
                    </p>
                  </section>
                )}
              </>
            )}

            {/* ==================== TAB 2: ВНЕШНИЙ ВИД ==================== */}
            {tab === 'style' && (
              <>
                <section className="card">
                  <label className="field">
                    <span className="field-label">
                      {t("Непрозрачность виджета")}
                      <span className="field-value tabular">{selectedLayer.opacity ?? 100}%</span>
                    </span>
                    <input type="range" min={1} max={100} value={selectedLayer.opacity ?? 100}
                      onChange={event => onUpdateLayer({ ...selectedLayer, opacity: Number(event.target.value) })} />
                  </label>
                </section>
                <SurfaceControls key={selectedLayer.id} layer={selectedLayer} onChange={onUpdateLayer} />
                {(isRegularSensor || isBatteryWidget) && 'sensor_id' in selectedLayer && (
                  <section className="card">
                    <div className="card-header">
                      <h3 className="card-title">{t("Стиль виджета")}</h3>
                    </div>
                    <InstrumentPicker layer={selectedLayer} readings={instrumentReadings} onChange={onUpdateLayer}
                      width={screenWidth} height={screenHeight} />
                  </section>
                )}

                {quotaLayer && (
                  <section className="card">
                    <div className="card-header">
                      <h3 className="card-title">{t("Форма индикатора")}</h3>
                    </div>
                    <p className="quota-note">{t("Если виджеты разных ИИ перекрываются на 60% или больше, они показываются по очереди. Каждый виден 5 секунд. Если доступен только один, он остаётся на экране.")}</p>
                    <div className="shape-grid">
                      {(
                        [
                          ['horseshoe', t("Подкова")],
                          ['ring', t("Круг")],
                          ['bar', t("Полоска")],
                          ['card', t("Карточка")],
                          ['text', t("Цифры")],
                        ] as const
                      ).map(([shape, label]) => (
                        <button
                          key={shape}
                          type="button"
                          className={`btn ${(quotaLayer.quota_shape ?? 'card') === shape ? 'active' : ''}`}
                          onClick={() => onUpdateLayer({ ...quotaLayer, quota_shape: shape })}
                        >
                          <ShapePreview shape={shape} />{label}
                        </button>
                      ))}
                    </div>
                  </section>
                )}

                {/* Sizes card */}
                <section className="card">
                  <div className="card-header">
                    <h3 className="card-title">{t("Размеры")}</h3>
                  </div>

                  {selectedLayer.kind === 'ring_gauge' && instrument && (
                    <InstrumentFields layer={selectedLayer} readings={instrumentReadings} onChange={onUpdateLayer}
                      width={screenWidth} height={screenHeight} />
                  )}
                  {selectedLayer.kind === 'ring_gauge' && !instrument && (
                    <>
                      <div className="field">
                        <div className="field-label">
                          <span>{t("Размер круга (радиус)")}</span>
                          <span className="field-value tabular">{Math.round(selectedLayer.radius)} px</span>
                        </div>
                        <input
                          type="range"
                          min={24}
                          max={220}
                          value={Math.round(selectedLayer.radius)}
                          onChange={(e) =>
                            onUpdateLayer({ ...selectedLayer, radius: Number(e.target.value) })
                          }
                        />
                      </div>
                      <div className="field">
                        <div className="field-label">
                          <span>{t("Толщина дуги")}</span>
                          <span className="field-value tabular">{Math.round(selectedLayer.thickness)} px</span>
                        </div>
                        <input
                          type="range"
                          min={3}
                          max={40}
                          value={Math.round(selectedLayer.thickness)}
                          onChange={(e) =>
                            onUpdateLayer({ ...selectedLayer, thickness: Number(e.target.value) })
                          }
                        />
                      </div>
                      {ringTextVisible && (
                        <div className="field">
                          <div className="field-label">
                            <span>{t("Размер цифр внутри")}</span>
                            <span className="field-value tabular">
                              {Math.round(ringFontSize(selectedLayer))} px
                            </span>
                          </div>
                          <input
                            type="range"
                            min={10}
                            max={72}
                            value={Math.round(ringFontSize(selectedLayer))}
                            onChange={(e) =>
                              onUpdateLayer({ ...selectedLayer, font_size: Number(e.target.value) })
                            }
                          />
                        </div>
                      )}
                    </>
                  )}

                  {selectedLayer.kind === 'analog_clock' && (
                    <div className="field">
                      <div className="field-label">
                        <span>{t("Размер часов (радиус)")}</span>
                        <span className="field-value tabular">{Math.round(selectedLayer.radius)} px</span>
                      </div>
                      <input
                        type="range"
                        min={24}
                        max={220}
                        value={Math.round(selectedLayer.radius)}
                        onChange={(e) =>
                          onUpdateLayer({ ...selectedLayer, radius: Number(e.target.value) })
                        }
                      />
                    </div>
                  )}

                  {(selectedLayer.kind === 'bar_gauge' ||
                    selectedLayer.kind === 'sparkline' ||
                    selectedLayer.kind === 'audio_visualizer') && (
                    <>
                      <div className="field">
                        <div className="field-label">
                          <span>{t("Ширина")}</span>
                          <span className="field-value tabular">{Math.round(selectedLayer.width)} px</span>
                        </div>
                        <input
                          type="range"
                          min={40}
                          max={screenWidth}
                          value={Math.round(selectedLayer.width)}
                          onChange={(e) =>
                            onUpdateLayer({ ...selectedLayer, width: Number(e.target.value) } as Layer)
                          }
                        />
                      </div>
                      <div className="field">
                        <div className="field-label">
                          <span>{t("Высота")}</span>
                          <span className="field-value tabular">{Math.round(selectedLayer.height)} px</span>
                        </div>
                        <input
                          type="range"
                          min={selectedLayer.kind === 'bar_gauge' ? 6 : 32}
                          max={selectedLayer.kind === 'bar_gauge' ? 60 : screenHeight}
                          value={Math.round(selectedLayer.height)}
                          onChange={(e) =>
                            onUpdateLayer({ ...selectedLayer, height: Number(e.target.value) } as Layer)
                          }
                        />
                      </div>
                    </>
                  )}

                  {selectedLayer.kind === 'sparkline' && (
                    <>
                      <div className="field">
                        <div className="field-label">
                          <span>{t("Размер подписи и цифр")}</span>
                          <span className="field-value tabular">{Math.round(selectedLayer.font_size)} px</span>
                        </div>
                        <input
                          type="range"
                          min={10}
                          max={28}
                          value={Math.round(selectedLayer.font_size)}
                          onChange={(e) =>
                            onUpdateLayer({ ...selectedLayer, font_size: Number(e.target.value) })
                          }
                        />
                      </div>
                      <div className="field">
                        <div className="field-label">
                          <span>{t("Заливка под графиком")}</span>
                          <span className="field-value tabular">{selectedLayer.fill_opacity ?? 28}%</span>
                        </div>
                        <input
                          type="range"
                          min={0}
                          max={80}
                          value={selectedLayer.fill_opacity ?? 28}
                          onChange={(e) =>
                            onUpdateLayer({ ...selectedLayer, fill_opacity: Number(e.target.value) })
                          }
                        />
                      </div>
                    </>
                  )}

                  {selectedLayer.kind === 'music' && (
                    <>
                      <div className="field">
                        <div className="field-label">
                          <span>{t("Ширина плеера")}</span>
                          <span className="field-value tabular">{Math.round(selectedLayer.width)} px</span>
                        </div>
                        <input
                          type="range"
                          min={90}
                          max={screenWidth}
                          value={Math.round(selectedLayer.width)}
                          onChange={(e) =>
                            onUpdateLayer({ ...selectedLayer, width: Number(e.target.value) })
                          }
                        />
                      </div>
                      <div className="field">
                        <div className="field-label">
                          <span>{t("Размер текста")}</span>
                          <span className="field-value tabular">{Math.round(selectedLayer.font_size)} px</span>
                        </div>
                        <input
                          type="range"
                          min={10}
                          max={32}
                          value={Math.round(selectedLayer.font_size)}
                          onChange={(e) =>
                            onUpdateLayer({ ...selectedLayer, font_size: Number(e.target.value) })
                          }
                        />
                      </div>
                    </>
                  )}

                  {(selectedLayer.kind === 'sensor_value' || selectedLayer.kind === 'text') && (
                    <div className="field">
                      <div className="field-label">
                        <span>{t("Размер текста")}</span>
                        <span className="field-value tabular">{Math.round(selectedLayer.font_size)} px</span>
                      </div>
                      <input
                        type="range"
                        min={12}
                        max={120}
                        value={Math.round(selectedLayer.font_size)}
                        onChange={(e) =>
                          onUpdateLayer({ ...selectedLayer, font_size: Number(e.target.value) })
                        }
                      />
                    </div>
                  )}

                  {quotaLayer && quotaDial && (
                    <>
                      <div className="field">
                        <div className="field-label">
                          <span>{t("Размер дуги (радиус)")}</span>
                          <span className="field-value tabular">
                            {quotaLayer.quota_radius != null
                              ? `${Math.round(quotaLayer.quota_radius)} px`
                              : t("Авто")}
                          </span>
                        </div>
                        <input
                          type="range"
                          min={24}
                          max={160}
                          value={Math.round(quotaLayer.quota_radius ?? quotaLayer.font_size * 2.1)}
                          onChange={(e) =>
                            onUpdateLayer({ ...quotaLayer, quota_radius: Number(e.target.value) })
                          }
                        />
                      </div>
                      <div className="field">
                        <div className="field-label">
                          <span>{t("Толщина линии")}</span>
                          <span className="field-value tabular">
                            {Math.round(quotaLayer.quota_outer_stroke ?? Math.max(3, quotaLayer.font_size * 0.16))} px
                          </span>
                        </div>
                        <input
                          type="range"
                          min={2}
                          max={24}
                          value={Math.round(quotaLayer.quota_outer_stroke ?? Math.max(3, quotaLayer.font_size * 0.16))}
                          onChange={(e) =>
                            onUpdateLayer({ ...quotaLayer, quota_outer_stroke: Number(e.target.value) })
                          }
                        />
                      </div>
                    </>
                  )}
                </section>

                {/* Colors & Thermo-color card */}
                <section className="card">
                  <div className="card-header">
                    <h3 className="card-title">{t("Цвета")}</h3>
                  </div>

                  {renderColorPicker(t("Основной цвет"), selectedLayer.color, (hex) =>
                    onUpdateLayer({ ...selectedLayer, color: hex } as Layer),
                  )}

                  {selectedLayer.kind !== 'audio_visualizer' && !quotaDial && (!instrument || ['speedometer','dual','ticks','equalizer','honeycomb','split','led','perimeter','corner','card'].includes(instrument.shape)) && (
                    <>
                      <div className="toggle-row">
                        <span>{t("Градиент (перелив из 2 цветов)")}</span>
                        <Toggle
                          checked={Boolean('color_end' in selectedLayer && selectedLayer.color_end)}
                          onChange={(checked) =>
                            onUpdateLayer({
                              ...selectedLayer,
                              color_end: checked ? '#A855F7' : null,
                              ...('thermo_color' in selectedLayer && checked ? { thermo_color: false } : {}),
                            } as Layer)
                          }
                        />
                      </div>

                      {'color_end' in selectedLayer && selectedLayer.color_end && (
                        <>
                          {renderColorPicker(t("Второй цвет градиента"), selectedLayer.color_end, (hex) =>
                            onUpdateLayer({
                              ...selectedLayer,
                              color_end: hex,
                              ...('thermo_color' in selectedLayer ? { thermo_color: false } : {}),
                            } as Layer),
                          )}
                          <div className="field">
                            <div className="field-label">
                              <span>{t("Готовые градиенты")}</span>
                            </div>
                            <div style={{ display: 'grid', gridTemplateColumns: 'repeat(5, 1fr)', gap: 6 }}>
                              {[
                                { name: 'Кибер', a: '#38BDF8', b: '#A855F7' },
                                { name: 'Закат', a: '#FB7185', b: '#FBBF24' },
                                { name: 'Изумруд', a: '#34D399', b: '#06B6D4' },
                                { name: 'Аврора', a: '#818CF8', b: '#F472B6' },
                                { name: 'Огонь', a: '#F97316', b: '#EF4444' },
                              ].map((g) => (
                                <button
                                  key={g.name}
                                  type="button"
                                  title={g.name}
                                  onClick={() =>
                                    onUpdateLayer({
                                      ...selectedLayer,
                                      color: g.a,
                                      color_end: g.b,
                                      ...('thermo_color' in selectedLayer ? { thermo_color: false } : {}),
                                    } as Layer)
                                  }
                                  style={{
                                    height: 22,
                                    borderRadius: 6,
                                    border:
                                      selectedLayer.color.toUpperCase() === g.a &&
                                      selectedLayer.color_end?.toUpperCase() === g.b
                                        ? '2px solid var(--text-1)'
                                        : '1px solid var(--border-subtle)',
                                    background: `linear-gradient(135deg, ${g.a}, ${g.b})`,
                                    cursor: 'pointer',
                                  }}
                                />
                              ))}
                            </div>
                          </div>
                        </>
                      )}
                    </>
                  )}

                  {isRegularSensor && (
                    <div className="toggle-row">
                      <span>{t("Менять цвет от нагрева (синий → жёлтый → красный)")}</span>
                      <Toggle
                        checked={Boolean('thermo_color' in selectedLayer && selectedLayer.thermo_color)}
                        onChange={(checked) =>
                          onUpdateLayer({
                            ...selectedLayer,
                            thermo_color: checked,
                            ...(checked ? { color_end: null } : {}),
                          } as Layer)
                        }
                      />
                    </div>
                  )}

                  {(selectedLayer.kind === 'ring_gauge' || selectedLayer.kind === 'bar_gauge') &&
                    renderColorPicker(t("Цвет пустой шкалы"), selectedLayer.track_color, (hex) =>
                      onUpdateLayer({ ...selectedLayer, track_color: hex }),
                    )}

                  {selectedLayer.kind === 'audio_visualizer' &&
                    renderColorPicker(
                      t("Второй цвет (градиент)"),
                      selectedLayer.secondary_color ?? selectedLayer.color,
                      (hex) => onUpdateLayer({ ...selectedLayer, secondary_color: hex }),
                    )}

                  {selectedLayer.kind === 'analog_clock' &&
                    renderColorPicker(
                      t("Цвет секундной стрелки"),
                      selectedLayer.accent_color ?? '#7AD3FF',
                      (hex) => onUpdateLayer({ ...selectedLayer, accent_color: hex }),
                    )}
                </section>

                {/* Font card */}
                {(selectedLayer.kind === 'sensor_value' ||
                  selectedLayer.kind === 'text' ||
                  selectedLayer.kind === 'music' ||
                  selectedLayer.kind === 'sparkline' ||
                  (ringTextVisible && instrument?.shape !== 'led')) && (
                  <section className="card">
                    <div className="card-header">
                      <h3 className="card-title">{t("Шрифт")}</h3>
                    </div>
                    <div className="field">
                      <div className="field-label">
                        <span>{t("Название шрифта")}</span>
                      </div>
                      <select
                        className="select"
                        value={selectedLayer.font_family ?? 'segoe_ui'}
                        onChange={(e) =>
                          onUpdateLayer({ ...selectedLayer, font_family: e.target.value } as Layer)
                        }
                      >
                        {FONTS.map((f) => (
                          <option key={f.id} value={f.id}>
                            {t(f.label)}
                          </option>
                        ))}
                      </select>
                    </div>
                    <div className="field">
                      <div className="field-label">
                        <span>{t("Толщина букв")}</span>
                      </div>
                      <div className="segmented">
                        {(
                          [
                            [300, t("Тонкий")],
                            [400, t("Обычный")],
                            [700, t("Жирный")],
                          ] as const
                        ).map(([w, label]) => (
                          <button
                            key={w}
                            type="button"
                            className={`btn ${(selectedLayer.font_weight ?? 700) === w ? 'active' : ''}`}
                            onClick={() =>
                              onUpdateLayer({ ...selectedLayer, font_weight: w } as Layer)
                            }
                          >
                            {label}
                          </button>
                        ))}
                      </div>
                    </div>
                  </section>
                )}

                {/* Translucent Backdrop card — works on EVERY widget and merges when touching */}
                <section className="card">
                  <div className="card-header">
                    <h3 className="card-title">{t("Фоновая рамка (подложка)")}</h3>
                    <Toggle
                      checked={Boolean(selectedLayer.backdrop)}
                      ariaLabel={t("Фоновая рамка")}
                      onChange={(checked) =>
                        onUpdateLayer({ ...selectedLayer, backdrop: checked } as Layer)
                      }
                    />
                  </div>
                  <p className="quota-note" style={{ margin: 0 }}>
                    {t("Если подвинуть два виджета с рамками близко друг к другу, их рамки автоматически сольются в одну общую.")}
                  </p>
                  {selectedLayer.backdrop && (
                    <>
                      <div className="field">
                        <div className="field-label">
                          <span>{t("Цвет рамки")}</span>
                          <span className="field-value tabular">
                            {(selectedLayer.backdrop_color ?? '#0D0F14').toUpperCase()}
                          </span>
                        </div>
                        <div className="swatches">
                          {BG_SWATCHES.map((s) => (
                            <button
                              key={s.hex}
                              type="button"
                              className={`swatch ${
                                (selectedLayer.backdrop_color ?? '#0D0F14').toUpperCase() === s.hex
                                  ? 'active'
                                  : ''
                              }`}
                              style={{ background: s.hex }}
                              title={t(s.name)}
                              onClick={() =>
                                onUpdateLayer({ ...selectedLayer, backdrop_color: s.hex } as Layer)
                              }
                            />
                          ))}
                          <input
                            type="color"
                            className="color-picker-native"
                            value={(selectedLayer.backdrop_color ?? '#0D0F14').slice(0, 7)}
                            onChange={(e) =>
                              onUpdateLayer({
                                ...selectedLayer,
                                backdrop_color: e.target.value,
                              } as Layer)
                            }
                          />
                        </div>
                      </div>
                      <div className="field">
                        <div className="field-label">
                          <span>{t("Непрозрачность рамки")}</span>
                          <span className="field-value tabular">
                            {selectedLayer.backdrop_opacity ?? 65}%
                          </span>
                        </div>
                        <input
                          type="range"
                          min={0}
                          max={100}
                          value={selectedLayer.backdrop_opacity ?? 65}
                          onChange={(e) =>
                            onUpdateLayer({
                              ...selectedLayer,
                              backdrop_opacity: Number(e.target.value),
                            } as Layer)
                          }
                        />
                      </div>
                    </>
                  )}
                </section>
              </>
            )}

            {/* ==================== TAB 3: ПОЛОЖЕНИЕ ==================== */}
            {tab === 'position' && (
              <>
                <section className="card">
                  <div className="card-header">
                    <h3 className="card-title">{t("Двигать по экрану")}</h3>
                  </div>
                  <div className="field">
                    <div className="field-label">
                      <span>{t("Влево / Вправо")}</span>
                      <span className="field-value tabular">{Math.round(selectedLayer.x)} px</span>
                    </div>
                    <input
                      type="range"
                      min={0}
                      max={screenWidth}
                      value={Math.round(selectedLayer.x)}
                      disabled={selectedLayer.locked}
                      onChange={(e) =>
                        onUpdateLayer({ ...selectedLayer, x: Number(e.target.value) } as Layer)
                      }
                    />
                  </div>
                  <div className="field">
                    <div className="field-label">
                      <span>{t("Выше / Ниже")}</span>
                      <span className="field-value tabular">{Math.round(selectedLayer.y)} px</span>
                    </div>
                    <input
                      type="range"
                      min={0}
                      max={screenHeight}
                      value={Math.round(selectedLayer.y)}
                      disabled={selectedLayer.locked}
                      onChange={(e) =>
                        onUpdateLayer({ ...selectedLayer, y: Number(e.target.value) } as Layer)
                      }
                    />
                  </div>
                  <div className="alignment-tools">
                    <div className="alignment-grid">
                      {Array.from({ length: 9 }, (_, i) => {
                        const col = i % 3, row = Math.floor(i / 3);
                        const name = t(["Сверху слева", "Сверху по центру", "Сверху справа",
                          "По центру слева", "Поставить ровно по центру", "По центру справа",
                          "Снизу слева", "Снизу по центру", "Снизу справа"][i]);
                        return <button key={i} type="button" className="btn" disabled={selectedLayer.locked}
                          title={name} aria-label={name} onClick={() => {
                            const box = layerBox ?? getLayerBounds(selectedLayer);
                            onUpdateLayer({ ...selectedLayer,
                              x: Math.round((layerBox?.x ?? selectedLayer.x) - box.left + (screenWidth - box.width) * col / 2),
                              y: Math.round((layerBox?.y ?? selectedLayer.y) - box.top + (screenHeight - box.height) * row / 2),
                            });
                          }}><span /></button>;
                      })}
                    </div>
                    <div className="order-tools">
                      <button className="btn" disabled={theme.layers.at(-1)?.id === selectedLayer.id}
                        onClick={() => moveLayer(true)}><ArrowUp size={14} />{t("На передний план")}</button>
                      <button className="btn" disabled={theme.layers[0]?.id === selectedLayer.id}
                        onClick={() => moveLayer(false)}><ArrowDown size={14} />{t("На задний план")}</button>
                    </div>
                  </div>
                </section>

                <section className="card">
                  <div className="card-header">
                    <h3 className="card-title">{t("Поворот виджета")}</h3>
                    <span className="field-value tabular">
                      {Math.round(selectedLayer.rotation ?? 0)}°
                    </span>
                  </div>
                  <input
                    type="range"
                    min={0}
                    max={360}
                    value={Math.round(selectedLayer.rotation ?? 0)}
                    disabled={selectedLayer.locked}
                    onChange={(e) =>
                      onUpdateLayer({ ...selectedLayer, rotation: Number(e.target.value) } as Layer)
                    }
                  />
                  <div className="segmented">
                    {[0, 90, 180, 270].map((deg) => (
                      <button
                        key={deg}
                        type="button"
                        disabled={selectedLayer.locked}
                        className={`btn ${Math.round(selectedLayer.rotation ?? 0) % 360 === deg ? 'active' : ''}`}
                        onClick={() =>
                          onUpdateLayer({ ...selectedLayer, rotation: deg } as Layer)
                        }
                      >
                        {deg}°
                      </button>
                    ))}
                  </div>
                </section>

                <section className="card">
                  <div className="card-header">
                    <h3 className="card-title">{t("Закрепить на экране")}</h3>
                    <Toggle
                      checked={Boolean(selectedLayer.locked)}
                      ariaLabel={t("Закрепить на экране")}
                      onChange={(checked) =>
                        onUpdateLayer({ ...selectedLayer, locked: checked } as Layer)
                      }
                    />
                  </div>
                  <p className="quota-note" style={{ margin: 0 }}>
                    {t("Когда включено, виджет нельзя случайно сдвинуть мышкой.")}
                  </p>
                </section>
              </>
            )}
          </>
        )}
      </div>
    </aside>
  );
}
