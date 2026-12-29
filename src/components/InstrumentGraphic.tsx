import { useId } from 'react';
import type { Instrument } from '../types';

interface GraphicProps {
  instrument: Instrument;
  progress: number;
  color: string;
  track: string;
  value: string;
  secondary?: number;
  second?: string;
  samples?: number[];
  label?: string;
}

// SVG is used for the picker and the browser demo. Native preview uses the LCD frame.
export function InstrumentGraphic({
  instrument: i,
  progress: p,
  color,
  track,
  value,
  secondary = 0,
  second = '—',
  samples = [],
  label = '',
}: GraphicProps) {
  const id = useId();
  const { shape, width: w, detail: n, stroke: t, text_size: font, text_color: ink } = i;
  const pad = i.show_label && label && shape !== 'card' ? Math.min(font * 0.68, i.height * 0.24) : 0;
  const h = i.height - pad,
    x = w / 2,
    y = h / 2,
    d = Math.min(w, h),
    r = (d - t) / 2;
  const range = (count: number) => Array.from({ length: count }, (_, j) => j);
  const text = (s: string, cx: number, cy: number, limit: number, size = font, fill = ink) => (
    <text
      x={cx}
      y={cy}
      fill={fill}
      textAnchor="middle"
      dominantBaseline="central"
      fontSize={Math.min(size, limit / (Math.max(1, s.length) * 0.63))}
      fontWeight={700}
    >
      {s}
    </text>
  );
  const progress = (path: string, percent = p, fg = color, thickness = t) => (
    <>
      <path d={path} fill="none" stroke={track} strokeWidth={thickness} />
      {percent > 0 && (
        <path
          d={path}
          fill="none"
          stroke={fg}
          strokeWidth={thickness}
          pathLength={100}
          strokeDasharray={[100 * percent, 101].join(' ')}
        />
      )}
    </>
  );
  const ring = (radius: number, percent: number, fg: string) =>
    progress(['M', x, y - radius, 'a', radius, radius, 0, 1, 1, -0.01, 0].join(' '), percent, fg);
  const graph = (count: number) => (samples.length ? samples.slice(-count) : [p, p]);
  function content() {
    switch (shape) {
      case 'speedometer': {
        const radius = Math.min((w - t) / 2, h * 0.66 - t / 2),
          base = h * 0.66;
        return (
          <>
            {progress(['M', x - radius, base, 'a', radius, radius, 0, 0, 1, radius * 2, 0].join(' '))}
            {range(n + 1).map((j) => (
              <path
                key={j}
                stroke={ink}
                strokeWidth={radius * 0.025}
                transform={'rotate(' + (j * 180) / n + ' ' + x + ' ' + base + ')'}
                d={['M', x - radius * 0.88, base, 'h', radius * (j % 4 ? 0.12 : 0.23)].join(' ')}
              />
            ))}
            <line
              x1={x}
              y1={base}
              x2={x - radius * Math.cos(p * Math.PI)}
              y2={base - radius * Math.sin(p * Math.PI)}
              stroke={ink}
              strokeWidth={radius * 0.05}
            />
            <circle cx={x} cy={base} r={radius * 0.09} fill={track} stroke={ink} strokeWidth={2} />
            {text(value, x, h * 0.86, w * 0.88, Math.min(font, h * 0.27))}
          </>
        );
      }
      case 'dual': {
        const inner = r - t - Math.min(n, (r - t) * 0.45);
        return (
          <>
            {ring(r, p, color)}
            {ring(inner, secondary, i.second_color)}
            {text(value, x, y - inner * 0.29, inner * 1.45)}
            {value && text(second, x, y + inner * 0.35, inner * 1.4, font * 0.76, i.second_color)}
          </>
        );
      }
      case 'ticks':
        return (
          <>
            {range(n).map((j) => (
              <line
                key={j}
                x1={x}
                x2={x}
                y1={y - r}
                y2={y - r * 0.78}
                transform={'rotate(' + (j * 360) / n + ' ' + x + ' ' + y + ')'}
                stroke={j < Math.round(p * n) ? color : track}
                strokeWidth={t}
              />
            ))}
            {text(value, x, y, r * 1.3)}
          </>
        );
      case 'column':
      case 'thermometer': {
        const bulb = shape === 'thermometer',
          a = 0.13 * h,
          z = (bulb ? 0.83 : 0.87) * h;
        return (
          <>
            <line x1={w * 0.18} x2={w * 0.18} y1={a} y2={z} stroke={ink} strokeWidth={d * 0.18} />
            {progress(['M', w * 0.18, z, 'V', a].join(' '), p, color, Math.max(1, d * 0.18 - t))}
            {bulb && (
              <circle cx={w * 0.18} cy={z} r={d * 0.14} stroke={ink} strokeWidth={t / 2} fill={color} />
            )}
            {n > 0 &&
              range(n + 1).map((j) => (
                <path
                  key={j}
                  d={['M', 0.34 * w, a + ((z - a) * j) / n, 'h', w * (j % 2 ? 0.04 : 0.07)].join(' ')}
                  stroke={ink}
                  strokeWidth={d * 0.012}
                />
              ))}
            {text(value, w * 0.71, y, w * 0.54)}
          </>
        );
      }
      case 'equalizer':
      case 'matrix':
      case 'honeycomb': {
        const hex = shape === 'honeycomb',
          dx = w / (n + (hex ? 0.5 : 0)),
          header = value ? h * 0.36 : 0;
        const gh = h - header,
          rows = Math.max(1, Math.min(14, Math.round(((gh * n) / w) * (hex ? 1.14 : 1))));
        const dy = gh / rows,
          rad = Math.max(0.7, Math.min(dx, dy) / 2 - t / 4),
          data = graph(n);
        return (
          <>
            {text(value, x, header * 0.43, w, Math.min(font, h * 0.32))}
            {range(n).map((j) =>
              shape === 'equalizer' ? (
                <g key={j}>
                  {progress(
                    ['M', dx * (j + 0.5), h - t / 2, 'V', header + t / 2].join(' '),
                    data[Math.max(0, j + data.length - n)],
                    color,
                    Math.min(t, dx * 0.93),
                  )}
                </g>
              ) : (
                range(rows).map((k) => {
                  const a = dx * (j + 0.5 + (hex ? (k % 2) / 2 : 0)),
                    b = header + dy * (k + 0.5);
                  const fill = j * rows + k < Math.round(n * rows * p) ? color : track;
                  return hex ? (
                    <polygon
                      key={k}
                      fill={fill}
                      points={range(6)
                        .map((m) =>
                          [a + rad * Math.sin((m * Math.PI) / 3), b - rad * Math.cos((m * Math.PI) / 3)].join(
                            ',',
                          ),
                        )
                        .join(' ')}
                    />
                  ) : (
                    <circle key={k} cx={a} cy={b} r={rad} fill={fill} />
                  );
                })
              ),
            )}
          </>
        );
      }
      case 'wave':
        return (
          <>
            <defs>
              <clipPath id={id}>
                <circle cx={x} cy={y} r={r} />
              </clipPath>
            </defs>
            <circle cx={x} cy={y} r={r} fill={track} stroke={color} strokeWidth={t} />
            <g clipPath={'url(#' + id + ')'}>
              {[0, 2].map((phase) => (
                <polygon
                  key={phase}
                  fill={color}
                  opacity={phase ? 0.6 : 0.32}
                  points={
                    range(51)
                      .map((j) =>
                        [
                          (w * j) / 50,
                          y + r * (1 - 2 * p + Math.min(n * 0.02, p, 1 - p) * Math.sin(j * 0.16 + phase)),
                        ].join(','),
                      )
                      .join(' ') +
                    ' ' +
                    w +
                    ',' +
                    h +
                    ' 0,' +
                    h
                  }
                />
              ))}
            </g>
            {text(value, x, y, d * 0.78)}
          </>
        );
      case 'split': {
        const cy = value ? h * 0.72 : y;
        return (
          <>
            {text(value, x, h * 0.25, w, Math.min(font, h * 0.45))}
            {[-1, 1].map((s) => (
              <g key={s}>{progress(['M', x, cy, 'h', (s * (w - t)) / 2].join(' '))}</g>
            ))}
            {n > 0 && (
              <line x1={x} x2={x} y1={cy - t / 2 - n} y2={cy + t / 2 + n} stroke={ink} strokeWidth={2} />
            )}
          </>
        );
      }
      case 'led': {
        const digits = value.match(/^-?\d+/)?.[0] ?? '-',
          unit = value.replace(/^-?\d+(\.\d+)?/, '');
        const size = Math.min(font, h * 0.94, (w - n * digits.length) / (digits.length * 0.62 + 0.7));
        const dx = size * 0.62 + n;
        return (
          <g
            transform={
              'translate(' + (x - (dx * digits.length + size * 0.7) / 2) + ' ' + (y - size / 2) + ')'
            }
          >
            {digits.split('').map((ch, j) => (
              <g key={j} transform={'translate(' + j * dx + ' 0) scale(' + size / 100 + ')'}>
                {['M10 5H50', 'M55 11V44', 'M55 56V89', 'M10 95H50', 'M5 56V89', 'M5 11V44', 'M10 50H50'].map(
                  (path, k) => (
                    <path
                      key={path}
                      d={path}
                      strokeWidth={Math.min(13, (t * 100) / size)}
                      stroke={
                        ([63, 6, 91, 79, 102, 109, 125, 7, 127, 111][+ch] ?? 64) & (1 << k) ? color : track
                      }
                    />
                  ),
                )}
              </g>
            ))}
            {text(unit, dx * digits.length + size * 0.35, size / 2, size * 0.69, size * 0.7, color)}
          </g>
        );
      }
      case 'perimeter':
      case 'corner': {
        const c = shape === 'corner',
          q = t / 2,
          rad = Math.min(n, d / 2 - q);
        const sx = c && i.corner % 2 ? -1 : 1,
          sy = c && i.corner > 1 ? -1 : 1;
        const path = c
          ? ['M', q, h - q, 'V', q + rad, 'Q', q, q, q + rad, q, 'H', w - q]
          : [
              'M',
              w * 0.72,
              h - q,
              'H',
              q + rad,
              'Q',
              q,
              h - q,
              q,
              h - q - rad,
              'V',
              q + rad,
              'Q',
              q,
              q,
              q + rad,
              q,
              'H',
              w - q - rad,
              'Q',
              w - q,
              q,
              w - q,
              q + rad,
              'V',
              h - q - rad,
              'Q',
              w - q,
              h - q,
              w - q - rad,
              h - q,
              'Z',
            ];
        return (
          <>
            <g
              transform={
                'translate(' + (sx < 0 ? w : 0) + ' ' + (sy < 0 ? h : 0) + ') scale(' + sx + ' ' + sy + ')'
              }
            >
              {progress(path.join(' '))}
            </g>
            {text(value, x + (c ? sx * w * 0.19 : 0), y + (c ? sy * h * 0.19 : 0), w * (c ? 0.58 : 0.76))}
          </>
        );
      }
      case 'chip':
      case 'card': {
        const card = shape === 'card',
          side = card ? d * 0.32 : Math.min(w, h * (value ? 0.73 : 1));
        const pins = card ? 3 : n,
          data = graph(n),
          stroke = card ? side * 0.08 : t;
        return (
          <>
            {card && <rect width={w} height={h} rx={d * 0.11} fill={track} />}
            <g
              transform={'translate(' + (card ? w * 0.19 : x) + ' ' + (card ? h * 0.35 : side / 2) + ')'}
              stroke={card ? color : ink}
              strokeWidth={stroke}
            >
              {range(4).map((j) => (
                <g key={j} transform={'rotate(' + 90 * j + ')'}>
                  {range(pins).map((k) => (
                    <path
                      key={k}
                      d={[
                        'M',
                        side * 0.68 * ((k + 0.5) / pins - 0.5),
                        -side * 0.34,
                        'V',
                        (-side + stroke) / 2,
                      ].join(' ')}
                    />
                  ))}
                </g>
              ))}
              {!card && (
                <rect
                  x={-side * 0.34}
                  y={side * 0.68 * (0.5 - p)}
                  width={side * 0.68}
                  height={side * 0.68 * p}
                  fill={color}
                  stroke="none"
                />
              )}
              <rect
                x={-side * 0.34}
                y={-side * 0.34}
                width={side * 0.68}
                height={side * 0.68}
                rx={side * 0.04}
                fill="none"
              />
            </g>
            {card ? (
              <>
                {text(label, w * 0.65, h * 0.17, w * 0.62, font * 0.48)}
                {text(value, w * 0.65, h * 0.44, w * 0.64)}
                <polyline
                  strokeWidth={t}
                  fill="none"
                  stroke={color}
                  points={data
                    .map((v, k) =>
                      [w * (0.07 + (0.86 * k) / Math.max(1, data.length - 1)), h * (0.9 - v * 0.22)].join(
                        ',',
                      ),
                    )
                    .join(' ')}
                />
              </>
            ) : (
              text(value, x, h * 0.86, w)
            )}
          </>
        );
      }
    }
  }
  return (
    <g transform={'translate(' + -x + ' ' + -i.height / 2 + ')'} strokeLinecap="round" strokeLinejoin="round">
      {pad > 0 && text(label, x, pad / 2, w, pad)}
      <g transform={'translate(0 ' + pad + ')'}>{content()}</g>
    </g>
  );
}
