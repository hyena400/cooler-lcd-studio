import { useState } from 'react';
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

type InspectorTab = 'values' | 'style' | 'position';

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
  const [tab, setTab] = useState<InspectorTab>('values');

  const isBgSelected = selectedLayerId === BACKGROUND_LAYER_ID;
  const isMediaBackground = theme.background.kind !== 'solid';
  const bgTransform = theme.background_transform ?? {
    offset_x: 0,
    offset_y: 0,
    scale: 1,
    fit: 'contain' as const,
  };
  const currentFit = bgTransform.fit ?? 'contain';

  const ringTextVisible =
    selectedLayer?.kind === 'ring_gauge' && selectedLayer.show_percent !== false;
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

  const contrast = selectedLayer
    ? contrastReports.find((c) => c.layer_id === selectedLayer.id)
    : undefined;

  const renderColorRow = (layer: Layer) => (
    <div className="field">
      <div className="field-label">
        <span>{t("Цвет")}</span>
        <span className="field-value tabular">{layer.color.toUpperCase()}</span>
      </div>
      <div className="swatches">
        {SWATCHES.map((s) => (
          <button
            key={s.hex}
            type="button"
            className={`swatch ${layer.color.toUpperCase() === s.hex ? 'active' : ''}`}
            style={{ background: s.hex }}
            title={t(s.name)}
            onClick={() => onUpdateLayer({ ...layer, color: s.hex })}
          />
        ))}
        <input
          type="color"
          className="color-picker-native"
          value={layer.color.slice(0, 7)}
          title={t("Любой цвет")}
          onChange={(e) => onUpdateLayer({ ...layer, color: e.target.value })}
        />
      </div>
    </div>
  );

  return (
    <aside key={selectedLayerId} className="panel panel-right">
      <div className="panel-header" style={{ display: 'flex', flexDirection: 'column', gap: 8 }}>
        <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between' }}>
          <h2 className="section-title">
            {isBgSelected ? t("Фон экрана") : t("Настройки слоя")}
          </h2>
          {selectedLayer && !isBgSelected && (
            <span className="layer-val" style={{ fontSize: 11.5 }}>
              {selectedLayer.kind === 'music'
                ? t("Музыка")
                : selectedLayer.kind === 'text'
                  ? t("Текст")
                  : 'sensor_id' in selectedLayer && selectedLayer.sensor_id === CLOCK_SENSOR_ID
                    ? t("Время")
                    : 'label' in selectedLayer && selectedLayer.label
                      ? selectedLayer.label
                      : selectedLayer.kind === 'ring_gauge'
                        ? t("Подкова")
                        : t("Сенсор")}
            </span>
          )}
        </div>

        {!isBgSelected && selectedLayer && (
          <div className="tab-bar" role="tablist">
            {(
              [
                ['values', t("Значения")],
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
                <h3 className="card-title">{t("Медиафайл")}</h3>
              </div>
              <button className="btn btn-primary" style={{ width: '100%' }} onClick={onPickBackground}>
                <ImageIcon size={14} /> {t("Заменить видео / фото / .zt")}
              </button>

              {isMediaBackground && (
                <>
                  <div className="field">
                    <div className="field-label">
                      <span>{t("Подгонка кадра")}</span>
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
                      <span>{t("Масштаб")}</span>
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
                    <RotateCcw size={13} /> {t("Сбросить позицию")}
                  </button>
                </>
              )}
            </section>

            <section className="card">
              <div className="card-header">
                <h3 className="card-title">{t("Заливка цветом")}</h3>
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
              </div>
            </section>

            <section className="card">
              <div className="card-header">
                <h3 className="card-title">{t("Дисплей СЖО")}</h3>
              </div>
              <div className="field">
                <div className="field-label">
                  <span>{t("Яркость")}</span>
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
                  <span>{t("Поворот экрана")}</span>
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
              {t("Нажмите на любой элемент прямо на экране или в списке слева.")}
            </p>
          </div>
        ) : (
          <>
            {contrast && !contrast.passes_aa && (
              <div className="contrast-alert">
                <AlertTriangle size={14} />
                <span className="tabular">
                  {t("Низкий контраст")} ({contrast.ratio}:1)
                </span>
              </div>
            )}

            {/* ===================== TAB 1: ЗНАЧЕНИЯ (DATA & NUMBERS) ===================== */}
            {tab === 'values' && (
              <>
                {/* AI QUOTA LAYER */}
                {quotaLayer ? (
                  <>
                    {/* Card 1: Source & Shape */}
                    <section className="card">
                      <div className="card-header">
                        <h3 className="card-title">{t("Источник и форма")}</h3>
                      </div>
                      {pairedHorseshoes ? (
                        <p className="quota-note">
                          {t("Первая подкова показывает короткий лимит, вторая — недельный.")}
                        </p>
                      ) : (
                        <>
                          <div className="field">
                            <select
                              className="select"
                              id="quota-sensor"
                              value={quotaLayer.sensor_id}
                              onChange={(e) => {
                                const sensor_id = e.target.value;
                                const [, provider, metric] = sensor_id.split('.');
                                const service = metric.startsWith('claude_gpt_')
                                  ? 'Claude + GPT'
                                  : provider === 'claude'
                                    ? 'Claude'
                                    : provider === 'chatgpt'
                                      ? 'ChatGPT'
                                      : 'Antigravity';
                                const suffix =
                                  ({
                                    short: t("· 5 ч"),
                                    weekly: t("· Неделя"),
                                    monthly: t("· Месяц"),
                                    weekly_pct: t("· Неделя"),
                                    reset: t("· Сброс"),
                                    weekly_reset: t("· Сброс недели"),
                                  } as Record<string, string>)[
                                    metric.replace(/^claude_gpt_/, '')
                                  ] ?? '';
                                onUpdateLayer({
                                  ...quotaLayer,
                                  sensor_id,
                                  label: service + suffix,
                                  show_unit: true,
                                });
                              }}
                            >
                              {['chatgpt', 'antigravity'].map((id) => (
                                <optgroup
                                  key={id}
                                  label={id === 'chatgpt' ? 'ChatGPT' : 'Antigravity'}
                                >
                                  {Object.entries({
                                    short: t("5 ч"),
                                    weekly: t("Неделя"),
                                    monthly: t("Месяц"),
                                    pct: t("Остаток"),
                                    weekly_pct: t("Неделя (%)"),
                                    reset: t("До сброса"),
                                    weekly_reset: t("До сброса недели"),
                                  }).map(([metric, title]) => {
                                    const key = `ai.${id}.${metric}`;
                                    const reading = sensors.readings.find((r) => r.id === key);
                                    return (
                                      <option value={key} key={key}>
                                        {id === 'chatgpt' ? 'GPT' : 'AG'} · {title} ·{' '}
                                        {reading?.display_text ??
                                          (reading ? Math.round(reading.value) + '%' : '…')}
                                      </option>
                                    );
                                  })}
                                </optgroup>
                              ))}
                              {['claude', 'antigravity.claude_gpt'].map((group) => (
                                <optgroup
                                  key={group}
                                  label={
                                    group === 'claude'
                                      ? 'Claude Code'
                                      : 'Antigravity · Claude + GPT'
                                  }
                                >
                                  {['short', 'weekly'].map((period) => {
                                    const key =
                                      group === 'claude'
                                        ? 'ai.claude.' + period
                                        : 'ai.antigravity.claude_gpt_' + period;
                                    const reading = sensors.readings.find((r) => r.id === key);
                                    return (
                                      <option value={key} key={key}>
                                        {group === 'claude' ? 'Claude' : 'AG Claude + GPT'} ·{' '}
                                        {period === 'short' ? t("5 ч") : t("Неделя")} ·{' '}
                                        {reading?.display_text ?? '…'}
                                      </option>
                                    );
                                  })}
                                </optgroup>
                              ))}
                            </select>
                          </div>

                          <div className="shape-grid">
                            {(['horseshoe', 'ring', 'bar', 'card', 'text'] as const).map(
                              (shape, i) => (
                                <button
                                  key={shape}
                                  type="button"
                                  className={`btn ${(quotaLayer.quota_shape ?? 'card') === shape ? 'active' : ''}`}
                                  onClick={() =>
                                    onUpdateLayer({ ...quotaLayer, quota_shape: shape })
                                  }
                                >
                                  {[t("Подкова"), t("Кольцо"), t("Шкала"), t("Карточка"), t("Текст")][i]}
                                </button>
                              ),
                            )}
                          </div>
                        </>
                      )}
                    </section>

                    {/* Card 2: Daily / Short Limit % */}
                    <section className="card">
                      <div className="card-header">
                        <h3 className="card-title">{t("Дневной лимит (%)")}</h3>
                        {quotaDial && (
                          <Toggle
                            checked={quotaLayer.show_percent ?? true}
                            ariaLabel={t("Дневной лимит (%)")}
                            onChange={(checked) =>
                              onUpdateLayer({ ...quotaLayer, show_percent: checked })
                            }
                          />
                        )}
                      </div>
                      {(!quotaDial || quotaLayer.show_percent !== false) && (
                        <div className="field">
                          <div className="field-label">
                            <span>{t("Размер шрифта")}</span>
                            <span className="field-value tabular">
                              {Math.round(quotaLayer.font_size)} {t("пкс")}
                            </span>
                          </div>
                          <input
                            type="range"
                            min={14}
                            max={140}
                            value={Math.round(quotaLayer.font_size)}
                            onChange={(e) =>
                              onUpdateLayer({
                                ...quotaLayer,
                                font_size: Number(e.target.value),
                              })
                            }
                          />
                        </div>
                      )}
                    </section>

                    {/* Card 3: Weekly Limit % + Second Horseshoe */}
                    {canShowWeeklyPct && (
                      <section className="card">
                        <div className="card-header">
                          <h3 className="card-title">{t("Недельный лимит (%)")}</h3>
                          <Toggle
                            checked={quotaLayer.show_weekly_percent ?? true}
                            ariaLabel={t("Недельный лимит (%)")}
                            onChange={(checked) =>
                              onUpdateLayer({ ...quotaLayer, show_weekly_percent: checked })
                            }
                          />
                        </div>
                        {quotaLayer.show_weekly_percent !== false && (
                          <div className="field">
                            <div className="field-label">
                              <span>{t("Размер % недельного лимита")}</span>
                              <span className="field-value tabular">
                                {Math.round(
                                  quotaLayer.weekly_percent_font_size ??
                                    Math.max(8, Math.min(28, quotaLayer.font_size * 0.52)),
                                )}{' '}
                                {t("пкс")}
                              </span>
                            </div>
                            <input
                              type="range"
                              min={8}
                              max={64}
                              step={1}
                              value={Math.round(
                                quotaLayer.weekly_percent_font_size ??
                                  Math.max(8, Math.min(28, quotaLayer.font_size * 0.52)),
                              )}
                              onChange={(e) =>
                                onUpdateLayer({
                                  ...quotaLayer,
                                  weekly_percent_font_size: e.target.valueAsNumber,
                                })
                              }
                            />
                          </div>
                        )}

                        {canPairHorseshoes && (
                          <>
                            <div className="card-divider" />
                            <div className="switch-row">
                              <span className="switch-row-title">{t("Вторая подкова")}</span>
                              <Toggle
                                checked={quotaLayer.paired_quota ?? false}
                                ariaLabel={t("Вторая подкова")}
                                onChange={(checked) =>
                                  onUpdateLayer({ ...quotaLayer, paired_quota: checked })
                                }
                              />
                            </div>
                            {pairedHorseshoes && (
                              <>
                                <div className="field">
                                  <div className="field-label">
                                    <span>{t("Расположение подков")}</span>
                                  </div>
                                  <select
                                    className="select"
                                    value={quotaLayer.concentric_quota ? 'concentric' : 'offset'}
                                    onChange={(e) =>
                                      onUpdateLayer({
                                        ...quotaLayer,
                                        concentric_quota: e.target.value === 'concentric',
                                      })
                                    }
                                  >
                                    <option value="concentric">{t("Одна внутри другой")}</option>
                                    <option value="offset">{t("Недельная ниже")}</option>
                                  </select>
                                </div>
                                {quotaLayer.concentric_quota ? (
                                  <div className="field">
                                    <div className="field-label">
                                      <span>{t("Расстояние между подковами")}</span>
                                      <span className="field-value tabular">
                                        {quotaLayer.quota_arc_gap ?? 2} {t("пкс")}
                                      </span>
                                    </div>
                                    <input
                                      type="range"
                                      min={0}
                                      max={24}
                                      step={1}
                                      value={quotaLayer.quota_arc_gap ?? 2}
                                      onChange={(e) =>
                                        onUpdateLayer({
                                          ...quotaLayer,
                                          quota_arc_gap: e.target.valueAsNumber,
                                        })
                                      }
                                    />
                                  </div>
                                ) : (
                                  <div className="field">
                                    <div className="field-label">
                                      <span>{t("Смещение второй по вертикали")}</span>
                                      <span className="field-value tabular">
                                        {quotaLayer.quota_inner_offset_y ?? 0} {t("пкс")}
                                      </span>
                                    </div>
                                    <input
                                      type="range"
                                      min={-100}
                                      max={100}
                                      step={1}
                                      value={quotaLayer.quota_inner_offset_y ?? 0}
                                      onChange={(e) =>
                                        onUpdateLayer({
                                          ...quotaLayer,
                                          quota_inner_offset_y: e.target.valueAsNumber,
                                        })
                                      }
                                    />
                                  </div>
                                )}
                                <div className="field">
                                  <div className="field-label">
                                    <span>{t("Толщина второй подковы")}</span>
                                    <span className="field-value tabular">
                                      {Math.round(
                                        quotaLayer.quota_inner_stroke ??
                                          Math.max(
                                            2,
                                            Math.max(3, quotaLayer.font_size * 0.16) *
                                              (quotaLayer.concentric_quota ? 1 : 0.8),
                                          ),
                                      )}{' '}
                                      {t("пкс")}
                                    </span>
                                  </div>
                                  <input
                                    type="range"
                                    min={1}
                                    max={32}
                                    step={1}
                                    value={
                                      quotaLayer.quota_inner_stroke ??
                                      Math.max(
                                        2,
                                        Math.max(3, quotaLayer.font_size * 0.16) *
                                          (quotaLayer.concentric_quota ? 1 : 0.8),
                                      )
                                    }
                                    onChange={(e) =>
                                      onUpdateLayer({
                                        ...quotaLayer,
                                        quota_inner_stroke: e.target.valueAsNumber,
                                      })
                                    }
                                  />
                                </div>
                              </>
                            )}
                          </>
                        )}
                      </section>
                    )}

                    {/* Card 4: Reset Timer */}
                    {quotaDial && quotaHasTimer && (
                      <section className="card">
                        <div className="card-header">
                          <h3 className="card-title">{t("Таймер сброса")}</h3>
                          <Toggle
                            checked={quotaLayer.show_timer ?? true}
                            ariaLabel={t("Таймер сброса")}
                            onChange={(checked) =>
                              onUpdateLayer({ ...quotaLayer, show_timer: checked })
                            }
                          />
                        </div>
                      </section>
                    )}
                  </>
                ) : selectedLayer.kind === 'sensor_value' &&
                  selectedLayer.sensor_id === CLOCK_SENSOR_ID ? (
                  /* CLOCK LAYER */
                  <>
                    <section className="card">
                      <div className="card-header">
                        <h3 className="card-title">{t("Формат времени")}</h3>
                        <Toggle
                          checked={selectedLayer.clock_show_seconds ?? true}
                          ariaLabel={t("Показывать секунды")}
                          onChange={(checked) =>
                            onUpdateLayer({ ...selectedLayer, clock_show_seconds: checked })
                          }
                        />
                      </div>
                      <p className="quota-note">{t("Показывать секунды")}</p>
                      <div className="field">
                        <div className="field-label">
                          <span>{t("Размер шрифта")}</span>
                          <span className="field-value tabular">
                            {Math.round(selectedLayer.font_size)} {t("пкс")}
                          </span>
                        </div>
                        <input
                          type="range"
                          min={14}
                          max={140}
                          value={Math.round(selectedLayer.font_size)}
                          onChange={(e) =>
                            onUpdateLayer({
                              ...selectedLayer,
                              font_size: Number(e.target.value),
                            })
                          }
                        />
                      </div>
                    </section>
                    <section className="card">
                      <div className="card-header">
                        <h3 className="card-title">{t("Подпись")}</h3>
                      </div>
                      <input
                        className="input"
                        value={selectedLayer.label}
                        onChange={(e) =>
                          onUpdateLayer({ ...selectedLayer, label: e.target.value })
                        }
                      />
                    </section>
                  </>
                ) : selectedLayer.kind === 'music' ? (
                  /* MUSIC LAYER */
                  <section className="card">
                    <div className="card-header">
                      <h3 className="card-title">{t("Музыка")}</h3>
                    </div>
                    <p className="quota-note">
                      {sensors.music?.title ??
                        t("Виджет появится, когда начнётся воспроизведение.")}
                    </p>
                    <div className="field">
                      <div className="field-label">
                        <span>{t("Ширина")}</span>
                        <span className="field-value tabular">
                          {Math.round(selectedLayer.width)} {t("пкс")}
                        </span>
                      </div>
                      <input
                        type="range"
                        min={72}
                        max={screenWidth}
                        value={selectedLayer.width}
                        onChange={(e) =>
                          onUpdateLayer({ ...selectedLayer, width: e.target.valueAsNumber })
                        }
                      />
                    </div>
                    <div className="field">
                      <div className="field-label">
                        <span>{t("Размер шрифта")}</span>
                        <span className="field-value tabular">
                          {Math.round(selectedLayer.font_size)} {t("пкс")}
                        </span>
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
                  </section>
                ) : selectedLayer.kind === 'text' ? (
                  /* TEXT LAYER */
                  <section className="card">
                    <div className="card-header">
                      <h3 className="card-title">{t("Текст")}</h3>
                    </div>
                    <input
                      className="input"
                      value={selectedLayer.content}
                      onChange={(e) =>
                        onUpdateLayer({ ...selectedLayer, content: e.target.value })
                      }
                    />
                    <div className="field">
                      <div className="field-label">
                        <span>{t("Размер шрифта")}</span>
                        <span className="field-value tabular">
                          {Math.round(selectedLayer.font_size)} {t("пкс")}
                        </span>
                      </div>
                      <input
                        type="range"
                        min={14}
                        max={140}
                        value={Math.round(selectedLayer.font_size)}
                        onChange={(e) =>
                          onUpdateLayer({ ...selectedLayer, font_size: Number(e.target.value) })
                        }
                      />
                    </div>
                  </section>
                ) : (
                  /* HARDWARE SENSOR (CPU / GPU / RAM / DISK) */
                  <>
                    <section className="card">
                      <div className="card-header">
                        <h3 className="card-title">{t("Датчик и форма")}</h3>
                      </div>
                      <div className="field">
                        <div className="field-label">
                          <span>{t("Датчик")}</span>
                        </div>
                        <select
                          className="select"
                          value={selectedLayer.sensor_id}
                          onChange={(e) =>
                            onUpdateLayer({ ...selectedLayer, sensor_id: e.target.value })
                          }
                        >
                          {sensors.readings
                            .filter((r) => r.category !== 'ai' && r.id !== CLOCK_SENSOR_ID)
                            .map((r) => (
                              <option key={r.id} value={r.id}>
                                {r.name} ({Math.round(r.value)}
                                {r.unit})
                              </option>
                            ))}
                        </select>
                      </div>
                      <div className="field">
                        <div className="field-label">
                          <span>{t("Форма отображения")}</span>
                        </div>
                        <select
                          className="select"
                          value={
                            selectedLayer.kind === 'ring_gauge'
                              ? selectedLayer.style ?? 'horseshoe'
                              : selectedLayer.kind === 'bar_gauge'
                                ? 'bar'
                                : 'value'
                          }
                          onChange={(e) => {
                            const name =
                              sensors.readings.find((r) => r.id === selectedLayer.sensor_id)
                                ?.name ?? selectedLayer.sensor_id;
                            onUpdateLayer(
                              reshapeSensorWidget(selectedLayer, e.target.value as SensorShape, name),
                            );
                          }}
                        >
                          {SENSOR_SHAPES.map(([shape, label]) => (
                            <option key={shape} value={shape}>
                              {t(label)}
                            </option>
                          ))}
                        </select>
                      </div>
                    </section>

                    {selectedLayer.kind !== 'bar_gauge' && (
                      <section className="card">
                        <div className="card-header">
                          <h3 className="card-title">{t("Проценты в центре")}</h3>
                          {selectedLayer.kind === 'ring_gauge' && (
                            <Toggle
                              checked={selectedLayer.show_percent ?? true}
                              ariaLabel={t("Проценты в центре")}
                              onChange={(checked) =>
                                onUpdateLayer({ ...selectedLayer, show_percent: checked })
                              }
                            />
                          )}
                        </div>
                        {(selectedLayer.kind === 'sensor_value' || ringTextVisible) && (
                          <>
                            <div className="field">
                              <div className="field-label">
                                <span>{t("Размер шрифта")}</span>
                                <span className="field-value tabular">
                                  {Math.round(
                                    selectedLayer.kind === 'ring_gauge'
                                      ? ringFontSize(selectedLayer)
                                      : selectedLayer.font_size,
                                  )}{' '}
                                  {t("пкс")}
                                </span>
                              </div>
                              <input
                                type="range"
                                min={selectedLayer.kind === 'ring_gauge' ? 8 : 14}
                                max={
                                  selectedLayer.kind === 'ring_gauge'
                                    ? Math.max(
                                        8,
                                        Math.floor(
                                          Math.min(
                                            72,
                                            (selectedLayer.radius - selectedLayer.thickness / 2) *
                                              0.95,
                                          ),
                                        ),
                                      )
                                    : 140
                                }
                                value={
                                  selectedLayer.kind === 'ring_gauge'
                                    ? ringFontSize(selectedLayer)
                                    : selectedLayer.font_size
                                }
                                onChange={(e) =>
                                  onUpdateLayer({
                                    ...selectedLayer,
                                    font_size: Number(e.target.value),
                                  })
                                }
                              />
                            </div>
                            <div className="field">
                              <div className="field-label">
                                <span>{t("Подпись")}</span>
                              </div>
                              <input
                                className="input"
                                value={selectedLayer.label ?? ''}
                                placeholder={
                                  selectedLayer.kind === 'ring_gauge'
                                    ? sensors.readings.find(
                                        (r) => r.id === selectedLayer.sensor_id,
                                      )?.name ?? t("Название датчика")
                                    : undefined
                                }
                                onChange={(e) =>
                                  onUpdateLayer({ ...selectedLayer, label: e.target.value })
                                }
                              />
                            </div>
                          </>
                        )}
                      </section>
                    )}
                  </>
                )}
              </>
            )}

            {/* ===================== TAB 2: СТИЛЬ (GEOMETRY, COLORS, FONT, BACKDROP) ===================== */}
            {tab === 'style' && (
              <>
                {/* Geometry Card (Arcs / Bars / AI Dial) */}
                {(selectedLayer.kind === 'ring_gauge' ||
                  selectedLayer.kind === 'bar_gauge' ||
                  quotaDial) && (
                  <section className="card">
                    <div className="card-header">
                      <h3 className="card-title">{t("Геометрия")}</h3>
                    </div>

                    {quotaLayer && quotaDial && (
                      <>
                        <div className="field">
                          <div className="field-label">
                            <span>{t("Радиус, пкс")}</span>
                          </div>
                          <input
                            className="input"
                            type="number"
                            min={24}
                            max={160}
                            step={1}
                            placeholder={t("Авто")}
                            value={quotaLayer.quota_radius ?? ''}
                            onChange={(e) => {
                              const radius = e.target.valueAsNumber;
                              onUpdateLayer({
                                ...quotaLayer,
                                quota_radius: Number.isFinite(radius) ? radius : null,
                              });
                            }}
                            onBlur={(e) => {
                              const radius = e.target.valueAsNumber;
                              if (Number.isFinite(radius) && (radius < 24 || radius > 160)) {
                                onUpdateLayer({
                                  ...quotaLayer,
                                  quota_radius: Math.min(160, Math.max(24, radius)),
                                });
                              }
                            }}
                          />
                        </div>
                        {quotaLayer.quota_shape === 'horseshoe' && (
                          <div className="field">
                            <div className="field-label">
                              <span>{t("Толщина первой подковы")}</span>
                              <span className="field-value tabular">
                                {Math.round(
                                  quotaLayer.quota_outer_stroke ??
                                    Math.max(3, quotaLayer.font_size * 0.16),
                                )}{' '}
                                {t("пкс")}
                              </span>
                            </div>
                            <input
                              type="range"
                              min={1}
                              max={32}
                              step={1}
                              value={
                                quotaLayer.quota_outer_stroke ??
                                Math.max(3, quotaLayer.font_size * 0.16)
                              }
                              onChange={(e) =>
                                onUpdateLayer({
                                  ...quotaLayer,
                                  quota_outer_stroke: e.target.valueAsNumber,
                                })
                              }
                            />
                          </div>
                        )}
                      </>
                    )}

                    {selectedLayer.kind === 'ring_gauge' && (
                      <>
                        <div className="field">
                          <div className="field-label">
                            <span>{t("Радиус")}</span>
                            <span className="field-value tabular">
                              {Math.round(selectedLayer.radius)} {t("пкс")}
                            </span>
                          </div>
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
                          <div className="field-label">
                            <span>{t("Толщина дуги")}</span>
                            <span className="field-value tabular">
                              {Math.round(selectedLayer.thickness)} {t("пкс")}
                            </span>
                          </div>
                          <input
                            type="range"
                            min={3}
                            max={44}
                            value={selectedLayer.thickness}
                            onChange={(e) =>
                              onUpdateLayer({
                                ...selectedLayer,
                                thickness: Number(e.target.value),
                              })
                            }
                          />
                        </div>
                      </>
                    )}

                    {selectedLayer.kind === 'bar_gauge' && (
                      <>
                        <div className="field">
                          <div className="field-label">
                            <span>{t("Ширина")}</span>
                            <span className="field-value tabular">
                              {Math.round(selectedLayer.width)} {t("пкс")}
                            </span>
                          </div>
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
                          <div className="field-label">
                            <span>{t("Толщина шкалы")}</span>
                            <span className="field-value tabular">
                              {Math.round(selectedLayer.height)} {t("пкс")}
                            </span>
                          </div>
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
                  </section>
                )}

                {/* Colors Card */}
                <section className="card">
                  <div className="card-header">
                    <h3 className="card-title">{t("Цвета")}</h3>
                  </div>
                  {renderColorRow(selectedLayer)}
                  {'track_color' in selectedLayer && (
                    <div className="field">
                      <div className="field-label">
                        <span>{t("Цвет фона шкалы")}</span>
                      </div>
                      <div className="swatches">
                        {['#FFFFFF24', '#1E2430', '#00000088', '#3A4358'].map((hex) => (
                          <button
                            key={hex}
                            type="button"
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
                </section>

                {/* Typography & Label Card */}
                {(selectedLayer.kind === 'sensor_value' ||
                  selectedLayer.kind === 'text' ||
                  ringTextVisible ||
                  selectedLayer.kind === 'music') && (
                  <section className="card">
                    <div className="card-header">
                      <h3 className="card-title">{t("Шрифт и начертание")}</h3>
                    </div>
                    {quotaLayer && (
                      <div className="field">
                        <div className="field-label">
                          <span>{t("Подпись")}</span>
                        </div>
                        <input
                          className="input"
                          value={quotaLayer.label}
                          onChange={(e) =>
                            onUpdateLayer({ ...quotaLayer, label: e.target.value })
                          }
                        />
                      </div>
                    )}
                    <div className="field">
                      <div className="field-label">
                        <span>{t("Шрифт")}</span>
                      </div>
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
                      <div className="field-label">
                        <span>{t("Толщина шрифта")}</span>
                      </div>
                      <div className="segmented">
                        {[
                          { w: 300, label: t("Тонкий") },
                          { w: 400, label: t("Обычный") },
                          { w: 700, label: t("Жирный") },
                        ].map((opt) => (
                          <button
                            key={opt.w}
                            type="button"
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
                  </section>
                )}

                {/* Backdrop Card */}
                <section className="card">
                  <div className="card-header">
                    <h3 className="card-title">{t("Полупрозрачная подложка")}</h3>
                    <Toggle
                      checked={selectedLayer.backdrop ?? false}
                      ariaLabel={t("Полупрозрачная подложка")}
                      onChange={(checked) =>
                        onUpdateLayer({ ...selectedLayer, backdrop: checked })
                      }
                    />
                  </div>
                  {selectedLayer.backdrop && (
                    <>
                      <div className="field">
                        <div className="field-label">
                          <span>{t("Прозрачность подложки")}</span>
                          <span className="field-value tabular">
                            {100 - (selectedLayer.backdrop_opacity ?? 65)}%
                          </span>
                        </div>
                        <input
                          type="range"
                          min={0}
                          max={100}
                          step={1}
                          value={100 - (selectedLayer.backdrop_opacity ?? 65)}
                          onChange={(e) =>
                            onUpdateLayer({
                              ...selectedLayer,
                              backdrop_opacity: 100 - e.target.valueAsNumber,
                            })
                          }
                        />
                      </div>
                      {(selectedLayer.backdrop_opacity ?? 65) > 0 && (
                        <div className="field">
                          <div className="field-label">
                            <span>{t("Цвет подложки")}</span>
                            <input
                              type="color"
                              className="color-picker-native"
                              value={selectedLayer.backdrop_color ?? '#0D0F14'}
                              onChange={(e) =>
                                onUpdateLayer({
                                  ...selectedLayer,
                                  backdrop_color: e.target.value,
                                })
                              }
                            />
                          </div>
                        </div>
                      )}
                    </>
                  )}
                </section>
              </>
            )}

            {/* ===================== TAB 3: ПОЗИЦИЯ (COORDS, ROTATION, LOCK) ===================== */}
            {tab === 'position' && (
              <>
                <section className="card">
                  <div className="card-header">
                    <h3 className="card-title">{t("Координаты")}</h3>
                  </div>
                  <div className="row-2">
                    <div className="field">
                      <div className="field-label">
                        <span>X</span>
                      </div>
                      <input
                        className="input tabular"
                        type="number"
                        value={Math.round(selectedLayer.x)}
                        onChange={(e) =>
                          Number.isFinite(e.target.valueAsNumber) &&
                          onUpdateLayer({ ...selectedLayer, x: e.target.valueAsNumber })
                        }
                      />
                    </div>
                    <div className="field">
                      <div className="field-label">
                        <span>Y</span>
                      </div>
                      <input
                        className="input tabular"
                        type="number"
                        value={Math.round(selectedLayer.y)}
                        onChange={(e) =>
                          Number.isFinite(e.target.valueAsNumber) &&
                          onUpdateLayer({ ...selectedLayer, y: e.target.valueAsNumber })
                        }
                      />
                    </div>
                  </div>
                  <button
                    className="btn"
                    style={{ width: '100%' }}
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
                    <Maximize2 size={13} /> {t("Центрировать слой")}
                  </button>
                </section>

                <section className="card">
                  <div className="card-header">
                    <h3 className="card-title">{t("Поворот виджета")}</h3>
                    <span className="field-value tabular">{selectedLayer.rotation ?? 0}°</span>
                  </div>
                  <input
                    type="range"
                    min={-180}
                    max={180}
                    step={1}
                    value={selectedLayer.rotation ?? 0}
                    onChange={(e) =>
                      onUpdateLayer({ ...selectedLayer, rotation: e.target.valueAsNumber })
                    }
                  />
                  {(selectedLayer.rotation ?? 0) !== 0 && (
                    <button
                      className="btn"
                      onClick={() => onUpdateLayer({ ...selectedLayer, rotation: 0 })}
                    >
                      <RotateCcw size={12} /> 0°
                    </button>
                  )}
                </section>

                <section className="card">
                  <div className="card-header">
                    <h3 className="card-title">{t("Закрепить на экране")}</h3>
                    <Toggle
                      checked={Boolean(selectedLayer.locked)}
                      ariaLabel={t("Закрепить на экране")}
                      onChange={(checked) =>
                        onUpdateLayer({ ...selectedLayer, locked: checked })
                      }
                    />
                  </div>
                </section>
              </>
            )}
          </>
        )}
      </div>
    </aside>
  );
}
