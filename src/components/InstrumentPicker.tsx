import { useLocale } from '../lib/i18n';
import presets from '../lib/instruments.json';
import { reshapeSensorWidget, sensorScaleMax, saveInstrument } from '../lib/layerBounds';
import {
  SENSOR_SHAPES,
  type Instrument,
  type InstrumentShape,
  type Layer,
  type SensorLayer,
  type SensorReading,
  type SensorShape,
} from '../types';
import { InstrumentGraphic } from './InstrumentGraphic';

type Ring = Extract<Layer, { kind: 'ring_gauge' }>;
type Preset = (typeof presets)[number];
type Props = {
  layer: SensorLayer;
  readings: SensorReading[];
  onChange: (layer: Layer) => void;
  width: number;
  height: number;
};
const defaults: Record<string, [number, number]> = {
  speedometer: [4, 32],
  dual: [0, 16],
  ticks: [8, 72],
  column: [0, 20],
  thermometer: [0, 20],
  equalizer: [4, 28],
  honeycomb: [4, 16],
  matrix: [4, 24],
  wave: [0, 15],
  split: [0, 16],
  led: [0, 10],
  perimeter: [0, 50],
  corner: [0, 50],
  chip: [2, 8],
  card: [5, 60],
};

function makeInstrument(preset: Preset, second?: SensorReading): Instrument {
  const { shape, width, height, detail, stroke, text_size } = preset;
  return {
    shape: shape as InstrumentShape,
    width,
    height,
    detail,
    stroke,
    text_size,
    second_id: second?.id ?? 'cpu.temp',
    second_color: '#FFB020',
    second_max: sensorScaleMax(second?.unit ?? '°C'),
    text_color: '#FFFFFF',
    corner: 0,
    show_label: false,
  };
}

function basicShape(layer: SensorLayer): SensorShape {
  if (layer.kind === 'bar_gauge') return 'bar';
  if (layer.kind === 'sparkline') return 'sparkline';
  if (layer.kind === 'ring_gauge') return layer.style ?? 'horseshoe';
  return 'value';
}

function BasicSample({ shape }: { shape: SensorShape }) {
  const mint = '#29E7CC';
  const track = '#26384C';
  const gauge = shape === 'horseshoe' || shape === 'segmented';
  const semi = shape === 'semi';
  const path = gauge
    ? 'M22 51 A26 26 0 1 1 64 51'
    : semi
      ? 'M12 43 A31 31 0 0 1 74 43'
      : 'M43 5 a27 27 0 1 1 -0.01 0';
  const segmented = shape === 'segmented';
  return (
    <svg viewBox="0 0 86 64" fill="none" strokeLinecap="round">
      {shape === 'bar' ? (
        <>
          <path d="M7 46H79" stroke={track} strokeWidth="8" />
          <path d="M7 46H56" stroke={mint} strokeWidth="8" />
        </>
      ) : shape === 'sparkline' ? (
        <>
          <path d="M4 49L14 38L24 45L33 33L44 42L54 35L64 40L74 28L82 32V58H4Z" fill="#29E7CC30" />
          <path
            d="M4 49L14 38L24 45L33 33L44 42L54 35L64 40L74 28L82 32"
            stroke={mint}
            strokeWidth="3"
            strokeLinejoin="round"
          />
        </>
      ) : (
        shape !== 'value' && (
          <g strokeWidth={shape === 'minimal_ring' ? 2 : 6} strokeLinecap={segmented ? 'butt' : 'round'}>
            <path
              d={path}
              pathLength="100"
              stroke={track}
              strokeDasharray={segmented ? '5 1.25' : undefined}
            />
            <path
              d={path}
              pathLength="100"
              stroke={mint}
              strokeDasharray={segmented ? '5 1.25 '.repeat(10) + '5 100' : '68 100'}
            />
          </g>
        )
      )}
      <text
        x="43"
        y={shape === 'bar' ? 30 : shape === 'sparkline' ? 21 : semi ? 48 : shape === 'value' ? 42 : 39}
        textAnchor="middle"
        fill={shape === 'value' ? mint : '#fff'}
        fontSize={shape === 'value' ? 32 : 19}
        fontWeight="700"
      >
        68%
      </text>
    </svg>
  );
}

// These previews are illustrative and independent of live sensor updates.
const choices = [
  ...SENSOR_SHAPES.map(([shape, name]) => ({ shape, name, preview: <BasicSample shape={shape} /> })),
  ...presets.map((preset) => ({
    shape: preset.shape,
    name: preset.name,
    preset,
    preview: (
      <svg
        aria-hidden="true"
        viewBox={[-preset.width / 2, -preset.height / 2, preset.width, preset.height].join(' ')}
      >
        <InstrumentGraphic
          instrument={makeInstrument(preset)}
          progress={preset.shape === 'thermometer' ? 0.56 : 0.68}
          color={preset.shape === 'thermometer' ? '#FFB020' : '#29E7CC'}
          track="#26384C"
          value={preset.shape === 'thermometer' ? '56°C' : '68%'}
          second="56°C"
          secondary={0.56}
          samples={[0.5, 0.2, 0.54, 0.62, 0.36, 0.49, 0.78, 0.63, 0.7, 0.55, 0.74, 0.68]}
          label="CPU"
        />
      </svg>
    ),
  })),
];

export function InstrumentPicker({ layer, readings, onChange, width, height }: Props) {
  const { t } = useLocale();
  const active = layer.kind === 'ring_gauge' ? layer.instrument : undefined;
  const selected = active?.shape ?? basicShape(layer);
  function choose(preset: Preset) {
    const source = readings.find((r) => r.id === layer.sensor_id);
    const group = layer.sensor_id.split('.')[0];
    const other = readings.filter((r) => r.id !== layer.sensor_id);
    const second =
      other.find((r) => r.id === group + (source?.unit === '°C' ? '.load' : '.temp')) ??
      other.find((r) => r.id === 'cpu.temp') ??
      other[0];
    const instrument = makeInstrument(preset, second);
    const ring =
      layer.kind === 'ring_gauge' ? layer : reshapeSensorWidget(layer, 'circle', source?.unit ?? '');
    if (ring.kind !== 'ring_gauge') return;
    const instrument_bank = saveInstrument(ring);
    const saved = instrument_bank[preset.shape];
    const position = { x: ring.x, y: ring.y };
    if (saved?.instrument) {
      onChange({
        ...ring,
        ...saved,
        ...(ring.locked ? position : {}),
        instrument: saved.instrument,
        instrument_bank,
      });
      return;
    }
    const full = preset.shape === 'perimeter';
    if (full) {
      instrument.width = width;
      instrument.height = height;
    }
    if (!ring.locked && active?.shape === 'perimeter' && instrument_bank.original) {
      position.x = instrument_bank.original.x;
      position.y = instrument_bank.original.y;
    }
    const color = preset.shape === 'thermometer' ? '#FFB020' : '#29E7CC';
    onChange({
      ...ring,
      instrument,
      instrument_bank,
      color,
      thermo_color: false,
      color_end: null,
      track_color: '#203044',
      show_percent: true,
      ...(full && !ring.locked ? { x: width / 2, y: height / 2 } : position),
    });
  }
  return (
    <div className="instrument-grid" role="group" aria-label={t('Стиль виджета')}>
      {choices.map((choice) => (
        <button
          key={choice.shape}
          className="btn"
          type="button"
          aria-pressed={selected === choice.shape}
          onClick={() => {
            if (choice.shape === selected) return;
            if ('preset' in choice) return choose(choice.preset);
            const reading = readings.find((r) => r.id === layer.sensor_id);
            onChange(reshapeSensorWidget(layer, choice.shape, reading?.unit ?? ''));
          }}
        >
          <span className="sample" aria-hidden="true">
            {choice.preview}
          </span>
          <span className="caption">{t(choice.name)}</span>
        </button>
      ))}
    </div>
  );
}

export function InstrumentFields({ layer, readings, onChange, width, height }: Props & { layer: Ring }) {
  const { t } = useLocale();
  const i = layer.instrument!;
  const preset = presets.find((p) => p.shape === i.shape)!;
  const [min, max] = defaults[i.shape];
  const set = (patch: Partial<Instrument>) => onChange({ ...layer, instrument: { ...i, ...patch } });
  const slider = (
    key: 'width' | 'height' | 'stroke' | 'text_size' | 'detail' | 'second_max',
    title: string,
    low: number,
    high: number,
  ) => (
    <label className="field">
      <span className="field-label">
        {t(title)}
        <span className="field-value tabular">{Math.round(i[key])}</span>
      </span>
      <input
        type="range"
        min={low}
        max={high}
        value={Math.round(i[key])}
        onChange={(e) => set({ [key]: Number(e.target.value) })}
      />
    </label>
  );
  const color = (key: 'text_color' | 'second_color', title: string) => (
    <label className="field-label">
      {t(title)}
      <input
        type="color"
        className="color-picker-native"
        value={i[key]}
        onChange={(e) => set({ [key]: e.target.value })}
      />
    </label>
  );
  const square = ['ticks', 'wave', 'dual'].includes(i.shape);
  return (
    <>
      {square ? (
        <label className="field">
          <span className="field-label">
            {t('Диаметр')}
            <span>{Math.round(i.width)}</span>
          </span>
          <input
            type="range"
            min={32}
            max={Math.min(width, height)}
            value={i.width}
            onChange={(e) => set({ width: Number(e.target.value), height: Number(e.target.value) })}
          />
        </label>
      ) : (
        <>
          {slider('width', 'Ширина', 40, width)}
          {slider('height', 'Высота', 28, height)}
        </>
      )}
      {slider(
        'stroke',
        ['matrix', 'honeycomb'].includes(i.shape) ? 'Зазор' : 'Толщина линии',
        1,
        Math.max(2, Math.floor(Math.min(i.width, i.height) * 0.18)),
      )}
      {slider('detail', preset.label, min, max)}
      {i.shape === 'dual' && (
        <>
          <label className="field">
            {t('Внутреннее кольцо')}
            <select
              className="select"
              value={i.second_id}
              onChange={(e) => {
                const r = readings.find((r) => r.id === e.target.value);
                if (r) set({ second_id: r.id, second_max: sensorScaleMax(r.unit) });
              }}
            >
              {!readings.some((r) => r.id === i.second_id) && (
                <option value={i.second_id}>{i.second_id}</option>
              )}
              {readings.map((r) => (
                <option key={r.id} value={r.id}>
                  {r.name} ({r.unit})
                </option>
              ))}
            </select>
          </label>
          {slider(
            'second_max',
            'Максимум внутренней шкалы',
            1,
            Math.max(200, sensorScaleMax(readings.find((r) => r.id === i.second_id)?.unit ?? '') * 2),
          )}
          {color('second_color', 'Цвет второго датчика')}
        </>
      )}
      {i.shape === 'corner' && (
        <label className="field">
          {t('Угол')}
          <select
            className="select"
            value={i.corner}
            onChange={(e) => set({ corner: Number(e.target.value) })}
          >
            {['Сверху слева', 'Сверху справа', 'Снизу слева', 'Снизу справа'].map((s, k) => (
              <option key={s} value={k}>
                {t(s)}
              </option>
            ))}
          </select>
        </label>
      )}
      {i.shape !== 'card' && layer.label && (
        <label className="checkbox-row">
          {t('Подпись сверху')}
          <input
            type="checkbox"
            checked={i.show_label}
            onChange={(e) => set({ show_label: e.target.checked })}
          />
        </label>
      )}
      {(layer.show_percent !== false || i.shape === 'led') && slider('text_size', 'Размер текста', 8, 120)}
      {(i.shape !== 'led' || i.show_label) && color('text_color', 'Цвет текста')}
    </>
  );
}
