import { useLocale } from "../lib/i18n";
import { getLayerBounds, getLayerContentBounds, fitLayer, ringFontSize, weeklyHorseshoe } from '../lib/layerBounds';
import { useRef, useState } from 'react';
import {
  ChevronLeft,
  ChevronRight,
  Pause,
  Play,
} from 'lucide-react';
import {
  BACKGROUND_LAYER_ID,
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
  onDraggingLayer: (dragging: boolean) => void;
  frameIndex: number;
  totalFrames: number;
  selectedLayerId: string | null;
  onSelectLayer: (id: string) => void;
  onUpdateLayer: (updated: Layer) => void;
  onUpdateBackgroundTransform: (next: MediaTransform) => void;
  onTogglePause: () => void;
  onStepFrame: (delta: number) => void;
}

type DragSession =
  | {
      target: 'layer';
      mode: 'move' | 'resize';
      layerId: string;
      startClientX: number;
      startClientY: number;
      origin: Layer;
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
  const inset = a.radius + b.radius;
  return Math.hypot(Math.max(0, inset - horizontal), Math.max(0, inset - vertical)) < inset;
}

function backdropContour({ left, top, width, height, radius: r }: BackdropPlate) {
  const right = left + width;
  const bottom = top + height;
  const arc = 'A ' + r + ' ' + r + ' 0 0 1 ';
  return [
    'M', left + r, top, 'H', right - r, arc, right, top + r,
    'V', bottom - r, arc, right - r, bottom, 'H', left + r,
    arc, left, bottom - r, 'V', top + r, arc, left + r, top, 'Z',
  ].join(' ');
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
    const contours: string[] = [];
    visited.add(start);
    let top = start;
    while (pending.length) {
      const current = pending.pop()!;
      top = Math.max(top, current);
      contours.push(backdropContour(plates[current]));
      for (let next = 0; next < plates.length; next++) {
        if (!visited.has(next) && platesOverlap(plates[current], plates[next])) {
          visited.add(next);
          pending.push(next);
        }
      }
    }
    const { layer } = plates[top];
    result.set(plates[start].layer.id, <path d={contours.join(' ')} fillRule="nonzero"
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
  onDraggingLayer,
  frameIndex,
  totalFrames,
  selectedLayerId,
  onSelectLayer,
  onUpdateLayer,
  onUpdateBackgroundTransform,
  onTogglePause,
  onStepFrame,
}: ScreenStageProps) {
  const { t } = useLocale();
  const theme = previewBase64 ? savedTheme : {
    ...savedTheme,
    layers: savedTheme.layers.map(layer => fitLayer(layer, status.width, status.height)),
  };
  const widgetBackdrops = previewBase64 ? null : groupWidgetBackdrops(theme.layers);
  const boundsOf = (layer: Layer) => boxes[layer.id] ?? getLayerBounds(layer);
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

  const maxPreviewW = 540;
  const aspect = status.width / Math.max(1, status.height);
  const viewW = aspect >= 1 ? maxPreviewW : Math.round(maxPreviewW * aspect);
  const viewH = Math.round(viewW / aspect);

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
    (e.currentTarget as Element).setPointerCapture(e.pointerId);
    onSelectLayer(layer.id);
    onDraggingLayer(true);
    setDrag({
      target: 'layer',
      mode,
      layerId: layer.id,
      startClientX: e.clientX,
      startClientY: e.clientY,
      origin: boxes[layer.id] ? { ...layer, x: boxes[layer.id].x, y: boxes[layer.id].y } : layer,
    });
  };

  const startBackgroundDrag = (e: React.PointerEvent, mode: 'move' | 'resize') => {
    e.stopPropagation();
    e.preventDefault();
    (e.currentTarget as Element).setPointerCapture(e.pointerId);
    onSelectLayer(BACKGROUND_LAYER_ID);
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

      const refX = orig.kind === 'bar_gauge' ? nextX + orig.width / 2 : nextX;
      const refY = orig.kind === 'bar_gauge' ? nextY + orig.height / 2 : nextY;

      let matchedX: number | null = null;
      for (const tx of snapTargetsX) {
        if (Math.abs(refX - tx) <= SNAP_THRESHOLD) {
          nextX = orig.kind === 'bar_gauge' ? Math.round(tx - orig.width / 2) : tx;
          matchedX = tx;
          break;
        }
      }

      let matchedY: number | null = null;
      for (const ty of snapTargetsY) {
        if (Math.abs(refY - ty) <= SNAP_THRESHOLD) {
          nextY = orig.kind === 'bar_gauge' ? Math.round(ty - orig.height / 2) : ty;
          matchedY = ty;
          break;
        }
      }

      setGuideX(matchedX);
      setGuideY(matchedY);

      nextX = Math.max(0, Math.min(status.width, nextX));
      nextY = Math.max(0, Math.min(status.height, nextY));

      onUpdateLayer({ ...orig, x: nextX, y: nextY });
      return;
    }

    // Resize mode for foreground layers
    const delta = Math.abs(dx) > Math.abs(dy) ? dx : dy;
    switch (orig.kind) {
      case 'sensor_value':
      case 'text': {
        const nextSize = Math.round(Math.max(14, Math.min(140, orig.font_size + delta * 0.55)));
        onUpdateLayer({ ...orig, font_size: nextSize });
        break;
      }
      case 'ring_gauge': {
        const nextRadius = Math.round(Math.max(20, Math.min(240, orig.radius + delta * 0.65)));
        onUpdateLayer({ ...orig, radius: nextRadius });
        break;
      }
      case 'bar_gauge': {
        const nextW = Math.round(Math.max(30, Math.min(status.width, orig.width + dx)));
        const nextH = Math.round(Math.max(6, Math.min(80, orig.height + dy)));
        onUpdateLayer({ ...orig, width: nextW, height: nextH });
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

  const handleWheelZoom = (e: React.WheelEvent) => {
    if (!isBgSelected) return;
    e.preventDefault();
    const step = e.deltaY < 0 ? 0.08 : -0.08;
    const nextScale = Math.round(Math.max(0.2, Math.min(3.0, bgTransform.scale + step)) * 100) / 100;
    onUpdateBackgroundTransform({
      ...bgTransform,
      scale: nextScale,
    });
  };

  return (
    <main className="stage">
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
          ) : (
            <svg
              viewBox={`0 0 ${status.width} ${status.height}`}
              width="100%"
              height="100%"
              style={{
                display: 'block',
                background:
                  theme.background.kind === 'solid' ? theme.background.color : '#12151C',
              }}
            >
              {theme.layers.map((layer) => {
                if (layer.kind === 'ring_gauge') {
                  const reading = sensors.readings.find((s) => s.id === layer.sensor_id);
                  const r = reading?.value ?? 50;
                  const alert = reading && reading.category !== 'ai'
                    && (reading.unit === '%' || reading.unit === '°C') && reading.value > 90;
                  const progressColor = alert ? '#FF4D58' : layer.color;
                  const caption = layer.label?.trim() || reading?.name;
                  const inner = layer.radius - layer.thickness / 2;
                  const size = ringFontSize(layer);
                  const pct = Math.min(
                    1,
                    Math.max(0, (r - layer.min_value) / Math.max(1, layer.max_value - layer.min_value)),
                  );
                  const sweep = layer.style === 'horseshoe' ? 100 * 250 / 360 : layer.style === 'semi' ? 50 : 100;
                  const start = layer.style === 'horseshoe' ? 145 : layer.style === 'semi' ? 180 : -90;
                  const transform = `rotate(${start} ${layer.x} ${layer.y})`;
                  return (
                    <g key={layer.id}>
                      {widgetBackdrops?.get(layer.id)}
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
                            fill={layer.color} fontFamily={layer.font_family?.replaceAll("_", " ")} fontWeight={layer.font_weight ?? 700} fontSize={size}>
                            {reading?.unit === '°C' ? reading.display_text ?? `${Math.round(r)}°C` : `${Math.round(pct * 100)}%`}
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
                      {widgetBackdrops?.get(layer.id)}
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
                    </g>
                  );
                }
                if (layer.kind === 'sensor_value') {
                  const r = sensors.readings.find((s) => s.id === layer.sensor_id);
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
                    const weeklyId = layer.sensor_id.replace(/short$/, 'weekly');
                    const weeklyReading = sensors.readings.find(s => s.id === weeklyId && s.unit === '%');
                    const weekly = Math.max(0, Math.min(1, (weeklyReading?.value ?? 0) / 100));
                    const automaticStroke = Math.max(3, layer.font_size * 0.16);
                    const outerStroke = layer.quota_outer_stroke ?? automaticStroke;
                    const cy = layer.y + (!layer.paired_quota && layer.label ? 8 : 0);
                    const inner = weeklyHorseshoe(layer, radius, outerStroke);
                    const arcs = layer.paired_quota ? [[cy + inner.y, inner.radius, weekly, inner.stroke]] : [];
                    arcs.push([cy, radius, fraction, outerStroke]);
                    const captionSize = Math.max(layer.quota_radius == null ? 11 : 8, dialFont * 0.34);
                    const timer = txt.split(' · ')[1] ?? (layer.sensor_id.endsWith('reset') ? txt : undefined);
                    return (
                      <g key={layer.id} textAnchor="middle" dominantBaseline="central">
                        {widgetBackdrops?.get(layer.id)}
                        {arcs.map(([center, arcRadius, fill, stroke], index) => (
                          <g key={index} transform={`rotate(145 ${layer.x} ${center})`} strokeLinecap="round" fill="none">
                            <circle cx={layer.x} cy={center} r={arcRadius} stroke="#ffffff38" strokeWidth={stroke} pathLength={100} strokeDasharray={`${sweep} 100`} />
                            {fill > 0 && <circle cx={layer.x} cy={center} r={arcRadius} stroke={layer.color} strokeWidth={stroke} pathLength={100} strokeDasharray={`${fill * sweep} 100`} />}
                          </g>
                        ))}
                        <text x={layer.x} y={cy - radius * 0.46} fill={layer.label_color} fontSize={captionSize}>{layer.label}</text>
                        {layer.show_percent !== false && <text x={layer.x} y={cy}
                          fill={layer.color} fontSize={dialFont * 0.9} fontWeight={layer.font_weight ?? 600}>{Math.round(fraction * 100)}%</text>}
                        {layer.show_timer !== false && timer && <text x={layer.x} y={cy + radius * 0.44}
                          fill={layer.label_color} fontSize={dialFont * 0.52}>{timer}</text>}
                      </g>
                    );
                  }
                  const rotate = `rotate(-90 ${layer.x} ${layer.y+8})`;
                  return (
                    <g key={layer.id}>
                      {widgetBackdrops?.get(layer.id)}
                      {dial && <>
                        <circle cx={layer.x} cy={layer.y+8} r={radius} fill={layer.glass && !layer.backdrop ? '#192232cc' : 'none'} stroke="#ffffff38" strokeWidth={layer.quota_outer_stroke ?? Math.max(3, layer.font_size * 0.16)} pathLength={100} strokeDasharray={`${sweep} 100`} transform={rotate} strokeLinecap="round" />
                        <circle cx={layer.x} cy={layer.y+8} r={radius} fill="none" stroke={layer.color} strokeWidth={layer.quota_outer_stroke ?? Math.max(3, layer.font_size * 0.16)}
                          pathLength={100} strokeDasharray={`${fraction * sweep} 100`} transform={rotate} strokeLinecap="round" />
                      </>}
                      {!dial && !layer.backdrop && layer.glass && (shape === 'card' || shape === 'bar') &&
                        <rect x={left} y={top} width={width} height={height} rx={14} fill="#192232dd" />}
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
                return (
                  <g key={layer.id}>
                    {widgetBackdrops?.get(layer.id)}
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
              })}
            </svg>
          )}

          {/* Unified interactive drag & resize overlay for background + all foreground layers */}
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
              style={{ cursor: isBgSelected ? 'move' : 'default' }}
              onPointerDown={(e) => startBackgroundDrag(e, 'move')}
            />

            {/* Corner zoom handle on viewport when Background is selected (video itself moves directly) */}
            {isBgSelected && (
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
              if (previewBase64 && !boxes[layer.id]) return null;
              const b = boundsOf(layer);
              const isSelected = layer.id === selectedLayerId;
              return (
                <rect
                  key={layer.id}
                  x={b.left}
                  y={b.top}
                  width={b.width}
                  height={b.height}
                  fill="transparent"
                  stroke={isSelected ? '#6ea8ff' : 'transparent'}
                  strokeWidth={isSelected ? 2 : 0}
                  strokeDasharray={isSelected ? '6 4' : undefined}
                  style={{ cursor: 'move' }}
                  onPointerDown={(e) => startLayerDrag(e, 'move', layer)}
                />
              );
            })}

            {/* Corner resize handle for the selected foreground layer */}
            {selectedLayer && (!previewBase64 || boxes[selectedLayer.id]) &&
              (() => {
                const b = boundsOf(selectedLayer);
                const hx = b.left + b.width;
                const hy = b.top + b.height;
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
    </main>
  );
}
