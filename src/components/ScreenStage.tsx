import { InstrumentGraphic } from './InstrumentGraphic';
import { useLocale } from "../lib/i18n";
import { isTauriRuntime } from "../lib/ipc";
import { overlapArea, clampBoundsToScreen, getLayerBounds, getLayerContentBounds, getUnrotatedLayerBounds, layerRotateTransform, fitLayer, ringFontSize, weeklyHorseshoe } from '../lib/layerBounds';
import { useId, useLayoutEffect, useRef, useState } from 'react';
import {
  Activity,
  Scan,
  BatteryMedium,
  ChevronLeft,
  ChevronRight,
  Clock,
  CloudSun,
  Image as ImageIcon,
  Music,
  Pause,
  Play,
  RotateCcw,
  Gauge,
  LayoutGrid,
  LoaderCircle,
  Lock,
  Type,
} from 'lucide-react';
import {
  BACKGROUND_LAYER_ID,
  CLOCK_SENSOR_ID,
  type DisplayStatus,
  type Layer,
  type LayerBoxes,
  type MediaTransform,
  type SensorSnapshot,
  type Theme,
} from '../types';

interface ScreenStageProps {
  theme: Theme;
  status: DisplayStatus;
  sensors: SensorSnapshot;
  previewBase64: string | null;
  boxes: LayerBoxes;
  hiddenQuotaIds: string[];
  onDraggingLayer: (dragging: boolean) => void;
  frameIndex: number;
  totalFrames: number;
  selectedLayerId: string | null;
  onSelectLayer: (id: string) => void;
  onUpdateLayer: (updated: Layer) => void;
  onUpdateBackgroundTransform: (next: MediaTransform) => void;
  onTogglePause: () => void;
  onStepFrame: (delta: number) => void;
  onAddSensor: () => void;
  onAddLayer: (kind: 'text' | 'music' | 'clock' | 'sparkline' | 'audio_visualizer' | 'analog_clock' | 'battery' | 'weather') => void;
  onAddAiQuotaLayer: (service: 'chatgpt' | 'antigravity' | 'claude') => void;
  onAutoLayout?: () => void;
  onUndoAutoLayout?: () => void;
  aiLayoutBusy?: boolean;
  aiLayoutStatus?: string | null;
  saveState: 'saving' | 'saved' | 'failed';
  onRetrySave: () => void;
}

type DragSession =
  | {
      target: 'layer';
      mode: 'move' | 'resize';
      layerId: string;
      startClientX: number;
      startClientY: number;
      origin: Layer;
      originBounds: ReturnType<typeof getLayerBounds>;
    }
  | {
      target: 'background';
      mode: 'move' | 'resize';
      startClientX: number;
      startClientY: number;
      origin: MediaTransform;
    };

const SNAP_THRESHOLD = 3;

type BackdropPlate = ReturnType<typeof getLayerBounds> & { layer: Layer; radius: number };

function platesOverlap(a: BackdropPlate, b: BackdropPlate) {
  const horizontal = Math.min(a.left + a.width - b.left, b.left + b.width - a.left);
  const vertical = Math.min(a.top + a.height - b.top, b.top + b.height - a.top);
  if (horizontal <= 0 || vertical <= 0) return false;
  if (a.layer.rotation || b.layer.rotation) return true;
  const inset = a.radius + b.radius;
  return Math.hypot(Math.max(0, inset - horizontal), Math.max(0, inset - vertical)) < inset;
}

function groupWidgetBackdrops(layers: Layer[]) {
  const plates = layers.filter(layer => layer.backdrop && (layer.backdrop_opacity ?? 65) > 0).map(layer => {
    const bounds = getLayerBounds(layer);
    return { ...bounds, layer, radius: Math.min(bounds.width / 2, bounds.height / 2, 19, Math.max(7, bounds.height * 0.22)) };
  });
  const result = new Map<string, React.ReactNode>();
  const visited = new Set<number>();
  for (let start = 0; start < plates.length; start++) {
    if (visited.has(start)) continue;
    const pending = [start];
    const members: BackdropPlate[] = [];
    const initial = plates[start];
    let { left, top: upper } = initial;
    let right = left + initial.width;
    let lower = upper + initial.height;
    visited.add(start);
    let top = start;
    while (pending.length) {
      const current = pending.pop()!;
      top = Math.max(top, current);
      const plate = plates[current];
      members.push(plate);
      left = Math.min(left, plate.left);
      upper = Math.min(upper, plate.top);
      right = Math.max(right, plate.left + plate.width);
      lower = Math.max(lower, plate.top + plate.height);
      for (let next = 0; next < plates.length; next++) {
        if (!visited.has(next) && platesOverlap(plates[current], plates[next])) {
          visited.add(next);
          pending.push(next);
        }
      }
    }
    const { layer } = plates[top];
    if (members.some(plate => plate.layer.rotation)) {
      result.set(plates[start].layer.id, <g opacity={(layer.backdrop_opacity ?? 65) / 100}
        fill={layer.backdrop_color ?? '#0D0F14'}>
        {members.map(plate => {
          const b = getUnrotatedLayerBounds(plate.layer);
          const radius = Math.min(b.width / 2, b.height / 2, 19, Math.max(7, b.height * 0.22));
          return <rect key={plate.layer.id} x={b.left} y={b.top} width={b.width} height={b.height}
            rx={radius} transform={layerRotateTransform(plate.layer)} />;
        })}
      </g>);
      continue;
    }
    const mergedWidth = right - left;
    const mergedHeight = lower - upper;
    const radius = Math.min(mergedWidth / 2, mergedHeight / 2, 19, Math.max(7, mergedHeight * 0.22));
    result.set(plates[start].layer.id, <rect x={left} y={upper} width={mergedWidth} height={mergedHeight} rx={radius}
      fill={layer.backdrop_color ?? '#0D0F14'} fillOpacity={(layer.backdrop_opacity ?? 65) / 100} />);
  }
  return result;
}

export function ScreenStage({
  theme: savedTheme,
  status,
  sensors,
  previewBase64,
  boxes,
  hiddenQuotaIds,
  onDraggingLayer,
  frameIndex,
  totalFrames,
  selectedLayerId,
  onSelectLayer,
  onUpdateLayer,
  onUpdateBackgroundTransform,
  onTogglePause,
  onStepFrame,
  onAddSensor,
  onAddLayer,
  onAddAiQuotaLayer,
  onAutoLayout,
  onUndoAutoLayout,
  aiLayoutBusy,
  aiLayoutStatus,
  saveState,
  onRetrySave,
}: ScreenStageProps) {
  const { t } = useLocale();
  const surfaceId = useId();
  const [cleanPreview, setCleanPreview] = useState(false);
  const visible = savedTheme.layers.filter(layer => !layer.hidden);
  const theme = {
    ...savedTheme,
    layers: previewBase64 ? visible : visible.map(layer => fitLayer(layer, status.width, status.height)),
  };
  const layoutLocked = theme.layers.every(layer => layer.locked);
  const isInactive = (layer: Layer) => layer.kind === 'music' ? !sensors.music
    : 'sensor_id' in layer && (layer.sensor_id.startsWith('ai.') || layer.sensor_id.startsWith('battery.')) &&
      !sensors.readings.some(reading => reading.id === layer.sensor_id);
  const quotaLayers = theme.layers.filter(layer => 'sensor_id' in layer && layer.sensor_id.startsWith('ai.'));
  const widgetBackdrops = previewBase64 ? null : groupWidgetBackdrops(theme.layers.filter(layer => !isInactive(layer)));
  const boundsOf = (layer: Layer) => (!isInactive(layer) && boxes[layer.id]) ||
    getLayerBounds(fitLayer(layer, status.width, status.height));
  const viewportRef = useRef<HTMLDivElement | null>(null);
  const [drag, setDrag] = useState<DragSession | null>(null);
  const [liveBgDrag, setLiveBgDrag] = useState<{ dx: number; dy: number; scale: number } | null>(
    null,
  );
  const [guideX, setGuideX] = useState<number | null>(null);
  const [guideY, setGuideY] = useState<number | null>(null);

  const bgTransform: MediaTransform = theme.background_transform ?? {
    offset_x: 0,
    offset_y: 0,
    scale: 1,
  };

  const [aiMenuOpen, setAiMenuOpen] = useState(false);
  const aiButton = useRef<HTMLButtonElement>(null);
  const centerRef = useRef<HTMLDivElement>(null);
  const [available, setAvailable] = useState({ width: 500, height: 500 });
  const hasControls = totalFrames > 1;
  useLayoutEffect(() => {
    const center = centerRef.current;
    if (!center) return;
    const tools = Array.from(center.children).filter(el => !el.classList.contains('screen-frame'));
    const measure = () => {
      const gap = parseFloat(getComputedStyle(center).rowGap) || 0;
      const used = tools.reduce((sum, el) => sum + el.getBoundingClientRect().height + gap, 0);
      // The bezel adds 10 px of padding and a 1 px border per side.
      const width = Math.max(1, center.clientWidth - 22);
      const height = Math.max(1, Math.floor(center.clientHeight - used - 22));
      setAvailable(old => old.width === width && old.height === height ? old : { width, height });
    };
    const observer = new ResizeObserver(measure);
    observer.observe(center);
    tools.forEach(el => observer.observe(el));
    measure();
    return () => observer.disconnect();
  }, [hasControls, onAutoLayout !== undefined]);

  const aspect = Math.max(1, status.width) / Math.max(1, status.height);
  const viewW = Math.min(680, available.width, Math.min(680, available.height) * aspect);
  const viewH = viewW / aspect;

  const toLogicalDelta = (dxPx: number, dyPx: number): [number, number] => {
    const rect = viewportRef.current?.getBoundingClientRect();
    if (!rect || rect.width <= 0 || rect.height <= 0) return [dxPx, dyPx];
    return [(dxPx * status.width) / rect.width, (dyPx * status.height) / rect.height];
  };

  const startLayerDrag = (
    e: React.PointerEvent,
    mode: 'move' | 'resize',
    layer: Layer,
  ) => {
    e.stopPropagation();
    e.preventDefault();
    onSelectLayer(layer.id);
    if (layer.locked) return;
    (e.currentTarget as Element).setPointerCapture(e.pointerId);
    onDraggingLayer(true);
    const box = !isInactive(layer) && boxes[layer.id];
    setDrag({
      target: 'layer',
      mode,
      layerId: layer.id,
      startClientX: e.clientX,
      startClientY: e.clientY,
      origin: box ? { ...layer, x: box.x, y: box.y } : fitLayer(layer, status.width, status.height),
      originBounds: boundsOf(layer),
    });
  };

  const startBackgroundDrag = (e: React.PointerEvent, mode: 'move' | 'resize') => {
    e.stopPropagation();
    e.preventDefault();
    onSelectLayer(BACKGROUND_LAYER_ID);
    if (theme.background.kind === 'solid') return;
    (e.currentTarget as Element).setPointerCapture(e.pointerId);
    setDrag({
      target: 'background',
      mode,
      startClientX: e.clientX,
      startClientY: e.clientY,
      origin: { ...bgTransform },
    });
  };

  const handlePointerMove = (e: React.PointerEvent) => {
    if (!drag) return;
    const [dx, dy] = toLogicalDelta(
      e.clientX - drag.startClientX,
      e.clientY - drag.startClientY,
    );

    const centerX = Math.round(status.width / 2);
    const centerY = Math.round(status.height / 2);

    if (drag.target === 'background') {
      const orig = drag.origin;
      if (drag.mode === 'move') {
        let nextOx = Math.round(orig.offset_x + dx);
        let nextOy = Math.round(orig.offset_y + dy);

        // Dynamic centering snap to canvas center (offset 0, 0)
        if (Math.abs(nextOx) <= SNAP_THRESHOLD) {
          nextOx = 0;
          setGuideX(centerX);
        } else {
          setGuideX(null);
        }
        if (Math.abs(nextOy) <= SNAP_THRESHOLD) {
          nextOy = 0;
          setGuideY(centerY);
        } else {
          setGuideY(null);
        }

        onUpdateBackgroundTransform({
          ...orig,
          offset_x: nextOx,
          offset_y: nextOy,
        });
        const rect = viewportRef.current?.getBoundingClientRect();
        if (rect && rect.width > 0 && rect.height > 0) {
          setLiveBgDrag({
            dx: ((nextOx - orig.offset_x) * rect.width) / status.width,
            dy: ((nextOy - orig.offset_y) * rect.height) / status.height,
            scale: 1,
          });
        }
      } else {
        const delta = Math.abs(dx) > Math.abs(dy) ? dx : dy;
        const scaleDelta = delta / Math.max(120, status.width * 0.5);
        const nextScale = Math.round(Math.max(0.2, Math.min(3.0, orig.scale + scaleDelta)) * 100) / 100;
        onUpdateBackgroundTransform({
          ...orig,
          scale: nextScale,
        });
        setLiveBgDrag({
          dx: 0,
          dy: 0,
          scale: nextScale / Math.max(0.1, orig.scale),
        });
      }
      return;
    }

    const orig = drag.origin;
    if (drag.mode === 'move') {
      let nextX = Math.round(orig.x + dx);
      let nextY = Math.round(orig.y + dy);

      // Collect dynamic snap targets: canvas center + other layers' centers
      const snapTargetsX = [centerX];
      const snapTargetsY = [centerY];
      for (const other of theme.layers) {
        if (other.id === orig.id) continue;
        if (previewBase64 && !boxes[other.id]) continue;
        const ob = boundsOf(other);
        snapTargetsX.push(Math.round(ob.left + ob.width / 2));
        snapTargetsY.push(Math.round(ob.top + ob.height / 2));
      }

      const isTopLeft =
        orig.kind === 'bar_gauge' ||
        orig.kind === 'sparkline' ||
        (orig.kind === 'audio_visualizer' && orig.style !== 'ring');
      const refX = isTopLeft ? nextX + orig.width / 2 : nextX;
      const refY = isTopLeft ? nextY + orig.height / 2 : nextY;

      let matchedX: number | null = null;
      for (const tx of snapTargetsX) {
        if (Math.abs(refX - tx) <= SNAP_THRESHOLD) {
          nextX = isTopLeft ? Math.round(tx - orig.width / 2) : tx;
          matchedX = tx;
          break;
        }
      }

      let matchedY: number | null = null;
      for (const ty of snapTargetsY) {
        if (Math.abs(refY - ty) <= SNAP_THRESHOLD) {
          nextY = isTopLeft ? Math.round(ty - orig.height / 2) : ty;
          matchedY = ty;
          break;
        }
      }

      const bounds = drag.originBounds;
      const { left, top } = clampBoundsToScreen({
        ...bounds,
        left: bounds.left + nextX - orig.x,
        top: bounds.top + nextY - orig.y,
      }, status.width, status.height);
      const x = orig.x + left - bounds.left;
      const y = orig.y + top - bounds.top;
      setGuideX(Math.abs(x - nextX) < 0.01 ? matchedX : null);
      setGuideY(Math.abs(y - nextY) < 0.01 ? matchedY : null);
      onUpdateLayer({ ...orig, x, y });
      return;
    }

    // Resize mode for foreground layers
    const delta = Math.abs(dx) > Math.abs(dy) ? dx : dy;
    switch (orig.kind) {
      case 'sensor_value': {
        const font_size = Math.round(Math.max(14, Math.min(140, orig.font_size + delta * 0.55)));
        const quota_radius = orig.quota_radius == null ? orig.quota_radius
          : Math.min(160, Math.max(24, orig.quota_radius * font_size / Math.max(orig.font_size, 1)));
        onUpdateLayer({ ...orig, font_size, quota_radius });
        break;
      }
      case 'text': {
        const nextSize = Math.round(Math.max(14, Math.min(140, orig.font_size + delta * 0.55)));
        onUpdateLayer({ ...orig, font_size: nextSize });
        break;
      }
      case 'ring_gauge': {
        if (orig.instrument) {
          const i = orig.instrument;
          const scale = Math.min(status.width/i.width, status.height/i.height,
            Math.max(32/i.width, 24/i.height, 1 + delta / Math.max(i.width,i.height)));
          onUpdateLayer({ ...orig, instrument: { ...i, width:i.width*scale, height:i.height*scale,
            stroke:i.stroke*scale, text_size:i.text_size*scale } });
          break;
        }
        const nextRadius = Math.round(Math.max(20, Math.min(240, orig.radius + delta * 0.65)));
        onUpdateLayer({ ...orig, radius: nextRadius });
        break;
      }
      case 'music': {
        const width = Math.round(Math.max(72, Math.min(status.width, orig.width + dx * 1.5)));
        onUpdateLayer({ ...orig, width });
        break;
      }
      case 'bar_gauge': {
        const nextW = Math.round(Math.max(30, Math.min(status.width, orig.width + dx)));
        const nextH = Math.round(Math.max(6, Math.min(80, orig.height + dy)));
        onUpdateLayer({ ...orig, width: nextW, height: nextH });
        break;
      }
      case 'sparkline':
      case 'audio_visualizer': {
        const nextW = Math.round(Math.max(60, Math.min(status.width, orig.width + dx)));
        const nextH = Math.round(Math.max(32, Math.min(status.height, orig.height + dy)));
        onUpdateLayer({ ...orig, width: nextW, height: nextH });
        break;
      }
      case 'analog_clock': {
        const nextRadius = Math.round(Math.max(24, Math.min(220, orig.radius + delta * 0.65)));
        onUpdateLayer({ ...orig, radius: nextRadius });
        break;
      }
    }
  };

  const endDrag = () => {
    onDraggingLayer(false);
    setDrag(null);
    setLiveBgDrag(null);
    setGuideX(null);
    setGuideY(null);
  };

  const selectedLayer = theme.layers.find((l) => l.id === selectedLayerId) ?? null;
  const isBgSelected = selectedLayerId === BACKGROUND_LAYER_ID;
  const canTransformBackground = isBgSelected && theme.background.kind !== 'solid';

  const handleWheelZoom = (e: React.WheelEvent) => {
    if (!canTransformBackground) return;
    e.preventDefault();
    const step = e.deltaY < 0 ? 0.08 : -0.08;
    const nextScale = Math.round(Math.max(0.2, Math.min(3.0, bgTransform.scale + step)) * 100) / 100;
    onUpdateBackgroundTransform({
      ...bgTransform,
      scale: nextScale,
    });
  };

  const renderDemoLayer = (layer: Layer) => {
    if (layer.kind === 'music') {
      const music = sensors.music;
      if (!music) return null;
      const { left, top, width, height } = getLayerContentBounds(layer);
      const textX = left + height + 2;
      const trackWidth = Math.max(1, width - height - 10);
      const position = music.duration ? Math.min(music.position, music.duration) : music.position;
      const progress = music.duration ? position / music.duration : 0;
      const mmss = (seconds: number) => `${Math.floor(seconds / 60)}:${String(Math.floor(seconds % 60)).padStart(2, '0')}`;
      return (
        <g key={layer.id}>
          <rect x={left + 6} y={top + 6} width={height - 12} height={height - 12} rx={6} fill="#35425A" />
          <text x={left + height / 2} y={top + height * 0.62} fontSize={height * 0.52} textAnchor="middle" fill="#FFFFFF">♫</text>
          <text x={textX} y={top + height * 0.3} fontSize={layer.font_size} fill={layer.color}>{music.title}</text>
          {music.duration && (
            <g fontSize={layer.font_size * 0.68} fill="#D1D8E5">
              <text x={textX} y={top + height * 0.55}>{mmss(position)}</text>
              <text x={textX + trackWidth} y={top + height * 0.55} textAnchor="end">{mmss(music.duration)}</text>
            </g>
          )}
          <rect x={textX} y={top + height * 0.67} width={trackWidth} height={3} rx={1.5} fill="#FFFFFF40" />
          <rect x={textX} y={top + height * 0.67} width={trackWidth * progress} height={3} rx={1.5} fill="#74E2BD" />
        </g>
      );
    }
    if (layer.kind === 'ring_gauge') {
      const reading = sensors.readings.find((s) => s.id === layer.sensor_id);
      const r = reading?.value ?? 50;
      const alert = reading && reading.category !== 'ai'
        && (reading.unit === '%' || reading.unit === '°C') && reading.value > 90;
      const progressColor = alert ? '#FF4D58' : layer.color;
      const caption = layer.label?.trim();
      const valueText = !reading ? '—' : !layer.sensor_id.startsWith('battery.') && reading.display_text
        ? reading.display_text : reading.value.toFixed(reading.unit === 'GB' ? 1 : 0) + reading.unit;
      const inner = layer.radius - layer.thickness / 2;
      const size = ringFontSize(layer);
      const pct = Math.min(
        1,
        Math.max(0, (r - layer.min_value) / Math.max(1, layer.max_value - layer.min_value)),
      );
      if (layer.instrument) {
        const i = layer.instrument;
        const second = sensors.readings.find(s=>s.id===i.second_id);
        return <g transform={'translate('+layer.x+' '+layer.y+')'}>
          <InstrumentGraphic instrument={i} progress={reading ? pct : 0} color={progressColor} track={layer.track_color}
            value={layer.show_percent===false && i.shape!=='led' ? '' : valueText}
            second={second ? Math.round(second.value)+second.unit : '—'}
            secondary={Math.min(1,Math.max(0,(second?.value??0)/Math.max(1,i.second_max)))}
            samples={sensors.history?.[layer.sensor_id]?.map(v=>Math.max(0,Math.min(1,(v-layer.min_value)/Math.max(1,layer.max_value-layer.min_value))))}
            label={caption || (i.shape==='card'?layer.sensor_id:'')} />
        </g>;
      }
      const sweep = layer.style === 'horseshoe' ? 100 * 250 / 360 : layer.style === 'semi' ? 50 : 100;
      const start = layer.style === 'horseshoe' ? 145 : layer.style === 'semi' ? 180 : -90;
      const transform = `rotate(${start} ${layer.x} ${layer.y})`;
      return (
        <g key={layer.id}>
          <circle
            cx={layer.x}
            cy={layer.y}
            r={layer.radius}
            fill="none"
            stroke={layer.track_color}
            strokeWidth={layer.thickness}
            strokeLinecap="round"
            pathLength={100}
            strokeDasharray={`${sweep} 100`}
            transform={transform}
          />
          <circle
            cx={layer.x}
            cy={layer.y}
            r={layer.radius}
            fill="none"
            stroke={progressColor}
            strokeWidth={layer.thickness}
            pathLength={100}
            strokeDasharray={`${sweep * pct} 100`}
            strokeLinecap="round"
            transform={transform}
          />
          {layer.show_percent !== false && (
            <>
              {caption && <text x={layer.x} y={layer.y - size * 0.68} textAnchor="middle"
                dominantBaseline="central" fill="#E4EBFA" fontFamily={layer.font_family?.replaceAll("_", " ")} fontWeight={layer.font_weight ?? 600}
                fontSize={Math.min(24, Math.max(8, inner * 0.33), inner * 2.7 / caption.length)}>
                {caption}
              </text>}
              <text x={layer.x} y={layer.y} textAnchor="middle" dominantBaseline="central"
                fill={layer.color} fontFamily={layer.font_family?.replaceAll("_", " ")} fontWeight={layer.font_weight ?? 700} fontSize={Math.min(size, inner * 2.8 / Math.max(1, valueText.length))}>
                {valueText}
              </text>
            </>
          )}
        </g>
      );
    }
    if (layer.kind === 'bar_gauge') {
      const r = sensors.readings.find((s) => s.id === layer.sensor_id)?.value ?? 50;
      const pct = Math.min(
        1,
        Math.max(0, (r - layer.min_value) / Math.max(1, layer.max_value - layer.min_value)),
      );
      return (
        <g key={layer.id}>
          {layer.label && <text x={layer.x + layer.width / 2} y={layer.y - 10}
            fontSize={Math.min(12, layer.width / Math.max(1, layer.label.length))}
            fill="#E4EBFA" textAnchor="middle" dominantBaseline="central">{layer.label}</text>}
          <rect
            x={layer.x}
            y={layer.y}
            width={layer.width}
            height={layer.height}
            rx={layer.height / 2}
            fill={layer.track_color}
          />
          <rect
            x={layer.x}
            y={layer.y}
            width={layer.width * pct}
            height={layer.height}
            rx={layer.height / 2}
            fill={layer.color}
          />
          {!!layer.effects?.depth && <rect x={layer.x} y={layer.y} width={layer.width} height={layer.height}
            rx={layer.height / 2} opacity={layer.effects.depth / 100} fill={'url(#' + surfaceId + ')'} />}
        </g>
      );
    }
    if (layer.kind === 'sensor_value') {
      const r = sensors.readings.find((s) => s.id === layer.sensor_id);
      if (layer.sensor_id === CLOCK_SENSOR_ID) {
        const time = r?.display_text ?? '--';
        const digits = layer.clock_show_seconds === false ? time.slice(0, 5) : time;
        return (
          <g textAnchor="middle" dominantBaseline="central">
            <text x={layer.x} y={layer.y} fill={layer.color} fontSize={layer.font_size}
              fontFamily="Consolas, monospace" fontWeight={layer.font_weight ?? 700}>
              {digits.split(/(:)/).map((part, index) => (
                <tspan key={index} className={part === ':' ? 'clock-colon' : undefined}>{part}</tspan>
              ))}
            </text>
            {layer.label && <text x={layer.x} y={layer.y - layer.font_size * 0.62}
              fill={layer.label_color} fontSize={Math.max(11, layer.font_size * 0.34)}>{layer.label}</text>}
          </g>
        );
      }
      const txt = r?.display_text ?? (r
        ? `${r.value.toFixed(layer.decimals)}${layer.show_unit ? r.unit : ''}`
        : '--');
      const ai = layer.sensor_id.startsWith('ai.');
      const shape = ai ? layer.quota_shape ?? 'card' : 'text';
      const value = sensors.readings.find(s => s.id === layer.sensor_id.replace('reset', 'pct'))?.value ?? 0;
      const fraction = Math.max(0, Math.min(1, value / 100));
      const { left, top, width, height } = getLayerContentBounds(layer);
      const radius = layer.quota_radius == null ? width * 0.45 : Math.max(24, Math.min(160, layer.quota_radius));
      const dialFont = layer.quota_radius == null ? layer.font_size : Math.min(layer.font_size, radius / 1.75);
      const dial = shape === 'ring' || shape === 'horseshoe';
      const sweep = shape === 'horseshoe' ? 100 * 250 / 360 : 100;
      if (shape === 'horseshoe') {
        const weeklyId = layer.sensor_id.replace(/(?:short|\.pct|\.reset)$/, (m) =>
          m === 'short' ? 'weekly' : '.weekly',
        );
        const weeklyReading =
          weeklyId !== layer.sensor_id
            ? sensors.readings.find(s => s.id === weeklyId && s.unit === '%')
            : undefined;
        const weekly = Math.max(0, Math.min(1, (weeklyReading?.value ?? 0) / 100));
        const automaticStroke = Math.max(3, layer.font_size * 0.16);
        const outerStroke = layer.quota_outer_stroke ?? automaticStroke;
        const cy = layer.y + (!layer.paired_quota && layer.label ? 8 : 0);
        const inner = weeklyHorseshoe(layer, radius, outerStroke);
        const arcs = layer.paired_quota ? [[cy + inner.y, inner.radius, weekly, inner.stroke]] : [];
        arcs.push([cy, radius, fraction, outerStroke]);
        const captionSize = Math.max(layer.quota_radius == null ? 11 : 8, dialFont * 0.34);
        const timer = txt.split(' · ')[1] ?? (layer.sensor_id.endsWith('reset') ? txt : undefined);
        const showWeeklyPct = layer.show_weekly_percent !== false && weeklyReading != null;
        const mainSize = dialFont * 0.9;
        const weeklySize = Math.max(
          8,
          Math.min(64, layer.weekly_percent_font_size ?? Math.max(8, Math.min(28, dialFont * 0.52))),
        );
        const mainY = showWeeklyPct && layer.show_percent !== false ? cy - mainSize * 0.16 : cy;
        const weeklyY = layer.show_percent !== false ? mainY + mainSize * 0.52 + weeklySize * 0.34 : cy;
        const timerSize = dialFont * 0.52;
        const timerY = showWeeklyPct
          ? Math.max(cy + radius * 0.54, weeklyY + weeklySize * 0.55 + timerSize * 0.48)
          : cy + radius * 0.44;
        return (
          <g key={layer.id} textAnchor="middle" dominantBaseline="central">
            {arcs.map(([center, arcRadius, fill, stroke], index) => (
              <g key={index} transform={`rotate(145 ${layer.x} ${center})`} strokeLinecap="round" fill="none">
                <circle cx={layer.x} cy={center} r={arcRadius} stroke="#ffffff38" strokeWidth={stroke} pathLength={100} strokeDasharray={`${sweep} 100`} />
                {fill > 0 && <circle cx={layer.x} cy={center} r={arcRadius} stroke={layer.color} strokeWidth={stroke} pathLength={100} strokeDasharray={`${fill * sweep} 100`} />}
              </g>
            ))}
            <text x={layer.x} y={cy - radius * 0.48} fill={layer.label_color} fontSize={captionSize}>{layer.label}</text>
            {layer.show_percent !== false && <text x={layer.x} y={mainY}
              fill={layer.color} fontSize={mainSize} fontWeight={layer.font_weight ?? 600}>{Math.round(fraction * 100)}%</text>}
            {showWeeklyPct && <text x={layer.x} y={weeklyY}
              fill={layer.color} fontSize={weeklySize} fontWeight={600}>{Math.round(weekly * 100)}%</text>}
            {layer.show_timer !== false && timer && <text x={layer.x} y={timerY}
              fill={layer.label_color} fontSize={timerSize}>{timer}</text>}
          </g>
        );
      }
      const rotate = `rotate(-90 ${layer.x} ${layer.y+8})`;
      return (
        <g key={layer.id}>
          {dial && <>
            <circle cx={layer.x} cy={layer.y+8} r={radius} fill="none" stroke="#ffffff38" strokeWidth={layer.quota_outer_stroke ?? Math.max(3, layer.font_size * 0.16)} pathLength={100} strokeDasharray={`${sweep} 100`} transform={rotate} strokeLinecap="round" />
            <circle cx={layer.x} cy={layer.y+8} r={radius} fill="none" stroke={layer.color} strokeWidth={layer.quota_outer_stroke ?? Math.max(3, layer.font_size * 0.16)}
              pathLength={100} strokeDasharray={`${fraction * sweep} 100`} transform={rotate} strokeLinecap="round" />
          </>}
          {shape === 'bar' && <>
            <rect x={left+12} y={top+height-13} width={width-24} height={5} rx={2} fill="#ffffff38" />
            <rect x={left+12} y={top+height-13} width={(width-24)*fraction} height={5} rx={2} fill={layer.color} />
          </>}
          <text x={layer.x} y={layer.y} fill={layer.color} fontSize={dial ? dialFont : layer.font_size}
            fontWeight={layer.font_weight ?? 600} textAnchor="middle" dominantBaseline="central">{dial ? (layer.show_percent === false ? '' : Math.round(fraction*100) + '%') : txt}</text>
          {dial && layer.show_timer !== false && txt.includes(' · ') && <text x={layer.x} y={layer.y - layer.font_size * 0.75}
            fill={layer.color} fontSize={dialFont * 0.52} textAnchor="middle">{txt.split(' · ')[1]}</text>}
          <text x={layer.x} y={layer.y + layer.font_size * (ai ? 0.68 : -0.62)} fill={layer.label_color} textAnchor="middle"
            fontSize={Math.max(11, layer.font_size*0.34)}>{layer.label}</text>
        </g>
      );
    }
    if (layer.kind === 'sparkline') {
      return (
        <g key={layer.id}>
          <polyline
            points={`${layer.x + 8},${layer.y + layer.height - 10} ${layer.x + layer.width * 0.35},${layer.y + layer.height * 0.55} ${layer.x + layer.width * 0.7},${layer.y + layer.height * 0.65} ${layer.x + layer.width - 8},${layer.y + layer.height * 0.35}`}
            fill="none"
            stroke={layer.color}
            strokeWidth={2.5}
          />
        </g>
      );
    }
    if (layer.kind === 'audio_visualizer') {
      const bars = Math.max(6, Math.min(16, layer.bars ?? 12));
      const bw = Math.max(3, (layer.width - (bars - 1) * 4) / bars);
      return (
        <g key={layer.id}>
          {Array.from({ length: bars }, (_, i) => {
            const h = layer.height * (0.25 + 0.65 * Math.abs(Math.sin(i * 0.8 + 1)));
            return (
              <rect
                key={i}
                x={layer.x + i * (bw + 4)}
                y={layer.y + layer.height - h}
                width={bw}
                height={h}
                rx={bw / 2}
                fill={layer.color}
              />
            );
          })}
        </g>
      );
    }
    if (layer.kind === 'analog_clock') {
      return (
        <g key={layer.id}>
          <circle cx={layer.x} cy={layer.y} r={layer.radius} fill="none" stroke="#ffffff40" strokeWidth={2} />
          <line x1={layer.x} y1={layer.y} x2={layer.x} y2={layer.y - layer.radius * 0.65} stroke={layer.color} strokeWidth={3} strokeLinecap="round" />
          <line x1={layer.x} y1={layer.y} x2={layer.x + layer.radius * 0.45} y2={layer.y} stroke={layer.color} strokeWidth={3.5} strokeLinecap="round" />
        </g>
      );
    }
    return (
      <g key={layer.id}>
        <text
        x={layer.x}
        y={layer.y}
        fill={layer.color}
        fontSize={layer.font_size}
        textAnchor="middle"
        dominantBaseline="central"
      >
        {layer.content}
        </text>
      </g>
    );
  };

  return (
    <main className="stage">
      <div className="stage-center" ref={centerRef}>
      {onAutoLayout && (
        <div className="stage-top-bar" style={{ width: Math.max(330, viewW + 22) }}>
          {saveState === 'failed' ? (
            <button type="button" className="btn btn-danger" onClick={onRetrySave}>{t("Повторить сохранение")}</button>
          ) : (
            <span role="status" title={aiLayoutStatus ?? (layoutLocked ? t("Добавьте или разблокируйте виджет") : t("Изменения сохраняются автоматически"))}
              className="ai-layout-status">{aiLayoutStatus || (saveState !== 'saved'
                ? t("Сохранение…")
                : layoutLocked ? t("Добавьте или разблокируйте виджет") : t("Сохранено"))}</span>
          )}
          <div style={{ display: 'inline-flex', alignItems: 'center', gap: 6 }}>
            <button type="button" className="btn btn-icon" aria-pressed={cleanPreview}
              title={t("Предпросмотр без рамок")} aria-label={t("Предпросмотр без рамок")}
              onClick={() => setCleanPreview(value => !value)}>
              <Scan size={17} />
            </button>
            {onUndoAutoLayout && (
              <button
                type="button"
                className="btn"
                style={{ height: 28, padding: '0 10px', borderRadius: 999, fontSize: 11.5 }}
                onClick={onUndoAutoLayout}
                disabled={aiLayoutBusy}
                title={t("Вернуть прежнее расположение виджетов")}
              >
                <RotateCcw size={12} />
                {t("Вернуть")}
              </button>
            )}
            <button
              type="button"
              className="btn ai-layout-btn"
              onClick={onAutoLayout}
              disabled={aiLayoutBusy || layoutLocked}
              title={layoutLocked ? t("Добавьте или разблокируйте виджет") : t("Отправить кадр фона в OpenRouter и расставить незакреплённые виджеты")}
            >
              {aiLayoutBusy ? <LoaderCircle size={14} className="spin" /> : <LayoutGrid size={14} />}
              {aiLayoutBusy ? t("Расставляю…") : t("Расставить с ИИ")}
            </button>
          </div>
        </div>
      )}
      <div className="screen-frame">
        <div
          ref={viewportRef}
          className="screen-viewport"
          style={{ width: viewW, height: viewH }}
          onPointerMove={handlePointerMove}
          onPointerUp={endDrag}
          onPointerCancel={endDrag}
          onLostPointerCapture={endDrag}
          onWheel={handleWheelZoom}
        >
          {previewBase64 ? (
            <img
              className="screen-img"
              src={`data:image/jpeg;base64,${previewBase64}`}
              alt={t("Предпросмотр экрана СЖО")}
              draggable={false}
              style={
                liveBgDrag
                  ? {
                      transform: `translate(${liveBgDrag.dx}px, ${liveBgDrag.dy}px) scale(${liveBgDrag.scale})`,
                      willChange: 'transform',
                    }
                  : undefined
              }
            />
          ) : isTauriRuntime() ? (
            <div
              style={{
                width: '100%',
                height: '100%',
                display: 'flex',
                alignItems: 'center',
                justifyContent: 'center',
                background: '#0d0f14',
                color: 'var(--text-3)',
                fontSize: 13,
              }}
            >
              {t("Загрузка экрана…")}
            </div>
          ) : (
            <svg
              viewBox={`0 0 ${status.width} ${status.height}`}
              width="100%"
              height="100%"
              style={{
                display: 'block',
                filter: 'brightness(' + theme.brightness + '%)',
                background:
                  theme.background.kind === 'solid' ? theme.background.color : '#12151C',
              }}
            >
              <defs>
                <linearGradient id={surfaceId} x1="0" x2="0" y1="0" y2="1">
                  <stop stopColor="white" stopOpacity=".22" />
                  <stop offset=".23" stopColor="white" stopOpacity=".68" />
                  <stop offset=".48" stopColor="white" stopOpacity="0" />
                  <stop offset="1" stopColor="black" stopOpacity=".65" />
                </linearGradient>
              </defs>
              {theme.tint && <>
                <defs><linearGradient id="tint" x1="0" x2="0" y1="0" y2="1">
                  <stop stopColor={theme.tint.color} stopOpacity="0" />
                  <stop offset="1" stopColor={theme.tint.color} />
                </linearGradient></defs>
                <rect width="100%" height="100%" fill={theme.tint.gradient ? 'url(#tint)' : theme.tint.color}
                  opacity={theme.tint.opacity / 100} />
              </>}
              {theme.layers.map((layer, index) => {
                if (isInactive(layer)) return null;
                const fx = layer.effects;
                const filterId = surfaceId + '-' + index;
                const raised = layer.kind !== 'bar_gauge' && !!fx?.depth;
                return <g key={layer.id}>
                  {widgetBackdrops?.get(layer.id)}
                  {raised && <defs>
                    <filter id={filterId} x="-35%" y="-70%" width="170%" height="240%" colorInterpolationFilters="sRGB">
                        <feGaussianBlur in="SourceAlpha" stdDeviation="1.3" result="edge" />
                        <feSpecularLighting in="edge" surfaceScale="4" specularConstant={fx.depth/100}
                          specularExponent="12" lightingColor="white" result="light">
                          <feDistantLight azimuth="235" elevation="45" />
                        </feSpecularLighting>
                        <feComposite in="light" in2="SourceAlpha" operator="in" result="highlight" />
                        <feComposite in="highlight" in2="SourceGraphic" operator="over" result="raised" />
                    </filter>
                  </defs>}
                  <g opacity={(layer.opacity ?? 100) / 100} transform={layerRotateTransform(layer)}
                    filter={raised ? 'url(#' + filterId + ')' : undefined}>{renderDemoLayer(layer)}</g>
                </g>;
              })}
            </svg>
          )}

          {/* Unified interactive drag & resize overlay for background + all foreground layers */}
          {!cleanPreview && (previewBase64 || !isTauriRuntime()) && (
          <svg
            viewBox={`0 0 ${status.width} ${status.height}`}
            style={{
              position: 'absolute',
              inset: 0,
              width: '100%',
              height: '100%',
              touchAction: 'none',
            }}
          >
            {/* Background layer interactive hitbox (click empty space or select Фон in sidebar) */}
            <rect
              x={0}
              y={0}
              width={status.width}
              height={status.height}
              fill="transparent"
              style={{ cursor: canTransformBackground ? 'move' : 'default' }}
              onPointerDown={(e) => startBackgroundDrag(e, 'move')}
            />

            {/* Corner zoom handle on viewport when Background is selected (video itself moves directly) */}
            {canTransformBackground && (
              <circle
                cx={status.width - 14}
                cy={status.height - 14}
                r={10}
                fill="#68b0ff"
                stroke="#07101d"
                strokeWidth={2.5}
                style={{ cursor: 'nwse-resize' }}
                onPointerDown={(e) => startBackgroundDrag(e, 'resize')}
              />
            )}

            {/* Dynamic alignment & centering guides */}
            {guideX !== null && (
              <line
                x1={guideX}
                y1={0}
                x2={guideX}
                y2={status.height}
                stroke="#5dd39e"
                strokeWidth={1.75}
                strokeDasharray="6 4"
                pointerEvents="none"
              />
            )}
            {guideY !== null && (
              <line
                x1={0}
                y1={guideY}
                x2={status.width}
                y2={guideY}
                stroke="#5dd39e"
                strokeWidth={1.75}
                strokeDasharray="6 4"
                pointerEvents="none"
              />
            )}

            {/* Hitboxes for every foreground layer */}
            {theme.layers.map((layer) => {
              const isSelected = layer.id === selectedLayerId;
              // Don't paint a second outline over the active member of an AI carousel.
              const inactive = isInactive(layer);
              if (!inactive && hiddenQuotaIds.includes(layer.id) && !isSelected) return null;
              const b = boundsOf(layer);
              const frame = layer.kind === 'ring_gauge' && layer.instrument?.shape === 'perimeter'
                && !inactive && !isSelected;
              // A shared quota slot needs one placeholder, even before any app starts.
              if (inactive && !isSelected && quotaLayers.includes(layer) && quotaLayers.some(other => {
                if (other === layer) return false;
                const c = boundsOf(other);
                if (overlapArea(b, c) < 0.6 * Math.min(b.width * b.height, c.width * c.height)) return false;
                return other.id === selectedLayerId || !isInactive(other) || quotaLayers.indexOf(other) < quotaLayers.indexOf(layer);
              })) return null;
              const unit = status.width / Math.max(viewW, 1);
              const name = !inactive ? '' : layer.kind === 'music' ? t('Музыка')
                : 'sensor_id' in layer && layer.sensor_id.startsWith('battery.') ? t('Батарея')
                : layer.kind === 'sensor_value' && layer.label ? layer.label : t('Сенсор');
              const size = Math.round(b.width) + ' × ' + Math.round(b.height);
              const showSize = inactive && b.height >= 34 * unit && b.width >= 64 * unit;
              const showLock = layer.locked && b.width >= 100 * unit && b.height >= 30 * unit;
              const cx = b.left + b.width / 2;
              const cy = b.top + b.height / 2;
              return (
                <g key={layer.id}>
                  <rect
                    x={b.left}
                    y={b.top}
                    width={b.width}
                    height={b.height}
                    rx={inactive ? Math.min(5 * unit, b.height / 4) : 0}
                    fill={inactive ? (isSelected ? '#2467a63d' : '#15263b2e') : 'transparent'}
                    stroke={isSelected ? '#75baff' : inactive ? '#d0e3ffcc' : 'transparent'}
                    pointerEvents={frame ? 'stroke' : undefined}
                    strokeWidth={frame ? 16 : isSelected ? 2 : inactive ? 1.25 : 0}
                    vectorEffect="non-scaling-stroke"
                    strokeDasharray={isSelected || inactive ? '5 3' : undefined}
                    style={{ cursor: layer.locked ? 'pointer' : 'move' }}
                    onPointerDown={(e) => startLayerDrag(e, 'move', layer)}
                  >
                    {inactive && <title>{name} · {size}{layer.locked ? ' · ' + t('Чтобы переместить виджет, снимите замок в списке слоёв.') : ''}</title>}
                  </rect>
                  {inactive && (
                    <g pointerEvents="none" textAnchor="middle" dominantBaseline="central"
                      fill="#f3f8ff" style={{ filter: 'drop-shadow(0 1px 2px #000)' }}>
                      {showLock && <Lock x={b.left + 6 * unit} y={b.top + 6 * unit}
                        size={12 * unit} stroke="#fff" />}
                      <text x={cx} y={cy - (showSize ? 8 * unit : 0)}
                        fontSize={Math.min(13 * unit, b.height * 0.6, b.width / Math.max(6, name.length * 0.8))}
                        fontWeight={600}>{name}</text>
                      {showSize && <text x={cx} y={cy + 8 * unit} fontSize={11 * unit}
                        className="tabular">{size}</text>}
                    </g>
                  )}
                </g>
              );
            })}

            {/* Corner resize handle for the selected foreground layer */}
            {selectedLayer && !selectedLayer.locked &&
              (() => {
                const b = boundsOf(selectedLayer);
                const hx = Math.min(status.width - 9, b.left + b.width);
                const hy = Math.min(status.height - 9, b.top + b.height);
                return (
                  <g
                    style={{ cursor: 'nwse-resize' }}
                    onPointerDown={(e) => startLayerDrag(e, 'resize', selectedLayer)}
                  >
                    <circle
                      cx={hx}
                      cy={hy}
                      r={9}
                      fill="#6ea8ff"
                      stroke="#0d0f14"
                      strokeWidth={2.5}
                    />
                  </g>
                );
              })()}
          </svg>
          )}
        </div>
      </div>

      {totalFrames > 1 && (
        <div className="stage-controls">
          <button className="btn" onClick={onTogglePause}>
            {status.paused ? <Play size={14} /> : <Pause size={14} />}
            {status.paused ? t("Продолжить") : t("Пауза")}
          </button>
          <button
            className="btn btn-icon"
            onClick={() => onStepFrame(-1)}
            title={t("Предыдущий кадр")}
          >
            <ChevronLeft size={14} />
          </button>
          <span className="status-pill tabular">
            {frameIndex + 1} / {totalFrames}
          </span>
          <button
            className="btn btn-icon"
            onClick={() => onStepFrame(1)}
            title={t("Следующий кадр")}
          >
            <ChevronRight size={14} />
          </button>
        </div>
      )}
      </div>

      <div className="insert-tools">
      <h2 className="section-title">{t("Добавить виджет")}</h2>
      <div className="widget-dock" role="toolbar" aria-label={t("Добавить виджет")}>
        <button type="button" className="dock-btn" onClick={onAddSensor}>
          <Activity size={13} />
          {t("Сенсор")}
        </button>
        <button type="button" className="dock-btn" onClick={() => onAddLayer('battery')}>
          <BatteryMedium size={13} />
          {t("Батарея")}
        </button>
        <button type="button" className="dock-btn" onClick={() => onAddLayer('weather')}>
          <CloudSun size={13} />
          {t("Погода")}
        </button>
        <button type="button" className="dock-btn" onClick={() => onAddLayer('clock')}>
          <Clock size={13} />
          {t("Часы")}
        </button>
        <button type="button" className="dock-btn" onClick={() => onAddLayer('music')}>
          <Music size={13} />
          {t("Музыка")}
        </button>
        <button type="button" className="dock-btn" onClick={() => onAddLayer('text')}>
          <Type size={13} />
          {t("Текст")}
        </button>
        <div className="dock-ai-wrap"
          onBlur={event => {
            if (!event.currentTarget.contains(event.relatedTarget)) setAiMenuOpen(false);
          }}
          onKeyDown={event => {
            if (event.key === 'Escape') {
              setAiMenuOpen(false);
              aiButton.current?.focus();
            }
          }}>
          <button type="button" ref={aiButton} className="dock-btn" aria-expanded={aiMenuOpen}
            aria-label={t("Добавить виджет лимитов ИИ")} onClick={() => setAiMenuOpen(open => !open)}>
            <Gauge size={14} />
            {t("Лимиты ИИ")}
          </button>
          {aiMenuOpen && (
            <div className="dock-ai-menu" role="group" aria-label={t("Сервис и период лимита")}>
              {([['chatgpt', 'ChatGPT'], ['antigravity', 'Antigravity'], ['claude', 'Claude']] as const).map(([id, name]) =>
                <button type="button" key={id} className="dock-btn" onClick={() => {
                  setAiMenuOpen(false);
                  onAddAiQuotaLayer(id);
                  aiButton.current?.focus();
                }}>{name}</button>
              )}
            </div>
          )}
        </div>
        <span className="dock-divider" aria-hidden="true" />
        <button
          type="button"
          className="dock-btn"
          onClick={() => onSelectLayer(BACKGROUND_LAYER_ID)}
        >
          <ImageIcon size={13} />
          {t("Фон")}
        </button>
      </div>
      </div>
    </main>
  );
}
