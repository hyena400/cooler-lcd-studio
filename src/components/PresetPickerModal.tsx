import { useState } from 'react';
import { useLocale } from '../lib/i18n';
import { THEME_PRESETS, type PresetCategory, type ThemePresetMeta } from '../lib/themePresets';

interface PresetPickerModalProps {
  onPick: (presetId: string) => void;
  onClose: () => void;
}

function MiniArc({
  cx,
  cy,
  r,
  color,
  pct,
  value,
  sub,
  fullCircle = false,
  backdrop = false,
}: {
  cx: number;
  cy: number;
  r: number;
  color: string;
  pct: number;
  value: string;
  sub: string;
  fullCircle?: boolean;
  backdrop?: boolean;
}) {
  const circ = 2 * Math.PI * r;
  const sweep = fullCircle ? 360 : 250;
  const start = fullCircle ? -90 : 145;
  const arcLen = circ * (sweep / 360);
  const fillLen = arcLen * pct;
  const sw = Math.max(3, r * 0.17);
  return (
    <g>
      {backdrop && <circle cx={cx} cy={cy} r={r + 5} fill="rgba(10,13,20,0.74)" />}
      <circle
        cx={cx}
        cy={cy}
        r={r}
        fill="none"
        stroke="rgba(255,255,255,0.16)"
        strokeWidth={sw}
        strokeDasharray={`${arcLen} ${circ}`}
        strokeLinecap="round"
        transform={`rotate(${start} ${cx} ${cy})`}
      />
      <circle
        cx={cx}
        cy={cy}
        r={r}
        fill="none"
        stroke={color}
        strokeWidth={sw}
        strokeDasharray={`${fillLen} ${circ}`}
        strokeLinecap="round"
        transform={`rotate(${start} ${cx} ${cy})`}
      />
      <text
        x={cx}
        y={cy - r * 0.18}
        textAnchor="middle"
        fill={color}
        fontSize={Math.max(6, r * 0.28)}
        fontWeight="700"
        fontFamily="Segoe UI, sans-serif"
      >
        {sub}
      </text>
      <text
        x={cx}
        y={cy + r * 0.34}
        textAnchor="middle"
        fill="#F8FAFC"
        fontSize={Math.max(8, r * 0.42)}
        fontWeight="700"
        fontFamily="Segoe UI, sans-serif"
      >
        {value}
      </text>
    </g>
  );
}

function PresetMiniScreen({ preset }: { preset: ThemePresetMeta }) {
  const gradId = `preset-grad-${preset.id}`;
  const isGif = preset.category === 'gif';

  return (
    <svg viewBox="0 0 240 160" className="preset-svg" aria-hidden="true">
      <defs>
        <linearGradient id={gradId} x1="0" y1="0" x2="1" y2="1">
          <stop offset="0%" stopColor={isGif ? '#1a2033' : '#0f1420'} />
          <stop offset="55%" stopColor={isGif ? '#242e48' : '#161e2e'} />
          <stop offset="100%" stopColor="#0c1018" />
        </linearGradient>
      </defs>
      <rect width="240" height="160" rx="10" fill={`url(#${gradId})`} />

      {isGif && (
        <g opacity="0.32">
          <circle
            cx={preset.id === 'gif-sidebar' ? 152 : 120}
            cy={preset.id === 'gif-top' ? 96 : preset.id === 'gif-bottom' ? 60 : 80}
            r="26"
            fill="none"
            stroke="#CBD5E1"
            strokeWidth="1.2"
            strokeDasharray="3 3"
          />
          <text
            x={preset.id === 'gif-sidebar' ? 152 : 120}
            y={(preset.id === 'gif-top' ? 96 : preset.id === 'gif-bottom' ? 60 : 80) + 3}
            textAnchor="middle"
            fill="#E2E8F0"
            fontSize="8"
            fontFamily="Segoe UI, sans-serif"
          >
            GIF / Видео
          </text>
        </g>
      )}

      {preset.id === 'dual-ring' && (
        <g>
          <text x="120" y="24" textAnchor="middle" fill="#F8FAFC" fontSize="15" fontWeight="700" fontFamily="Segoe UI, sans-serif">
            19:15
          </text>
          <MiniArc cx={68} cy={86} r={37} color="#FFB020" pct={0.62} value="58°C" sub="CPU" fullCircle />
          <MiniArc cx={172} cy={86} r={37} color="#7AD3FF" pct={0.54} value="52°C" sub="GPU" fullCircle />
          <text x="120" y="147" textAnchor="middle" fill="#5EE3A8" fontSize="10.5" fontWeight="700" fontFamily="Segoe UI, sans-serif">
            RAM 44%
          </text>
        </g>
      )}

      {preset.id === 'hero-cpu' && (
        <g>
          <text x="120" y="21" textAnchor="middle" fill="#CBD5E1" fontSize="12" fontWeight="700" fontFamily="Segoe UI, sans-serif">
            19:15
          </text>
          <MiniArc cx={120} cy={80} r={44} color="#FFB020" pct={0.64} value="58°C" sub="CPU" />
          <text x="48" y="146" textAnchor="middle" fill="#FF8C42" fontSize="11" fontWeight="700" fontFamily="Segoe UI, sans-serif">
            CPU 34%
          </text>
          <text x="192" y="146" textAnchor="middle" fill="#7AD3FF" fontSize="11" fontWeight="700" fontFamily="Segoe UI, sans-serif">
            GPU 51°C
          </text>
        </g>
      )}

      {preset.id === 'telemetry-bars' && (
        <g>
          <text x="46" y="24" textAnchor="middle" fill="#F8FAFC" fontSize="13.5" fontWeight="700" fontFamily="Segoe UI, sans-serif">
            19:15
          </text>
          <circle cx="170" cy="19" r="4.5" fill="#FFD166" />
          <text x="196" y="24" textAnchor="middle" fill="#F4EFE6" fontSize="12" fontWeight="700" fontFamily="Segoe UI, sans-serif">
            14°C
          </text>
          {/* 3 progress bars */}
          {[
            { y: 46, label: 'CPU', color: '#FFB020', w: 112 },
            { y: 74, label: 'GPU', color: '#7AD3FF', w: 148 },
            { y: 102, label: 'RAM', color: '#5EE3A8', w: 94 },
          ].map((b) => (
            <g key={b.label}>
              <text x="20" y={b.y - 4} fill="#94A3B8" fontSize="7.5" fontWeight="700" fontFamily="Segoe UI, sans-serif">
                {b.label}
              </text>
              <rect x="20" y={b.y} width="200" height="11" rx="5.5" fill="rgba(255,255,255,0.12)" />
              <rect x="20" y={b.y} width={b.w} height="11" rx="5.5" fill={b.color} />
            </g>
          ))}
          <text x="62" y="144" textAnchor="middle" fill="#FFB020" fontSize="12" fontWeight="700" fontFamily="Segoe UI, sans-serif">
            58°C
          </text>
          <text x="178" y="144" textAnchor="middle" fill="#7AD3FF" fontSize="12" fontWeight="700" fontFamily="Segoe UI, sans-serif">
            52°C
          </text>
        </g>
      )}

      {preset.id === 'quad-grid' && (
        <g>
          <MiniArc cx={56} cy={44} r={26} color="#FFB020" pct={0.58} value="58°C" sub="CPU" backdrop />
          <MiniArc cx={184} cy={44} r={26} color="#7AD3FF" pct={0.52} value="52°C" sub="GPU" backdrop />
          <text x="120" y="84" textAnchor="middle" fill="#F8FAFC" fontSize="13.5" fontWeight="700" fontFamily="Segoe UI, sans-serif">
            19:15
          </text>
          <MiniArc cx={56} cy={118} r={26} color="#FF8C42" pct={0.34} value="34%" sub="CPU" backdrop />
          <MiniArc cx={184} cy={118} r={26} color="#B794FF" pct={0.72} value="72%" sub="GPU" backdrop />
        </g>
      )}

      {preset.id === 'live-graphs' && (
        <g>
          <text x="48" y="30" textAnchor="middle" fill="#FFB020" fontSize="13" fontWeight="700" fontFamily="Segoe UI, sans-serif">
            58°C
          </text>
          <text x="120" y="30" textAnchor="middle" fill="#F8FAFC" fontSize="16" fontWeight="700" fontFamily="Segoe UI, sans-serif">
            19:15
          </text>
          <text x="192" y="30" textAnchor="middle" fill="#7AD3FF" fontSize="13" fontWeight="700" fontFamily="Segoe UI, sans-serif">
            52°C
          </text>
          <rect x="10" y="74" width="105" height="72" rx="8" fill="rgba(10,13,20,0.82)" />
          <text x="18" y="88" fill="#FFB020" fontSize="8.5" fontWeight="700" fontFamily="Segoe UI, sans-serif">
            CPU
          </text>
          <polyline
            points="16,136 32,126 50,130 68,112 86,118 106,102"
            fill="none"
            stroke="#FFB020"
            strokeWidth="2.2"
            strokeLinecap="round"
            strokeLinejoin="round"
          />
          <rect x="125" y="74" width="105" height="72" rx="8" fill="rgba(10,13,20,0.82)" />
          <text x="133" y="88" fill="#7AD3FF" fontSize="8.5" fontWeight="700" fontFamily="Segoe UI, sans-serif">
            GPU
          </text>
          <polyline
            points="131,136 148,132 166,122 184,125 202,110 222,114"
            fill="none"
            stroke="#7AD3FF"
            strokeWidth="2.2"
            strokeLinecap="round"
            strokeLinejoin="round"
          />
        </g>
      )}

      {preset.id === 'gif-corners' && (
        <g>
          <rect x="10" y="8" width="56" height="22" rx="6" fill="rgba(10,13,20,0.75)" />
          <text x="38" y="23" textAnchor="middle" fill="#FFB020" fontSize="10.5" fontWeight="700" fontFamily="Segoe UI, sans-serif">
            58°C
          </text>
          <rect x="174" y="8" width="56" height="22" rx="6" fill="rgba(10,13,20,0.75)" />
          <text x="202" y="23" textAnchor="middle" fill="#7AD3FF" fontSize="10.5" fontWeight="700" fontFamily="Segoe UI, sans-serif">
            52°C
          </text>
          <rect x="10" y="130" width="56" height="22" rx="6" fill="rgba(10,13,20,0.75)" />
          <text x="38" y="145" textAnchor="middle" fill="#F8FAFC" fontSize="11" fontWeight="700" fontFamily="Segoe UI, sans-serif">
            19:15
          </text>
          <rect x="168" y="130" width="62" height="22" rx="6" fill="rgba(10,13,20,0.75)" />
          <text x="199" y="145" textAnchor="middle" fill="#F4EFE6" fontSize="10.5" fontWeight="700" fontFamily="Segoe UI, sans-serif">
            ☀ 14°C
          </text>
        </g>
      )}

      {preset.id === 'gif-top' && (
        <g>
          <rect x="10" y="8" width="220" height="26" rx="7" fill="rgba(10,13,20,0.76)" />
          <text x="42" y="25" textAnchor="middle" fill="#FFB020" fontSize="11" fontWeight="700" fontFamily="Segoe UI, sans-serif">
            58°C
          </text>
          <text x="120" y="26" textAnchor="middle" fill="#F8FAFC" fontSize="13.5" fontWeight="700" fontFamily="Segoe UI, sans-serif">
            19:15
          </text>
          <text x="198" y="25" textAnchor="middle" fill="#7AD3FF" fontSize="11" fontWeight="700" fontFamily="Segoe UI, sans-serif">
            52°C
          </text>
        </g>
      )}

      {preset.id === 'gif-bottom' && (
        <g>
          <MiniArc cx={34} cy={130} r={19} color="#FFB020" pct={0.58} value="58°C" sub="CPU" backdrop />
          <MiniArc cx={91} cy={130} r={19} color="#FF8C42" pct={0.34} value="34%" sub="CPU" backdrop />
          <MiniArc cx={149} cy={130} r={19} color="#7AD3FF" pct={0.52} value="52°C" sub="GPU" backdrop />
          <MiniArc cx={206} cy={130} r={19} color="#B794FF" pct={0.72} value="72%" sub="GPU" backdrop />
        </g>
      )}

      {preset.id === 'gif-sidebar' && (
        <g>
          <rect x="8" y="8" width="66" height="144" rx="8" fill="rgba(10,13,20,0.78)" />
          <text x="41" y="30" textAnchor="middle" fill="#F8FAFC" fontSize="12" fontWeight="700" fontFamily="Segoe UI, sans-serif">
            19:15
          </text>
          <text x="41" y="66" textAnchor="middle" fill="#FFB020" fontSize="11" fontWeight="700" fontFamily="Segoe UI, sans-serif">
            58°C
          </text>
          <text x="41" y="102" textAnchor="middle" fill="#7AD3FF" fontSize="11" fontWeight="700" fontFamily="Segoe UI, sans-serif">
            52°C
          </text>
          <text x="41" y="138" textAnchor="middle" fill="#5EE3A8" fontSize="11" fontWeight="700" fontFamily="Segoe UI, sans-serif">
            44%
          </text>
        </g>
      )}

      {preset.id === 'analog-classic' && (
        <g>
          <circle cx="120" cy="68" r="44" fill="none" stroke="rgba(255,255,255,0.22)" strokeWidth="2" />
          <line x1="120" y1="68" x2="120" y2="42" stroke="#F8FAFC" strokeWidth="3" strokeLinecap="round" />
          <line x1="120" y1="68" x2="144" y2="68" stroke="#F8FAFC" strokeWidth="2.2" strokeLinecap="round" />
          <line x1="120" y1="68" x2="104" y2="92" stroke="#7AD3FF" strokeWidth="1.5" strokeLinecap="round" />
          <circle cx="120" cy="68" r="3" fill="#7AD3FF" />
          <text x="52" y="144" textAnchor="middle" fill="#FFB020" fontSize="11" fontWeight="700" fontFamily="Segoe UI, sans-serif">
            CPU 58°C
          </text>
          <text x="188" y="144" textAnchor="middle" fill="#7AD3FF" fontSize="11" fontWeight="700" fontFamily="Segoe UI, sans-serif">
            GPU 52°C
          </text>
        </g>
      )}

      {preset.id === 'media-weather' && (
        <g>
          <text x="64" y="28" textAnchor="middle" fill="#F8FAFC" fontSize="16" fontWeight="700" fontFamily="Segoe UI, sans-serif">
            19:15
          </text>
          <circle cx="154" cy="22" r="5" fill="#FFD166" />
          <text x="182" y="27" textAnchor="middle" fill="#F4EFE6" fontSize="13" fontWeight="700" fontFamily="Segoe UI, sans-serif">
            14°C
          </text>
          <rect x="20" y="54" width="200" height="54" rx="9" fill="rgba(10,13,20,0.82)" />
          <rect x="28" y="62" width="38" height="38" rx="6" fill="#3B82F6" opacity="0.6" />
          <text x="76" y="76" fill="#F8FAFC" fontSize="9.5" fontWeight="700" fontFamily="Segoe UI, sans-serif">
            Now Playing
          </text>
          <text x="76" y="88" fill="#94A3B8" fontSize="7.5" fontFamily="Segoe UI, sans-serif">
            Artist · Track
          </text>
          <rect x="76" y="94" width="132" height="3" rx="1.5" fill="rgba(255,255,255,0.2)" />
          <rect x="76" y="94" width="68" height="3" rx="1.5" fill="#5EE3A8" />
          <text x="58" y="144" textAnchor="middle" fill="#FFB020" fontSize="11" fontWeight="700" fontFamily="Segoe UI, sans-serif">
            CPU 58°C
          </text>
          <text x="182" y="144" textAnchor="middle" fill="#7AD3FF" fontSize="11" fontWeight="700" fontFamily="Segoe UI, sans-serif">
            GPU 52°C
          </text>
        </g>
      )}

      {preset.id === 'ai-studio' && (
        <g>
          <MiniArc cx={68} cy={58} r={34} color="#5EE3A8" pct={0.84} value="84%" sub="ChatGPT" />
          <MiniArc cx={172} cy={58} r={34} color="#7AD3FF" pct={0.68} value="68%" sub="AGY" />
          <rect x="12" y="124" width="216" height="26" rx="7" fill="rgba(10,13,20,0.78)" />
          <text x="44" y="141" textAnchor="middle" fill="#FFB020" fontSize="11" fontWeight="700" fontFamily="Segoe UI, sans-serif">
            58°C
          </text>
          <text x="120" y="141" textAnchor="middle" fill="#F8FAFC" fontSize="12" fontWeight="700" fontFamily="Segoe UI, sans-serif">
            19:15
          </text>
          <text x="196" y="141" textAnchor="middle" fill="#7AD3FF" fontSize="11" fontWeight="700" fontFamily="Segoe UI, sans-serif">
            52°C
          </text>
        </g>
      )}
    </svg>
  );
}

export function PresetPickerModal({ onPick, onClose }: PresetPickerModalProps) {
  const { t } = useLocale();
  const [filter, setFilter] = useState<'all' | PresetCategory>('all');

  const visiblePresets =
    filter === 'all' ? THEME_PRESETS : THEME_PRESETS.filter((p) => p.category === filter);

  return (
    <div className="modal-backdrop" role="presentation" onClick={onClose}>
      <div
        className="modal preset-modal"
        role="dialog"
        aria-modal="true"
        aria-labelledby="preset-modal-title"
        onClick={(e) => e.stopPropagation()}
      >
        <div className="modal-header">
          <h2 id="preset-modal-title">{t("Создать тему — выберите готовую компоновку")}</h2>
          <button type="button" className="btn" onClick={onClose}>
            {t("Закрыть")}
          </button>
        </div>

        <div className="segmented" style={{ alignSelf: 'flex-start' }}>
          {(
            [
              ['all', `${t("Все")} (${THEME_PRESETS.length})`],
              ['dashboard', t("Дашборды")],
              ['gif', t("Под GIF / Видео")],
              ['lifestyle', t("Часы, Медиа и AI")],
            ] as const
          ).map(([id, label]) => (
            <button
              key={id}
              type="button"
              className={`btn ${filter === id ? 'active' : ''}`}
              onClick={() => setFilter(id)}
            >
              {label}
            </button>
          ))}
        </div>

        <div className="preset-scroll">
          <div className="preset-grid">
            {visiblePresets.map((preset) => (
              <button
                key={preset.id}
                type="button"
                className="preset-card"
                onClick={() => onPick(preset.id)}
              >
                <PresetMiniScreen preset={preset} />
                <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', gap: 6 }}>
                  <span className="preset-title">{t(preset.title)}</span>
                  <span className="layer-val" style={{ fontSize: 10.5 }}>
                    {t(preset.tag)}
                  </span>
                </div>
                <span className="preset-sub">{t(preset.subtitle)}</span>
              </button>
            ))}
          </div>
        </div>

        <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center' }}>
          <button type="button" className="btn" onClick={() => onPick('empty')}>
            {t("Пустая тема (только часы)")}
          </button>
          <button type="button" className="btn" onClick={onClose}>
            {t("Отмена")}
          </button>
        </div>
      </div>
    </div>
  );
}
