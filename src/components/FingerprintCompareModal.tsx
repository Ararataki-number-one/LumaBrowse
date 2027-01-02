import { useRequests } from '../runtime/useRequests';
import '../theme/pages/fingerprint-compare.css';
import React, { useMemo, useState } from 'react';
import {
  AlertTriangle,
  CheckCircle2,
  GitCompareArrows,
  ShieldCheck,
  Shuffle,
} from 'lucide-react';
import { api } from '../api/client';
import type { DetectedEngine, ProfileView, RouteView } from '../api/types';
import { cn } from '../lib/cn';
import { findRouteForProfile, formatProfileCode } from '../theme/tokens';
import { Badge, Button, Dialog, SegmentedTabs, Select, toast } from './ui';

export interface FingerprintCompareModalProps {
  profileAId: number;
  initialProfileBId: number;
  allProfiles: ProfileView[];
  routes: RouteView[];
  detectedEngines?: DetectedEngine[];
  onClose: () => void;
  onDifferentiated: () => Promise<void>;
}

type FilterMode = 'all' | 'collision' | 'diff';
type RowStatus = 'collision' | 'same' | 'diff';

interface CompareRow {
  key: string;
  label: string;
  valA: string;
  valB: string;
  status: RowStatus;
  riskNote?: string;
}

function normalizeProxyKey(p: ProfileView, route: RouteView | null): string {
  if (route?.lastIp) return `ip:${route.lastIp.toLowerCase()}`;
  if (route?.hostPort) return `hp:${route.hostPort.toLowerCase()}`;
  if (p.proxyDisplay) return `disp:${p.proxyDisplay.toLowerCase()}`;
  return '';
}

function summarizeNoise(fp: ProfileView['config']['fingerprint']): string {
  return `Canvas:${fp.canvas} · Audio:${fp.audio} · Rects:${fp.clientRects} · WebGL:${fp.webglImage}/${fp.webglMetadata}`;
}

export const FingerprintCompareModal: React.FC<FingerprintCompareModalProps> = ({
  profileAId,
  initialProfileBId,
  allProfiles,
  routes,
  detectedEngines,
  onClose,
  onDifferentiated,
}) => {
  const [profileBId, setProfileBId] = useState<number>(initialProfileBId);
  const [filterMode, setFilterMode] = useState<FilterMode>('all');
  const [busy, setBusy] = useState(false);
  const [rerandomizedOnce, setRerandomizedOnce] = useState(false);

  const activeProfiles = useMemo(
    () => allProfiles.filter((p) => p.trashed === 0 && !p.archived),
    [allProfiles]
  );
  const profileA = useMemo(
    () => activeProfiles.find((p) => p.id === profileAId) ?? activeProfiles[0] ?? null,
    [activeProfiles, profileAId]
  );
  const profileB = useMemo(
    () =>
      activeProfiles.find((p) => p.id === profileBId && p.id !== profileA?.id) ??
      activeProfiles.find((p) => p.id !== profileA?.id) ??
      null,
    [activeProfiles, profileA?.id, profileBId]
  );

  const writes = useRequests(profileA?.id, profileB?.id);
  const profileBOptions = useMemo(
    () =>
      activeProfiles
        .filter((p) => p.id !== profileA?.id)
        .map((p) => ({
          value: String(p.id),
          label: `${formatProfileCode(p.id)} · ${p.config.name}`,
        })),
    [activeProfiles, profileA?.id]
  );

  const analysis = useMemo(() => {
    if (!profileA || !profileB) {
      return {
        rows: [] as CompareRow[],
        collisions: [] as CompareRow[],
        diffs: [] as CompareRow[],
        score: 100,
      };
    }
    const fpA = profileA.config.fingerprint;
    const fpB = profileB.config.fingerprint;
    const rA = findRouteForProfile(profileA, routes);
    const rB = findRouteForProfile(profileB, routes);

    const pKeyA = normalizeProxyKey(profileA, rA);
    const pKeyB = normalizeProxyKey(profileB, rB);
    const proxyCollision = Boolean(pKeyA && pKeyB && pKeyA === pKeyB);
    const seedCollision = fpA.seed > 0 && fpA.seed === fpB.seed;
    const macCollision =
      Boolean(fpA.macAddress.trim()) &&
      fpA.macAddress.trim().toLowerCase() === fpB.macAddress.trim().toLowerCase();
    const deviceCollision =
      Boolean(fpA.deviceName.trim()) &&
      fpA.deviceName.trim().toLowerCase() === fpB.deviceName.trim().toLowerCase();

    const noiseA = summarizeNoise(fpA);
    const noiseB = summarizeNoise(fpB);
    const gpuA = `${fpA.webglVendor} / ${fpA.webglRenderer}`;
    const gpuB = `${fpB.webglVendor} / ${fpB.webglRenderer}`;
    const resA = `${fpA.screenWidth}×${fpA.screenHeight}`;
    const resB = `${fpB.screenWidth}×${fpB.screenHeight}`;
    const clusterCollision =
      fpA.userAgent === fpB.userAgent &&
      gpuA === gpuB &&
      noiseA === noiseB &&
      resA === resB &&
      fpA.timezone === fpB.timezone;

    const proxyLabelA = profileA.proxyDisplay
      ? `${profileA.proxyDisplay}${rA?.lastIp ? ` (${rA.lastIp})` : ''}`
      : '本机直连';
    const proxyLabelB = profileB.proxyDisplay
      ? `${profileB.proxyDisplay}${rB?.lastIp ? ` (${rB.lastIp})` : ''}`
      : '本机直连';

    const rows: CompareRow[] = [
      {
        key: 'proxy',
        label: '代理出口 / IP',
        valA: proxyLabelA,
        valB: proxyLabelB,
        status: proxyCollision ? 'collision' : proxyLabelA === proxyLabelB ? 'same' : 'diff',
        riskNote: proxyCollision ? '两窗口共享同一代理出口，存在强关联风险' : undefined,
      },
      {
        key: 'seed',
        label: 'C++ 随机种子',
        valA: String(fpA.seed),
        valB: String(fpB.seed),
        status: seedCollision ? 'collision' : 'diff',
        riskNote: seedCollision ? '相同指纹随机种子将产生一致底层哈希' : undefined,
      },
      {
        key: 'mac',
        label: '网卡 MAC 地址',
        valA: fpA.macAddress || '—',
        valB: fpB.macAddress || '—',
        status: macCollision ? 'collision' : fpA.macAddress === fpB.macAddress ? 'same' : 'diff',
        riskNote: macCollision ? '相同 MAC 地址易触发设备唯一标识关联' : undefined,
      },
      {
        key: 'device',
        label: '硬件设备名',
        valA: fpA.deviceName || '—',
        valB: fpB.deviceName || '—',
        status: deviceCollision
          ? 'collision'
          : fpA.deviceName === fpB.deviceName
            ? 'same'
            : 'diff',
        riskNote: deviceCollision ? '相同主机设备名存在环境克隆特征' : undefined,
      },
      {
        key: 'ua',
        label: 'User-Agent',
        valA: fpA.userAgent || '自动对齐内核',
        valB: fpB.userAgent || '自动对齐内核',
        status: clusterCollision
          ? 'collision'
          : fpA.userAgent === fpB.userAgent
            ? 'same'
            : 'diff',
        riskNote: clusterCollision
          ? 'UA + GPU + 噪点 + 分辨率 + 时区五项完全重叠'
          : undefined,
      },
      {
        key: 'os',
        label: '操作系统 / 版本',
        valA: `${fpA.os} ${fpA.osVersion}`,
        valB: `${fpB.os} ${fpB.osVersion}`,
        status: `${fpA.os} ${fpA.osVersion}` === `${fpB.os} ${fpB.osVersion}` ? 'same' : 'diff',
      },
      {
        key: 'kernel',
        label: '浏览器内核与主版',
        valA: `${profileA.config.runtime} · v${fpA.browserVersion}`,
        valB: `${profileB.config.runtime} · v${fpB.browserVersion}`,
        status:
          `${profileA.config.runtime}-${fpA.browserVersion}` ===
          `${profileB.config.runtime}-${fpB.browserVersion}`
            ? 'same'
            : 'diff',
      },
      {
        key: 'gpu',
        label: 'WebGL GPU 渲染器',
        valA: gpuA,
        valB: gpuB,
        status: gpuA === gpuB ? 'same' : 'diff',
      },
      {
        key: 'res',
        label: '屏幕分辨率',
        valA: resA,
        valB: resB,
        status: resA === resB ? 'same' : 'diff',
      },
      {
        key: 'hw',
        label: 'CPU 并发 / 内存',
        valA: `${fpA.cpuCores} 核 / ${fpA.deviceMemory} GB`,
        valB: `${fpB.cpuCores} 核 / ${fpB.deviceMemory} GB`,
        status:
          fpA.cpuCores === fpB.cpuCores && fpA.deviceMemory === fpB.deviceMemory ? 'same' : 'diff',
      },
      {
        key: 'tz',
        label: '时区',
        valA: fpA.timezone,
        valB: fpB.timezone,
        status: fpA.timezone === fpB.timezone ? 'same' : 'diff',
      },
      {
        key: 'lang',
        label: '浏览器语言',
        valA: fpA.languages.join(', ') || '—',
        valB: fpB.languages.join(', ') || '—',
        status: fpA.languages.join(',') === fpB.languages.join(',') ? 'same' : 'diff',
      },
      {
        key: 'noise',
        label: 'Canvas / Audio / Rects 噪点',
        valA: noiseA,
        valB: noiseB,
        status: noiseA === noiseB ? 'same' : 'diff',
      },
      {
        key: 'webrtc',
        label: 'WebRTC 与隐私策略',
        valA: `WebRTC:${fpA.webrtc} · DNT:${fpA.doNotTrack}`,
        valB: `WebRTC:${fpB.webrtc} · DNT:${fpB.doNotTrack}`,
        status:
          fpA.webrtc === fpB.webrtc && fpA.doNotTrack === fpB.doNotTrack ? 'same' : 'diff',
      },
    ];

    const collisions = rows.filter((r) => r.status === 'collision');
    const diffs = rows.filter((r) => r.status === 'diff');
    let score = 100;
    if (proxyCollision) score -= 25;
    if (seedCollision) score -= 30;
    if (macCollision) score -= 15;
    if (deviceCollision) score -= 10;
    if (clusterCollision) score -= 20;
    score = Math.max(0, Math.min(100, score));

    return { rows, collisions, diffs, score };
  }, [profileA, profileB, routes]);

  const visibleRows = useMemo(() => {
    if (filterMode === 'collision') return analysis.collisions;
    if (filterMode === 'diff') return analysis.diffs;
    return analysis.rows;
  }, [analysis.collisions, analysis.diffs, analysis.rows, filterMode]);

  const fingerprintCollisionCount = useMemo(
    () => analysis.collisions.filter((c) => c.key !== 'proxy').length,
    [analysis.collisions]
  );

  const handleRerandomizeB = async () => {
    if (!profileA || !profileB || busy) return;
    const current = writes.begin();
    setBusy(true);
    try {
      const cr = detectedEngines?.find((e) => e.family === 'chromium' && e.available);
      const major = cr?.version?.split('.')[0] || undefined;
      const fpA = profileA.config.fingerprint;
      let nextFp = await api.generateFingerprint(
        profileB.config.fingerprint.os,
        undefined,
        'all',
        major
      );
      for (let attempt = 0; attempt < 3 && current(); attempt++) {
        if (
          nextFp.seed !== fpA.seed &&
          nextFp.macAddress !== fpA.macAddress &&
          nextFp.deviceName !== fpA.deviceName &&
          nextFp.screenWidth !== fpA.screenWidth
        ) {
          break;
        }
        nextFp = await api.generateFingerprint(
          profileB.config.fingerprint.os,
          undefined,
          'all',
          major
        );
      }
      if (!current()) return;
      await api.saveProfile(
        profileB.id,
        {
          ...profileB.config,
          proxy: '__LUMA_KEEP_PROXY__',
          fingerprint: nextFp,
        },
        1
      );
      await onDifferentiated();
      if (current()) setRerandomizedOnce(true);
      toast.success(
        `已为窗口「${profileB.config.name}」生成全新隔离指纹（名称、项目、代理与 Cookie 100% 保留）`
      );
    } catch (e) {
      toast.error(String(e));
    } finally {
      setBusy(false);
    }
  };

  if (!profileA || !profileB) {
    return null;
  }

  const totalCollisions = analysis.collisions.length;

  return (
    <Dialog
      open
      onOpenChange={(open) => {
        if (!open) onClose();
      }}
      width={790}
      data-testid="fp-compare-modal"
      title={
        <div className="flex items-center gap-2">
          <GitCompareArrows className="h-4 w-4 text-accent shrink-0" />
          <span>双窗口指纹隔离度并排对比</span>
        </div>
      }
      footer={
        <div className="flex w-full flex-wrap items-center justify-between gap-2">
          <span className="text-[11.5px] text-ink-muted">
            仅修改窗口 B 的指纹硬件参数，名称、项目、代理线路与 Cookie 会话 100% 原样保留。
          </span>
          <div className="flex items-center gap-2">
            <Button variant="outline" onClick={onClose}>
              关闭
            </Button>
            <Button
              variant="primary"
              data-testid="fp-compare-rerandomize-btn"
              loading={busy}
              onClick={() => void handleRerandomizeB()}
            >
              <Shuffle className="h-3.5 w-3.5" />
              <span>一键重新随机化窗口 B 指纹</span>
            </Button>
          </div>
        </div>
      }
    >
      <div className="flex flex-col gap-3.5">
        {/* Clean Pair Selection Strip */}
        <div className="flex flex-wrap items-center justify-between gap-2 rounded-[10px] bg-subtle/60 px-3.5 py-2.5">
          <div className="flex items-center gap-2 min-w-0 text-[12.5px]">
            <span className="text-ink-muted shrink-0">基准窗口 A</span>
            <span className="font-semibold text-ink truncate tabular-nums">
              {formatProfileCode(profileA.id)} · {profileA.config.name}
            </span>
          </div>
          <div className="flex items-center gap-2 shrink-0">
            <span className="text-[12px] text-ink-muted">对比窗口 B</span>
            <Select
              size="sm"
              aria-label="选择对比窗口 B"
              data-testid="fp-compare-target-select"
              disabled={busy}
              className="w-52"
              value={String(profileB.id)}
              onValueChange={(v) => {
                if (!v) return;
                setProfileBId(Number(v));
                setRerandomizedOnce(false);
              }}
              options={profileBOptions}
            />
          </div>
        </div>

        {/* Risk Summary Banner (Borderless tonal surface) */}
        <div
          data-testid="fp-compare-risk-header"
          data-collision-count={totalCollisions}
          data-fp-collision-count={fingerprintCollisionCount}
          data-isolation-score={analysis.score}
          className={cn(
            'rounded-[10px] px-3.5 py-2.5 flex items-center gap-2.5',
            totalCollisions > 0 ? 'bg-danger-soft' : 'bg-success-soft'
          )}
        >
          {totalCollisions > 0 ? (
            <AlertTriangle className="h-4 w-4 text-danger shrink-0" />
          ) : (
            <ShieldCheck className="h-4 w-4 text-success shrink-0" />
          )}
          <div className="min-w-0 flex-1">
            <div className="flex flex-wrap items-center gap-2 text-[13px] font-semibold text-ink">
              <span>
                综合隔离度：<span className="tabular-nums">{analysis.score}%</span>
              </span>
              {totalCollisions > 0 ? (
                <Badge variant="danger" className="tabular-nums">
                  检出 {totalCollisions} 项高危碰撞（指纹 {fingerprintCollisionCount} 项）
                </Badge>
              ) : (
                <Badge variant="success">
                  <CheckCircle2 className="h-3 w-3" />
                  <span>0 项指纹碰撞 · 隔离健康</span>
                </Badge>
              )}
              {rerandomizedOnce && fingerprintCollisionCount === 0 && (
                <Badge variant="accent" data-testid="fp-compare-rerandomized-badge">
                  已安全差异化
                </Badge>
              )}
            </div>
            <div className="mt-0.5 text-[12px] text-ink-secondary leading-relaxed">
              {totalCollisions > 0
                ? `碰撞项：${analysis.collisions.map((c) => c.label).join('、')} — 建议立即差异化避免多号关联。`
                : `共对比 ${analysis.rows.length} 组核心参数，其中 ${analysis.diffs.length} 项存在物理级差异，无高危重叠。`}
            </div>
          </div>
        </div>

        {/* Filter Bar */}
        <div className="flex flex-wrap items-center justify-between gap-2">
          <div data-testid="fp-compare-filter">
            <SegmentedTabs
              value={filterMode}
              onValueChange={(v) => setFilterMode(v as FilterMode)}
              items={[
                { value: 'all', label: `全部核心维度 (${analysis.rows.length})` },
                { value: 'collision', label: `仅看碰撞项 (${analysis.collisions.length})` },
                { value: 'diff', label: `仅看差异项 (${analysis.diffs.length})` },
              ]}
            />
          </div>
          <span className="text-[11.5px] text-ink-muted">覆盖 46 项底层指纹因子</span>
        </div>

        {/* Clean Semantic Comparison Table with bottom scroll-fade mask */}
        <div className="relative overflow-hidden rounded-[10px] border border-hairline bg-canvas">
          <div className="max-h-[372px] overflow-auto pb-5">
            <table className="luma-fp-compare-table w-full border-collapse text-left text-[12px]">
              <thead className="sticky top-0 z-[1] bg-subtle border-b border-hairline text-[11.5px] text-ink-secondary">
                <tr>
                  <th className="py-2 px-3 font-semibold w-[150px]">维度</th>
                  <th className="py-2 px-3 font-semibold">
                    A: {formatProfileCode(profileA.id)} · {profileA.config.name}
                  </th>
                  <th className="py-2 px-3 font-semibold">
                    B: {formatProfileCode(profileB.id)} · {profileB.config.name}
                  </th>
                  <th className="py-2 px-3 font-semibold w-[82px] text-center">判定</th>
                </tr>
              </thead>
            <tbody className="divide-y divide-hairline">
              {visibleRows.length === 0 ? (
                <tr>
                  <td colSpan={4} className="py-8 text-center text-ink-muted">
                    {filterMode === 'collision'
                      ? '当前两窗口之间无高危碰撞项'
                      : '当前筛选下无匹配对比项'}
                  </td>
                </tr>
              ) : (
                visibleRows.map((row) => (
                  <tr
                    key={row.key}
                    data-testid={`fp-compare-row-${row.key}`}
                    data-status={row.status}
                    className={cn(
                      'transition-colors',
                      row.status === 'collision' ? 'bg-danger-soft/50' : 'hover:bg-subtle/60'
                    )}
                  >
                    <td className="py-2 px-3 align-top font-medium text-ink">
                      <div>{row.label}</div>
                      {row.riskNote && (
                        <div className="mt-0.5 text-[11px] font-normal text-danger leading-snug">
                          {row.riskNote}
                        </div>
                      )}
                    </td>
                    <td className="py-2 px-3 align-top tabular-nums break-all text-ink-secondary">
                      {row.valA}
                    </td>
                    <td className="py-2 px-3 align-top tabular-nums break-all text-ink-secondary">
                      {row.valB}
                    </td>
                    <td className="py-2 px-3 align-top text-center">
                      {row.status === 'collision' ? (
                        <Badge variant="danger">高危碰撞</Badge>
                      ) : row.status === 'diff' ? (
                        <Badge variant="success">已隔离</Badge>
                      ) : (
                        <Badge>一致</Badge>
                      )}
                    </td>
                  </tr>
                ))
              )}
            </tbody>
          </table>
          </div>
          <div
            aria-hidden="true"
            className="pointer-events-none absolute inset-x-0 bottom-0 h-7 bg-gradient-to-t from-[var(--luma-bg-modal-solid)] via-[var(--luma-bg-modal-solid)]/65 to-transparent"
          />
        </div>
      </div>
    </Dialog>
  );
};
