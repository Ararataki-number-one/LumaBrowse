import React, { useEffect, useRef, useState } from 'react';
import { Compass, Layers, MapPin, Minus, Plus, Sparkles, X } from 'lucide-react';
import { rollcallApi } from '../../api/rollcallClient';
import { Button, Input } from '../../components/ui';

interface MapPickerModalProps {
  open: boolean;
  initialLon: string;
  initialLat: string;
  initialAddress: string;
  onClose: () => void;
  onConfirm: (lon: string, lat: string, address: string) => void;
}

type LayerKey = 'road' | 'sat' | 'osm';

const TILE = 256;
const ZOOM_MIN = 11;
const ZOOM_MAX = 18;
const MAX_LAT = 85.05112878;

const CAMPUS_PRESETS = [
  { label: '旗山校区生活区', lng: 119.20463, lat: 26.0492 },
  { label: '旗山校区中心', lng: 119.209433, lat: 26.046112 },
  { label: '铜盘校区', lng: 119.27762, lat: 26.10386 },
  { label: '怡山校区', lng: 119.28695, lat: 26.07721 },
];

function tileUrl(layer: LayerKey, x: number, y: number, z: number): string {
  const s = ((x + y) & 3) + 1;
  if (layer === 'sat') {
    return `https://webst0${s}.is.autonavi.com/appmaptile?style=6&x=${x}&y=${y}&z=${z}`;
  }
  if (layer === 'osm') {
    return `https://tile.openstreetmap.org/${z}/${x}/${y}.png`;
  }
  return `https://webrd0${s}.is.autonavi.com/appmaptile?lang=zh_cn&size=1&scale=1&style=8&x=${x}&y=${y}&z=${z}`;
}

function wgsToGcj(lng: number, lat: number): { lng: number; lat: number } {
  const a = 6378245.0;
  const ee = 0.00669342162296594323;
  const x = lng - 105.0;
  const y = lat - 35.0;
  let dLat =
    -100.0 +
    2.0 * x +
    3.0 * y +
    0.2 * y * y +
    0.1 * x * y +
    0.2 * Math.sqrt(Math.abs(x)) +
    ((20.0 * Math.sin(6.0 * x * Math.PI) + 20.0 * Math.sin(2.0 * x * Math.PI)) * 2.0) / 3.0 +
    ((20.0 * Math.sin(y * Math.PI) + 40.0 * Math.sin((y / 3.0) * Math.PI)) * 2.0) / 3.0 +
    ((160.0 * Math.sin((y / 12.0) * Math.PI) + 320.0 * Math.sin((y * Math.PI) / 30.0)) * 2.0) / 3.0;
  let dLng =
    300.0 +
    x +
    2.0 * y +
    0.1 * x * x +
    0.1 * x * y +
    0.1 * Math.sqrt(Math.abs(x)) +
    ((20.0 * Math.sin(6.0 * x * Math.PI) + 20.0 * Math.sin(2.0 * x * Math.PI)) * 2.0) / 3.0 +
    ((20.0 * Math.sin(x * Math.PI) + 40.0 * Math.sin((x / 3.0) * Math.PI)) * 2.0) / 3.0 +
    ((150.0 * Math.sin((x / 12.0) * Math.PI) + 300.0 * Math.sin((x / 30.0) * Math.PI)) * 2.0) / 3.0;
  const radLat = (lat / 180.0) * Math.PI;
  let magic = Math.sin(radLat);
  magic = 1 - ee * magic * magic;
  const sqrtMagic = Math.sqrt(magic);
  dLat = (dLat * 180.0) / (((a * (1 - ee)) / (magic * sqrtMagic)) * Math.PI);
  dLng = (dLng * 180.0) / ((a / sqrtMagic) * Math.cos(radLat) * Math.PI);
  return { lng: lng + dLng, lat: lat + dLat };
}

function gcjToWgs(lng: number, lat: number): { lng: number; lat: number } {
  let g = { lng, lat };
  for (let i = 0; i < 2; i++) {
    const f = wgsToGcj(g.lng, g.lat);
    g = { lng: g.lng - (f.lng - lng), lat: g.lat - (f.lat - lat) };
  }
  return g;
}

function worldPx(lng: number, lat: number, z: number): { x: number; y: number } {
  const scale = TILE * Math.pow(2, z);
  const clamped = Math.max(-MAX_LAT, Math.min(MAX_LAT, lat));
  const s = Math.sin((clamped * Math.PI) / 180);
  return {
    x: ((lng + 180) / 360) * scale,
    y: (0.5 - Math.log((1 + s) / (1 - s)) / (4 * Math.PI)) * scale,
  };
}

function pxToLngLat(x: number, y: number, z: number): { lng: number; lat: number } {
  const scale = TILE * Math.pow(2, z);
  const n = Math.PI - (2 * Math.PI * y) / scale;
  return {
    lng: (x / scale) * 360 - 180,
    lat: (180 / Math.PI) * Math.atan(0.5 * (Math.exp(n) - Math.exp(-n))),
  };
}

export const MapPickerModal: React.FC<MapPickerModalProps> = ({
  open,
  initialLon,
  initialLat,
  initialAddress,
  onClose,
  onConfirm,
}) => {
  const parsedLon = Number(initialLon);
  const parsedLat = Number(initialLat);
  const initLng = Number.isFinite(parsedLon) && parsedLon > 70 ? parsedLon : 119.209433;
  const initLat = Number.isFinite(parsedLat) && parsedLat > 10 ? parsedLat : 26.046112;

  const [center, setCenter] = useState({ lng: initLng, lat: initLat });
  const [picked, setPicked] = useState({ lng: initLng, lat: initLat });
  const [zoom, setZoom] = useState(16);
  const [layer, setLayer] = useState<LayerKey>('road');
  const [address, setAddress] = useState(initialAddress);
  const [tileErrors, setTileErrors] = useState(0);
  const [size, setSize] = useState({ w: 680, h: 360 });
  const viewportRef = useRef<HTMLDivElement | null>(null);
  const dragRef = useRef<{ x: number; y: number; moved: boolean; startPx: { x: number; y: number } } | null>(null);

  useEffect(() => {
    if (!open) return;
    setCenter({ lng: initLng, lat: initLat });
    setPicked({ lng: initLng, lat: initLat });
    setAddress(initialAddress);
    setTileErrors(0);
  }, [open, initLng, initLat, initialAddress]);

  useEffect(() => {
    if (!open || !viewportRef.current) return;
    const el = viewportRef.current;
    const measure = () => setSize({ w: el.clientWidth || 680, h: el.clientHeight || 360 });
    measure();
    const ro = new ResizeObserver(measure);
    ro.observe(el);
    return () => ro.disconnect();
  }, [open]);

  if (!open) return null;

  const mapCenter = layer === 'osm' ? gcjToWgs(center.lng, center.lat) : center;
  const mapPicked = layer === 'osm' ? gcjToWgs(picked.lng, picked.lat) : picked;
  const centerPx = worldPx(mapCenter.lng, mapCenter.lat, zoom);
  const pickedPx = worldPx(mapPicked.lng, mapPicked.lat, zoom);
  const topLeftX = centerPx.x - size.w / 2;
  const topLeftY = centerPx.y - size.h / 2;
  const maxTile = (1 << zoom) - 1;
  const startTx = Math.max(0, Math.floor(topLeftX / TILE));
  const endTx = Math.min(maxTile, Math.floor((topLeftX + size.w) / TILE));
  const startTy = Math.max(0, Math.floor(topLeftY / TILE));
  const endTy = Math.min(maxTile, Math.floor((topLeftY + size.h) / TILE));

  const tiles: { key: string; x: number; y: number; left: number; top: number }[] = [];
  for (let tx = startTx; tx <= endTx; tx++) {
    for (let ty = startTy; ty <= endTy; ty++) {
      tiles.push({
        key: `${layer}:${zoom}:${tx}:${ty}`,
        x: tx,
        y: ty,
        left: tx * TILE - topLeftX,
        top: ty * TILE - topLeftY,
      });
    }
  }

  const handlePointerDown = (e: React.PointerEvent<HTMLDivElement>) => {
    e.currentTarget.setPointerCapture(e.pointerId);
    dragRef.current = { x: e.clientX, y: e.clientY, moved: false, startPx: centerPx };
  };

  const handlePointerMove = (e: React.PointerEvent<HTMLDivElement>) => {
    const d = dragRef.current;
    if (!d) return;
    const dx = e.clientX - d.x;
    const dy = e.clientY - d.y;
    if (Math.abs(dx) > 4 || Math.abs(dy) > 4) d.moved = true;
    const nextMap = pxToLngLat(d.startPx.x - dx, d.startPx.y - dy, zoom);
    setCenter(layer === 'osm' ? wgsToGcj(nextMap.lng, nextMap.lat) : nextMap);
  };

  const handlePointerUp = (e: React.PointerEvent<HTMLDivElement>) => {
    const d = dragRef.current;
    dragRef.current = null;
    if (!d || d.moved || !viewportRef.current) return;
    const rect = viewportRef.current.getBoundingClientRect();
    const clickPxX = topLeftX + (e.clientX - rect.left);
    const clickPxY = topLeftY + (e.clientY - rect.top);
    const mapPt = pxToLngLat(clickPxX, clickPxY, zoom);
    setPicked(layer === 'osm' ? wgsToGcj(mapPt.lng, mapPt.lat) : mapPt);
  };

  const handleWheel = (e: React.WheelEvent<HTMLDivElement>) => {
    e.preventDefault();
    setZoom((z) => Math.max(ZOOM_MIN, Math.min(ZOOM_MAX, z + (e.deltaY < 0 ? 1 : -1))));
  };

  const handleNormalize = async () => {
    const normalized = await rollcallApi.normalizeAddress(address);
    setAddress(normalized);
  };

  const pinLeft = pickedPx.x - topLeftX;
  const pinTop = pickedPx.y - topLeftY;

  return (
    <div className="fixed inset-0 z-50 flex items-center justify-center p-4" style={{ background: 'rgba(0,0,0,0.5)' }}>
      <div className="w-full rounded-[12px] border border-hairline bg-canvas overflow-hidden flex flex-col" style={{ maxWidth: 780, boxShadow: '0 20px 50px rgba(0,0,0,0.25)' }}>
        <div className="flex items-center justify-between border-b border-hairline px-4 py-3">
          <div className="flex items-center gap-2">
            <MapPin className="h-4 w-4 text-accent" />
            <span className="text-[14px] font-semibold text-ink">高德 GCJ-02 地图选点（免 Key）</span>
          </div>
          <button
            type="button"
            onClick={onClose}
            className="rounded-[6px] p-1 text-ink-secondary hover:bg-hover hover:text-ink cursor-pointer"
          >
            <X className="h-4 w-4" />
          </button>
        </div>

        <div className="flex flex-wrap items-center justify-between gap-2 border-b border-hairline bg-subtle px-4 py-2">
          <div className="flex flex-wrap items-center gap-1.5">
            <Compass className="h-3.5 w-3.5 text-ink-muted" />
            {CAMPUS_PRESETS.map((p) => (
              <button
                key={p.label}
                type="button"
                onClick={() => {
                  setCenter({ lng: p.lng, lat: p.lat });
                  setPicked({ lng: p.lng, lat: p.lat });
                  setZoom(16);
                }}
                className="rounded-[6px] border border-hairline bg-canvas px-2 py-0.5 text-[11.5px] text-ink-secondary hover:text-ink cursor-pointer"
              >
                {p.label}
              </button>
            ))}
          </div>
          <div className="flex items-center gap-1">
            <Layers className="h-3.5 w-3.5 text-ink-muted mr-1" />
            {(['road', 'sat', 'osm'] as LayerKey[]).map((k) => (
              <button
                key={k}
                type="button"
                onClick={() => {
                  setLayer(k);
                  setTileErrors(0);
                }}
                className={`rounded-[6px] px-2 py-0.5 text-[11.5px] cursor-pointer ${
                  layer === k
                    ? 'bg-accent text-white font-medium'
                    : 'border border-hairline bg-canvas text-ink-secondary hover:text-ink'
                }`}
              >
                {k === 'road' ? '街道' : k === 'sat' ? '卫星' : 'OSM'}
              </button>
            ))}
          </div>
        </div>

        <div
          ref={viewportRef}
          onPointerDown={handlePointerDown}
          onPointerMove={handlePointerMove}
          onPointerUp={handlePointerUp}
          onWheel={handleWheel}
          className="relative w-full overflow-hidden bg-subtle select-none"
          style={{ height: 340, cursor: 'crosshair' }}
        >
          {tiles.map((t) => (
            <img
              key={t.key}
              src={tileUrl(layer, t.x, t.y, zoom)}
              alt=""
              draggable={false}
              onError={() => {
                if (layer !== 'osm') {
                  setTileErrors((n) => {
                    const next = n + 1;
                    if (next >= 4) setLayer('osm');
                    return next;
                  });
                }
              }}
              style={{
                position: 'absolute',
                left: t.left,
                top: t.top,
                width: TILE,
                height: TILE,
                pointerEvents: 'none',
              }}
            />
          ))}
          <div
            style={{
              position: 'absolute',
              left: pinLeft,
              top: pinTop,
              transform: 'translate(-50%, -100%)',
              pointerEvents: 'none',
            }}
          >
            <div className="flex flex-col items-center">
              <div className="rounded-full bg-danger px-2 py-0.5 text-[11px] font-semibold text-white">
                打卡点
              </div>
              <div className="h-3 bg-danger" style={{ width: 2 }} />
              <div className="h-2.5 w-2.5 rounded-full bg-danger" style={{ border: '2px solid #fff' }} />
            </div>
          </div>

          <div className="absolute flex flex-col gap-1" style={{ right: 12, bottom: 12 }}>
            <button
              type="button"
              onClick={() => setZoom((z) => Math.min(ZOOM_MAX, z + 1))}
              className="flex h-7 w-7 items-center justify-center rounded-[7px] border border-hairline bg-canvas text-ink hover:bg-hover cursor-pointer"
            >
              <Plus className="h-3.5 w-3.5" />
            </button>
            <button
              type="button"
              onClick={() => setZoom((z) => Math.max(ZOOM_MIN, z - 1))}
              className="flex h-7 w-7 items-center justify-center rounded-[7px] border border-hairline bg-canvas text-ink hover:bg-hover cursor-pointer"
            >
              <Minus className="h-3.5 w-3.5" />
            </button>
          </div>
          <div className="absolute rounded-[6px] bg-canvas px-2 py-1 text-[11px] font-mono text-ink border border-hairline" style={{ left: 12, bottom: 12 }}>
            GCJ-02: {picked.lng.toFixed(6)}, {picked.lat.toFixed(6)} · Z{zoom}
            {tileErrors >= 4 ? ' · 已自动切换 OSM' : ''}
          </div>
        </div>

        <div className="space-y-2 p-4 border-t border-hairline">
          <div className="flex items-center justify-between gap-2">
            <label className="text-[12px] font-medium text-ink">
              上报地点文字（格式：旗山校区 福建省福州市闽侯县…靠近福州大学旗山校区生活区X号楼）
            </label>
            <Button size="sm" variant="ghost" onClick={handleNormalize}>
              <Sparkles className="h-3.5 w-3.5 mr-1" />
              规范化
            </Button>
          </div>
          <Input
            value={address}
            onChange={(e) => setAddress(e.target.value)}
            placeholder="旗山校区 福建省福州市闽侯县乌龙江北大道2号靠近福州大学旗山校区生活区X号楼"
          />
          <div className="flex items-center justify-between pt-1">
            <span className="text-[11.5px] text-ink-muted">
              拖动地图移动视野，单击落点即输出可直接用于晚点名校验的 GCJ-02 坐标。
            </span>
            <div className="flex items-center gap-2">
              <Button variant="secondary" onClick={onClose}>
                取消
              </Button>
              <Button
                onClick={() => {
                  onConfirm(picked.lng.toFixed(6), picked.lat.toFixed(6), address.trim());
                  onClose();
                }}
              >
                采用此坐标
              </Button>
            </div>
          </div>
        </div>
      </div>
    </div>
  );
};
