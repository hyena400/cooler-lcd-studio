import { useLocale } from "../lib/i18n";
import { reshapeSensorWidget, ringFontSize } from '../lib/layerBounds';
import {
  AlertTriangle,
  Image as ImageIcon,
  Maximize2,
  RotateCcw,
} from 'lucide-react';
import {
  BACKGROUND_LAYER_ID,
  CLOCK_SENSOR_ID,
  SENSOR_SHAPES,
  type ContrastReport,
  type Layer,
  type MediaTransform,
  type SensorSnapshot,
  type SensorShape,
  type Theme,
} from '../types';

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

interface InspectorProps {
  theme: Theme;
  screenWidth: number;
  screenHeight: number;
  selectedLayerId: string | null;
  selectedLayer: Layer | null;
  sensors: SensorSnapshot;
  contrastReports: ContrastReport[];
  onUpdateLayer: (updated: Layer) => void;
  onUpdateBackgroundTransform: (next: MediaTransform) => void;
  onPickBackground: () => void;
  onUpdateTheme: (patch: Partial<Theme>) => void;
}

export function Inspector({
  theme,
  screenWidth,
  screenHeight,
  selectedLayerId,
  selectedLayer,
  sensors,
  contrastReports,
  onUpdateLayer,
  onUpdateBackgroundTransform,
  onPickBackground,
  onUpdateTheme,
}: InspectorProps) {
  const { t } = useLocale();
  const isBgSelected = selectedLayerId === BACKGROUND_LAYER_ID;
  const isMediaBackground = theme.background.kind !== 'solid';
  const bgTransform = theme.background_transform ?? {
    offset_x: 0,
    offset_y: 0,
    scale: 1,
    fit: 'contain' as const,
  };
  const currentFit = bgTransform.fit ?? 'contain';
  const ringTextVisible = selectedLayer?.kind === 'ring_gauge' && selectedLayer.show_percent !== false;
  const quotaLayer = selectedLayer?.kind === 'sensor_value' && selectedLayer.sensor_id.startsWith('ai.')
    ? selectedLayer : null;
  const quotaDial = quotaLayer?.quota_shape === 'ring' || quotaLayer?.quota_shape === 'horseshoe';
  const quotaMetric = quotaLayer?.sensor_id.split('.')[2] ?? '';
  const quotaHasTimer = /(?:^|_)(short|weekly|monthly|reset)$/.test(quotaMetric);
  const canPairHorseshoes = quotaLayer?.quota_shape === 'horseshoe' && /(?:^|_)short$/.test(quotaMetric);
  const pairedHorseshoes = canPairHorseshoes && quotaLayer?.paired_quota === true;

  const contrast = selectedLayer
    ? contrastReports.find((c) => c.layer_id === selectedLayer.id)
    : undefined;

  return (
    <aside key={selectedLayerId} className="panel panel-right">
      <div className="panel-section" style={{ flex: 1 }}>
        <h2 className="section-title">
          {isBgSelected ? t("Фон экрана") : t("Настройки слоя")}
        </h2>

        {isBgSelected ? (
          <>
            <button
              className="btn"
              style={{ width: '100%', marginBottom: 14 }}
              onClick={onPickBackground}
            >
              <ImageIcon size={14} /> {t("Заменить видео / фото / .zt")} </button>

            {isMediaBackground && (
              <>
                <div className="field">
                  <label>{t("Подгонка кадра")}</label>
                  <div className="segmented">
                    <button
                      className={`btn ${currentFit === 'contain' ? 'active' : ''}`}
                      onClick={() =>
                        onUpdateBackgroundTransform({
                          ...bgTransform,
                          fit: 'contain',
                          offset_x: 0,
                          offset_y: 0,
                          scale: 1,
                        })
                      }
                    >{t("Вписать")} </button>
                    <button
                      className={`btn ${currentFit === 'cover' ? 'active' : ''}`}
                      onClick={() =>
                        onUpdateBackgroundTransform({
                          ...bgTransform,
                          fit: 'cover',
                          offset_x: 0,
                          offset_y: 0,
                          scale: 1,
                        })
                      }
                    >{t("Заполнить")} </button>
                    <button
                      className={`btn ${currentFit === 'stretch' ? 'active' : ''}`}
                      onClick={() =>
                        onUpdateBackgroundTransform({
                          ...bgTransform,
                          fit: 'stretch',
                          offset_x: 0,
                          offset_y: 0,
                          scale: 1,
                        })
                      }
                    >{t("Растянуть")} </button>
                  </div>
                </div>

                <div className="field">
                  <label>
                    <span>{t("Масштаб")}</span>
                    <span className="tabular">{Math.round(bgTransform.scale * 100)}%</span>
                  </label>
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
                  style={{ width: '100%', marginBottom: 14 }}
                  onClick={() =>
                    onUpdateBackgroundTransform({
                      offset_x: 0,
                      offset_y: 0,
                      scale: 1,
                      fit: currentFit,
                    })
                  }
                >
                  <RotateCcw size={13} /> {t("Сбросить позицию")} </button>
              </>
            )}

            <div className="field">
              <label>{t(isMediaBackground ? "Заменить фон цветом" : "Цвет фона")}</label>
              <div className="swatches">
                {BG_SWATCHES.map((s) => (
                  <button
                    key={s.hex}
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
              </div>
            </div>

          </>
        ) : !selectedLayer ? (
          <p style={{ color: 'var(--text-3)', margin: 0 }}>{t("Нажмите на любой элемент прямо на экране или в списке слева.")} </p>
        ) : (
          <>
            {selectedLayer.kind === 'sensor_value' && selectedLayer.sensor_id === CLOCK_SENSOR_ID && (
              <label className="checkbox-row">
                {t("Показывать секунды")}
                <input type="checkbox" checked={selectedLayer.clock_show_seconds ?? true}
                  onChange={event => onUpdateLayer({ ...selectedLayer, clock_show_seconds: event.target.checked })} />
              </label>
            )}
            {contrast && !contrast.passes_aa && (
              <div className="contrast-alert">
                <div style={{ display: 'flex', alignItems: 'center', gap: 6 }}>
                  <AlertTriangle size={14} />
                  <span className="tabular">{t("Низкий контраст") + " ("}{contrast.ratio}:1)</span>
                </div>
              </div>
            )}

            {(selectedLayer.kind === 'ring_gauge' || selectedLayer.kind === 'sensor_value' && quotaDial) && (
              <label className="checkbox-row">
                {pairedHorseshoes ? t("Проценты короткого лимита") : t("Проценты в центре")}
                <input type="checkbox" checked={selectedLayer.show_percent ?? true}
                  onChange={event => onUpdateLayer({ ...selectedLayer, show_percent: event.target.checked })} />
              </label>
            )}

            {selectedLayer.kind === 'sensor_value' && selectedLayer.sensor_id.startsWith('ai.') ? (
              <div className="quota-editor">
                {(selectedLayer.sensor_id.endsWith('short') ||
                  selectedLayer.sensor_id.endsWith('.pct') ||
                  selectedLayer.sensor_id.endsWith('.reset')) && (
                  <>
                    <label className="checkbox-row">
                      {t("Проценты недельного лимита")}
                      <input
                        type="checkbox"
                        checked={selectedLayer.show_weekly_percent ?? true}
                        onChange={event =>
                          onUpdateLayer({ ...selectedLayer, show_weekly_percent: event.target.checked })
                        }
                      />
                    </label>
                    {selectedLayer.show_weekly_percent !== false && (
                      <label className="field">
                        <span>
                          {t("Размер % недельного лимита ·")}{' '}
                          {Math.round(
                            selectedLayer.weekly_percent_font_size ??
                              Math.max(8, Math.min(28, selectedLayer.font_size * 0.52)),
                          )}{' '}
                          {t("пкс")}
                        </span>
                        <input
                          type="range"
                          min={8}
                          max={64}
                          step={1}
                          value={Math.round(
                            selectedLayer.weekly_percent_font_size ??
                              Math.max(8, Math.min(28, selectedLayer.font_size * 0.52)),
                          )}
                          onChange={event =>
                            onUpdateLayer({
                              ...selectedLayer,
                              weekly_percent_font_size: event.target.valueAsNumber,
                            })
                          }
                        />
                      </label>
                    )}
                  </>
                )}
                {quotaDial && quotaHasTimer && (
                  <label className="checkbox-row">
                    {pairedHorseshoes ? t("Таймер короткого лимита") : t("Время до сброса")}
                    <input type="checkbox" checked={selectedLayer.show_timer ?? true}
                      onChange={event => onUpdateLayer({ ...selectedLayer, show_timer: event.target.checked })} />
                  </label>
                )}
                {quotaDial && (
                  <label className="field">
                    <span>{t("Радиус, пкс")}</span>
                    <input className="input" type="number" min={24} max={160} step={1}
                      placeholder={t("Авто")}
                      value={selectedLayer.quota_radius ?? ''}
                      onChange={event => {
                        const radius = event.target.valueAsNumber;
                        onUpdateLayer({ ...selectedLayer, quota_radius: Number.isFinite(radius) ? radius : null });
                      }}
                      onBlur={event => {
                        const radius = event.target.valueAsNumber;
                        if (Number.isFinite(radius) && (radius < 24 || radius > 160)) {
                          onUpdateLayer({ ...selectedLayer, quota_radius: Math.min(160, Math.max(24, radius)) });
                        }
                      }} />
                  </label>
                )}
                {selectedLayer.quota_shape === 'horseshoe' && (
                  <>
                    <label className="field">
                      <span>{t("Толщина первой подковы ·")} {Math.round(selectedLayer.quota_outer_stroke ?? Math.max(3, selectedLayer.font_size * 0.16))} {t("пкс")}</span>
                      <input type="range" min={1} max={32} step={1}
                        value={selectedLayer.quota_outer_stroke ?? Math.max(3, selectedLayer.font_size * 0.16)}
                        onChange={event => onUpdateLayer({ ...selectedLayer, quota_outer_stroke: event.target.valueAsNumber })} />
                    </label>
                    {canPairHorseshoes && (
                      <label className="checkbox-row">{t("Вторая подкова")} <input type="checkbox" checked={selectedLayer.paired_quota ?? false}
                          onChange={event => onUpdateLayer({ ...selectedLayer, paired_quota: event.target.checked })} />
                      </label>
                    )}
                    {pairedHorseshoes && (
                      <>
                        <div className="field">
                          <label htmlFor="quota-layout">{t("Расположение подков")}</label>
                          <select id="quota-layout" className="select"
                            value={selectedLayer.concentric_quota ? 'concentric' : 'offset'}
                            onChange={event => onUpdateLayer({ ...selectedLayer, concentric_quota: event.target.value === 'concentric' })}>
                            <option value="concentric">{t("Одна внутри другой")}</option>
                            <option value="offset">{t("Недельная ниже")}</option>
                          </select>
                        </div>
                        {selectedLayer.concentric_quota ? (
                          <label className="field">
                            <span>{t("Расстояние между подковами ·")} {selectedLayer.quota_arc_gap ?? 2} {t("пкс")}</span>
                            <input type="range" min={0} max={24} step={1}
                              value={selectedLayer.quota_arc_gap ?? 2}
                              onChange={event => onUpdateLayer({ ...selectedLayer, quota_arc_gap: event.target.valueAsNumber })} />
                          </label>
                        ) : (
                          <label className="field">
                            <span>{t("Смещение второй по вертикали ·")} {selectedLayer.quota_inner_offset_y ?? 0} {t("пкс")}</span>
                            <input type="range" min={-100} max={100} step={1}
                              value={selectedLayer.quota_inner_offset_y ?? 0}
                              onChange={event => onUpdateLayer({ ...selectedLayer, quota_inner_offset_y: event.target.valueAsNumber })} />
                          </label>
                        )}
                        <label className="field">
                          <span>{t("Толщина второй подковы ·")} {Math.round(selectedLayer.quota_inner_stroke ?? Math.max(2, Math.max(3, selectedLayer.font_size * 0.16) * (selectedLayer.concentric_quota ? 1 : 0.8)))} {t("пкс")}</span>
                          <input type="range" min={1} max={32} step={1}
                            value={selectedLayer.quota_inner_stroke ?? Math.max(2, Math.max(3, selectedLayer.font_size * 0.16) * (selectedLayer.concentric_quota ? 1 : 0.8))}
                            onChange={event => onUpdateLayer({ ...selectedLayer, quota_inner_stroke: event.target.valueAsNumber })} />
                        </label>
                      </>
                    )}
                  </>
                )}
                {pairedHorseshoes ? (
                  <p className="quota-note">{t("Первая подкова показывает короткий лимит, вторая — недельный.")}</p>
                ) : <>
                <div className="field">
                  <label htmlFor="quota-sensor">{t("AI Токены · показатель")}</label>
                  <select className="select" id="quota-sensor" value={selectedLayer.sensor_id}
                    onChange={e => {
                      const sensor_id = e.target.value;
                      const [, provider, metric] = sensor_id.split('.');
                      const service = metric.startsWith('claude_gpt_') ? 'Claude + GPT' : provider === 'claude' ? 'Claude' : provider === 'chatgpt' ? 'ChatGPT' : 'Antigravity';
                      const suffix = ({
                        short: t("· 5 ч"), weekly: t("· Неделя"), monthly: t("· Месяц"),
                        weekly_pct: t("· Неделя"), reset: t("· Сброс"), weekly_reset: t("· Сброс недели"),
                      } as Record<string, string>)[metric.replace(/^claude_gpt_/, '')] ?? '';
                      onUpdateLayer({ ...selectedLayer, sensor_id, label: service + suffix, show_unit: true });
                    }}>
                    {['chatgpt', 'antigravity'].map(id => (
                      <optgroup key={id} label={id === 'chatgpt' ? 'ChatGPT' : 'Antigravity'}>
                        {Object.entries({ short: t("5 ч"), weekly: t("Неделя"), monthly: t("Месяц"), pct: t("Остаток"), weekly_pct: t("Неделя (%)"), reset: t("До сброса"), weekly_reset: t("До сброса недели") }).map(([metric, title]) => {
                          const key = `ai.${id}.${metric}`;
                          const reading = sensors.readings.find(r => r.id === key);
                          return <option value={key} key={key}>{id === 'chatgpt' ? 'GPT' : 'AG'} · {title} · {reading?.display_text ?? (reading ? Math.round(reading.value) + '%' : '…')}</option>;
                        })}
                      </optgroup>
                    ))}
                    {['claude', 'antigravity.claude_gpt'].map(group => (
                      <optgroup key={group} label={group === 'claude' ? 'Claude Code' : 'Antigravity · Claude + GPT'}>
                        {['short', 'weekly'].map(period => {
                          const key = group === 'claude' ? 'ai.claude.' + period : 'ai.antigravity.claude_gpt_' + period;
                          const reading = sensors.readings.find(r => r.id === key);
                          return <option value={key} key={key}>{group === 'claude' ? 'Claude' : 'AG Claude + GPT'} · {period === 'short' ? t("5 ч") : t("Неделя")} · {reading?.display_text ?? '…'}</option>;
                        })}
                      </optgroup>
                    ))}
                  </select>
                </div>
                <div className="field">
                  <label>{t("Форма отображения")}</label>
                  <div className="add-grid">
                    {(['ring', 'horseshoe', 'bar', 'card', 'text'] as const).map((shape, i) => (
                      <button key={shape} className={`btn ${(selectedLayer.quota_shape ?? 'card') === shape ? 'active' : ''}`}
                        aria-pressed={(selectedLayer.quota_shape ?? 'card') === shape}
                        onClick={() => onUpdateLayer({ ...selectedLayer, quota_shape: shape })}>
                        {[t("Кольцо"), t("Подкова"), t("Шкала"), t("Карточка"), t("Текст")][i]}
                      </button>
                    ))}
                  </div>
                </div>
                </>}
              </div>
            ) : 'sensor_id' in selectedLayer && selectedLayer.sensor_id !== CLOCK_SENSOR_ID && (
              <>
                <div className="field">
                  <label htmlFor="sensor-widget-shape">{t("Форма отображения")}</label>
                  <select
                    id="sensor-widget-shape"
                    className="select"
                    value={selectedLayer.kind === 'ring_gauge' ? selectedLayer.style ?? 'horseshoe'
                      : selectedLayer.kind === 'bar_gauge' ? 'bar' : 'value'}
                    onChange={(event) => {
                      const name = sensors.readings.find(r => r.id === selectedLayer.sensor_id)?.name ?? selectedLayer.sensor_id;
                      onUpdateLayer(reshapeSensorWidget(selectedLayer, event.target.value as SensorShape, name));
                    }}
                  >
                    {SENSOR_SHAPES.map(([shape, label]) => (
                      <option key={shape} value={shape}>{t(label)}</option>
                    ))}
                  </select>
                </div>
                <div className="field">
                  <label htmlFor="sensor-widget-source">{t("Датчик")}</label>
                  <select
                    id="sensor-widget-source"
                    className="select"
                    value={selectedLayer.sensor_id}
                    onChange={(e) =>
                      onUpdateLayer({ ...selectedLayer, sensor_id: e.target.value })
                    }
                  >
                    {sensors.readings.filter(r => r.category !== 'ai' && r.id !== CLOCK_SENSOR_ID).map((r) => (
                      <option key={r.id} value={r.id}>
                        {r.name} ({Math.round(r.value)}
                        {r.unit})
                      </option>
                    ))}
                  </select>
                </div>
              </>
            )}

            {(selectedLayer.kind === 'sensor_value' || ringTextVisible) && (
              <div className="field">
                <label>{t("Подпись")}</label>
                <input
                  className="input"
                  value={selectedLayer.label ?? ''}
                  placeholder={selectedLayer.kind === 'ring_gauge'
                    ? sensors.readings.find(reading => reading.id === selectedLayer.sensor_id)?.name ?? t("Название датчика")
                    : undefined}
                  onChange={(e) =>
                    onUpdateLayer({ ...selectedLayer, label: e.target.value })
                  }
                />
              </div>
            )}

            {selectedLayer.kind === 'text' && (
              <div className="field">
                <label>{t("Текст")}</label>
                <input
                  className="input"
                  value={selectedLayer.content}
                  onChange={(e) =>
                    onUpdateLayer({ ...selectedLayer, content: e.target.value })
                  }
                />
              </div>
            )}

            {(selectedLayer.kind === 'sensor_value' || selectedLayer.kind === 'text' || ringTextVisible || selectedLayer.kind === 'music') && (
              <>
                <div className="field">
                  <label>{t("Шрифт")}</label>
                  <select
                    className="select"
                    value={selectedLayer.font_family ?? 'segoe_ui'}
                    onChange={(e) =>
                      onUpdateLayer({ ...selectedLayer, font_family: e.target.value })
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
                  <label>{t("Толщина шрифта")}</label>
                  <div className="segmented">
                    {[
                      { w: 300, label: t("Тонкий") },
                      { w: 400, label: t("Обычный") },
                      { w: 700, label: t("Жирный") },
                    ].map((opt) => (
                      <button
                        key={opt.w}
                        className={`btn ${(selectedLayer.font_weight ?? 700) === opt.w ? 'active' : ''}`}
                        onClick={() =>
                          onUpdateLayer({ ...selectedLayer, font_weight: opt.w })
                        }
                      >
                        {opt.label}
                      </button>
                    ))}
                  </div>
                </div>

                <div className="field">
                  <label>
                    <span>{t("Размер шрифта")}</span>
                    <span className="tabular">{Math.round(selectedLayer.kind === 'ring_gauge' ? ringFontSize(selectedLayer) : selectedLayer.font_size)} px</span>
                  </label>
                  <input
                    type="range"
                    min={selectedLayer.kind === 'ring_gauge' ? 8 : 14}
                    max={selectedLayer.kind === 'ring_gauge' ? Math.max(8, Math.floor(Math.min(72, (selectedLayer.radius - selectedLayer.thickness / 2) * 0.95))) : 140}
                    value={selectedLayer.kind === 'ring_gauge' ? ringFontSize(selectedLayer) : selectedLayer.font_size}
                    onChange={(e) =>
                      onUpdateLayer({
                        ...selectedLayer,
                        font_size: Number(e.target.value),
                      })
                    }
                  />
                </div>
              </>
            )}

            {selectedLayer.kind === 'music' && (
              <div className="field">
                <label htmlFor="music-widget-width">{t("Ширина")}</label>
                <input id="music-widget-width" type="range" min={72} max={screenWidth}
                  value={selectedLayer.width}
                  onChange={event => onUpdateLayer({ ...selectedLayer, width: event.target.valueAsNumber })} />
                <p className="quota-note">{sensors.music?.title
                  ?? t("Виджет появится, когда начнётся воспроизведение.")}</p>
              </div>
            )}

            {selectedLayer.kind === 'ring_gauge' && (
              <>
                <div className="field">
                  <label>
                    <span>{t("Радиус")}</span>
                    <span className="tabular">{Math.round(selectedLayer.radius)} px</span>
                  </label>
                  <input
                    type="range"
                    min={24}
                    max={220}
                    value={selectedLayer.radius}
                    onChange={(e) =>
                      onUpdateLayer({ ...selectedLayer, radius: Number(e.target.value) })
                    }
                  />
                </div>

                <div className="field">
                  <label>
                    <span>{t("Толщина дуги")}</span>
                    <span className="tabular">{Math.round(selectedLayer.thickness)} px</span>
                  </label>
                  <input
                    type="range"
                    min={3}
                    max={44}
                    value={selectedLayer.thickness}
                    onChange={(e) =>
                      onUpdateLayer({ ...selectedLayer, thickness: Number(e.target.value) })
                    }
                  />
                </div>
              </>
            )}

            {selectedLayer.kind === 'bar_gauge' && (
              <>
                <div className="field">
                  <label>
                    <span>{t("Ширина")}</span>
                    <span className="tabular">{Math.round(selectedLayer.width)} px</span>
                  </label>
                  <input
                    type="range"
                    min={40}
                    max={600}
                    value={selectedLayer.width}
                    onChange={(e) =>
                      onUpdateLayer({ ...selectedLayer, width: Number(e.target.value) })
                    }
                  />
                </div>
                <div className="field">
                  <label>
                    <span>{t("Толщина шкалы")}</span>
                    <span className="tabular">{Math.round(selectedLayer.height)} px</span>
                  </label>
                  <input
                    type="range"
                    min={4}
                    max={48}
                    value={selectedLayer.height}
                    onChange={(e) =>
                      onUpdateLayer({ ...selectedLayer, height: Number(e.target.value) })
                    }
                  />
                </div>
              </>
            )}

            {/* Main Color Picker + Swatches */}
            <div className="field">
              <label>{t("Цвет")}</label>
              <div className="swatches">
                {SWATCHES.map((s) => (
                  <button
                    key={s.hex}
                    className={`swatch ${selectedLayer.color.toUpperCase() === s.hex ? 'active' : ''}`}
                    style={{ background: s.hex }}
                    title={t(s.name)}
                    onClick={() => onUpdateLayer({ ...selectedLayer, color: s.hex })}
                  />
                ))}
                <input
                  type="color"
                  className="color-picker-native"
                  value={selectedLayer.color.slice(0, 7)}
                  title={t("Любой цвет")}
                  onChange={(e) =>
                    onUpdateLayer({ ...selectedLayer, color: e.target.value })
                  }
                />
              </div>
            </div>

            {/* Track Color for Gauges */}
            {'track_color' in selectedLayer && (
              <div className="field">
                <label>{t("Цвет фона шкалы")}</label>
                <div className="swatches">
                  {['#FFFFFF24', '#1E2430', '#00000088', '#3A4358'].map((hex) => (
                    <button
                      key={hex}
                      className={`swatch ${selectedLayer.track_color.toUpperCase() === hex ? 'active' : ''}`}
                      style={{ background: hex }}
                      onClick={() =>
                        onUpdateLayer({ ...selectedLayer, track_color: hex })
                      }
                    />
                  ))}
                  <input
                    type="color"
                    className="color-picker-native"
                    value={selectedLayer.track_color.slice(0, 7)}
                    title={t("Любой цвет шкалы")}
                    onChange={(e) =>
                      onUpdateLayer({ ...selectedLayer, track_color: e.target.value })
                    }
                  />
                </div>
              </div>
            )}

            <label className="checkbox-row">
              {t("Полупрозрачная подложка")}
              <input type="checkbox" checked={selectedLayer.backdrop ?? false}
                onChange={event => onUpdateLayer({ ...selectedLayer, backdrop: event.target.checked })} />
            </label>

            {selectedLayer.backdrop && (
              <>
                <label className="field">
                  <span>{t("Прозрачность подложки")} · {100 - (selectedLayer.backdrop_opacity ?? 65)}%</span>
                  <input type="range" min={0} max={100} step={1}
                    value={100 - (selectedLayer.backdrop_opacity ?? 65)}
                    onChange={event => onUpdateLayer({ ...selectedLayer, backdrop_opacity: 100 - event.target.valueAsNumber })} />
                </label>
                {(selectedLayer.backdrop_opacity ?? 65) > 0 && (
                  <label className="field">
                    {t("Цвет подложки")}
                    <input type="color" className="color-picker-native"
                      value={selectedLayer.backdrop_color ?? '#0D0F14'}
                      onChange={event => onUpdateLayer({ ...selectedLayer, backdrop_color: event.target.value })} />
                  </label>
                )}
              </>
            )}

            <label className="field">
              <span>{t("Поворот виджета")} · {selectedLayer.rotation ?? 0}°</span>
              <input type="range" min={-180} max={180} step={1}
                value={selectedLayer.rotation ?? 0}
                onChange={event => onUpdateLayer({ ...selectedLayer, rotation: event.target.valueAsNumber })} />
            </label>

            <button
              className="btn"
              style={{ width: '100%', marginTop: 10 }}
              onClick={() => {
                const cx = Math.round(screenWidth / 2);
                const cy = Math.round(screenHeight / 2);
                if (selectedLayer.kind === 'bar_gauge') {
                  onUpdateLayer({
                    ...selectedLayer,
                    x: Math.round(cx - selectedLayer.width / 2),
                    y: Math.round(cy - selectedLayer.height / 2),
                  });
                } else {
                  onUpdateLayer({ ...selectedLayer, x: cx, y: cy });
                }
              }}
            >
              <Maximize2 size={13} /> {t("Центрировать слой")} </button>
          </>
        )}
      </div>

      {isBgSelected && (
        <section className="panel-section">
          <h2 className="section-title">{t("Дисплей СЖО")}</h2>
          <div className="field">
            <label htmlFor="display-brightness">
              <span>{t("Яркость")}</span>
              <span className="tabular">{theme.brightness}%</span>
            </label>
            <input
              id="display-brightness"
              type="range"
              min={10}
              max={100}
              value={theme.brightness}
              onChange={(e) => onUpdateTheme({ brightness: Number(e.target.value) })}
            />
          </div>

          <div className="field" style={{ marginBottom: 0 }}>
            <label id="display-rotation-label">{t("Поворот экрана")}</label>
            <div className="segmented" role="group" aria-labelledby="display-rotation-label">
              {[0, 90, 180, 270].map((deg) => (
                <button
                  key={deg}
                  className={`btn ${theme.rotation === deg ? 'active' : ''}`}
                  aria-pressed={theme.rotation === deg}
                  onClick={() => onUpdateTheme({ rotation: deg })}
                >
                  {deg}°
                </button>
              ))}
            </div>
          </div>
        </section>
      )}
    </aside>
  );
}
