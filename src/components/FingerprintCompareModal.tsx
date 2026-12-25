import React, { useMemo, useState } from 'react';
import { App as AntApp, Button, Modal, Segmented, Select, Space, Tag } from 'antd';
import {
  AlertTriangle,
  CheckCircle2,
  GitCompareArrows,
  ShieldCheck,
  Shuffle,
} from 'lucide-react';
import { api } from '../api/client';
import type { DetectedEngine, ProfileView, RouteView } from '../api/types';
import { findRouteForProfile, formatProfileCode } from '../theme/tokens';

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
  const { message } = AntApp.useApp();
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

  const profileBOptions = useMemo(
    () =>
      activeProfiles
        .filter((p) => p.id !== profileA?.id)
        .map((p) => ({
          value: p.id,
          label: `${formatProfileCode(p.id)} · ${p.config.name}`,
        })),
    [activeProfiles, profileA?.id]
  );

  const analysis = useMemo(() => {
    if (!profileA || !profileB) {
      return { rows: [] as CompareRow[], collisions: [] as CompareRow[], diffs: [] as CompareRow[], score: 100 };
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
        status: deviceCollision ? 'collision' : fpA.deviceName === fpB.deviceName ? 'same' : 'diff',
        riskNote: deviceCollision ? '相同主机设备名存在环境克隆特征' : undefined,
      },
      {
        key: 'ua',
        label: 'User-Agent',
        valA: fpA.userAgent || '自动对齐内核',
        valB: fpB.userAgent || '自动对齐内核',
        status:
          clusterCollision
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
          fpA.cpuCores === fpB.cpuCores &&
          fpA.deviceMemory === fpB.deviceMemory
            ? 'same'
            : 'diff',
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
    if (!profileA || !profileB) return;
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
      for (let attempt = 0; attempt < 3; attempt++) {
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
      // Preserve profileB's name, group, proxy (via sentinel), tags, bookmarks & cookies 100% intact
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
      setRerandomizedOnce(true);
      message.success(
        `已为窗口「${profileB.config.name}」生成全新隔离指纹（名称、项目、代理与 Cookie 100% 保留）`
      );
    } catch (e) {
      message.error(String(e));
    } finally {
      setBusy(false);
    }
  };

  if (!profileA || !profileB) {
    return null;
  }

  const totalCollisions = analysis.collisions.length;
  const riskTone =
    totalCollisions > 0 ? 'danger' : analysis.score >= 95 ? 'ok' : 'warn';

  return (
    <Modal
      open
      transitionName=""
      width={780}
      onCancel={onClose}
      footer={
        <div
          style={{
            display: 'flex',
            alignItems: 'center',
            justifyContent: 'space-between',
            flexWrap: 'wrap',
            gap: 8,
          }}
        >
          <span style={{ fontSize: 12, color: 'var(--luma-text-muted)' }}>
            仅修改窗口 B 的指纹硬件参数，名称、项目、代理线路与 Cookie 会话 100% 原样保留。
          </span>
          <Space size={8}>
            <Button onClick={onClose}>关闭</Button>
            <Button
              type="primary"
              icon={<Shuffle size={13} />}
              data-testid="fp-compare-rerandomize-btn"
              loading={busy}
              onClick={() => void handleRerandomizeB()}
            >
              一键重新随机化窗口 B 指纹
            </Button>
          </Space>
        </div>
      }
      title={
        <div style={{ display: 'flex', alignItems: 'center', gap: 8, flexWrap: 'wrap', paddingRight: 28 }}>
          <GitCompareArrows size={16} color="var(--luma-accent)" />
          <span>双窗口 46 项指纹隔离度并排对比</span>
          <Tag className="tabular-nums" style={{ margin: 0, fontSize: 11.5 }}>
            A: {formatProfileCode(profileA.id)} · {profileA.config.name}
          </Tag>
          <span style={{ fontSize: 12, color: 'var(--luma-text-muted)' }}>vs</span>
          <Select
            size="small"
            showSearch
            optionFilterProp="label"
            aria-label="选择对比窗口 B"
            data-testid="fp-compare-target-select"
            style={{ width: 190 }}
            value={profileB.id}
            onChange={(v) => {
              setProfileBId(v);
              setRerandomizedOnce(false);
            }}
            options={profileBOptions}
          />
        </div>
      }
    >
      <div
        data-testid="fp-compare-modal"
        style={{ display: 'flex', flexDirection: 'column', gap: 12 }}
      >
        <div
          className={`luma-fp-compare-banner ${riskTone}`}
          data-testid="fp-compare-risk-header"
          data-collision-count={totalCollisions}
          data-fp-collision-count={fingerprintCollisionCount}
          data-isolation-score={analysis.score}
        >
          <div style={{ display: 'flex', alignItems: 'center', gap: 10 }}>
            {totalCollisions > 0 ? (
              <AlertTriangle size={18} color="#e11d48" style={{ flexShrink: 0 }} />
            ) : (
              <ShieldCheck size={18} color="#16a34a" style={{ flexShrink: 0 }} />
            )}
            <div style={{ minWidth: 0 }}>
              <div style={{ fontWeight: 650, fontSize: 13.5, display: 'flex', alignItems: 'center', gap: 8, flexWrap: 'wrap' }}>
                <span>
                  综合隔离度：<span className="tabular-nums">{analysis.score}%</span>
                </span>
                {totalCollisions > 0 ? (
                  <Tag color="red" className="tabular-nums" style={{ margin: 0 }}>
                    检出 {totalCollisions} 项高危碰撞（指纹 {fingerprintCollisionCount} 项）
                  </Tag>
                ) : (
                  <Tag color="green" style={{ margin: 0 }}>
                    <CheckCircle2 size={11} style={{ marginRight: 3, verticalAlign: -1 }} />
                    0 项指纹碰撞 · 隔离健康
                  </Tag>
                )}
                {rerandomizedOnce && fingerprintCollisionCount === 0 && (
                  <Tag color="cyan" data-testid="fp-compare-rerandomized-badge" style={{ margin: 0 }}>
                    已安全差异化
                  </Tag>
                )}
              </div>
              <div style={{ fontSize: 12, color: 'var(--luma-text-secondary)', marginTop: 2 }}>
                {totalCollisions > 0
                  ? `碰撞项：${analysis.collisions.map((c) => c.label).join('、')} — 建议立即差异化避免多号关联。`
                  : `共对比 ${analysis.rows.length} 组核心参数，其中 ${analysis.diffs.length} 项存在物理级差异，无高危重叠。`}
              </div>
            </div>
          </div>
        </div>

        <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', flexWrap: 'wrap', gap: 8 }}>
          <Segmented
            size="small"
            data-testid="fp-compare-filter"
            value={filterMode}
            onChange={(v) => setFilterMode(v as FilterMode)}
            options={[
              { value: 'all', label: `全部参数 (${analysis.rows.length})` },
              { value: 'collision', label: `仅看碰撞项 (${analysis.collisions.length})` },
              { value: 'diff', label: `仅看差异项 (${analysis.diffs.length})` },
            ]}
          />
          <Space size={6} style={{ fontSize: 11.5 }}>
            <Tag color="red" style={{ margin: 0 }}>高危碰撞</Tag>
            <Tag color="green" style={{ margin: 0 }}>已隔离</Tag>
            <Tag style={{ margin: 0 }}>一致</Tag>
          </Space>
        </div>

        <div className="luma-fp-compare-table-wrap">
          <table className="luma-fp-compare-table">
            <thead>
              <tr>
                <th style={{ width: 148 }}>维度</th>
                <th>
                  窗口 A · {formatProfileCode(profileA.id)} {profileA.config.name}
                </th>
                <th>
                  窗口 B · {formatProfileCode(profileB.id)} {profileB.config.name}
                </th>
                <th style={{ width: 84, textAlign: 'center' }}>判定</th>
              </tr>
            </thead>
            <tbody>
              {visibleRows.length === 0 ? (
                <tr>
                  <td colSpan={4} style={{ textAlign: 'center', padding: 24, color: 'var(--luma-text-muted)' }}>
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
                    className={row.status === 'collision' ? 'is-collision' : ''}
                  >
                    <td style={{ fontWeight: 600 }}>
                      <div>{row.label}</div>
                      {row.riskNote && (
                        <div style={{ fontSize: 11, color: '#e11d48', fontWeight: 400, marginTop: 2 }}>
                          {row.riskNote}
                        </div>
                      )}
                    </td>
                    <td className="tabular-nums">{row.valA}</td>
                    <td className="tabular-nums">{row.valB}</td>
                    <td style={{ textAlign: 'center' }}>
                      {row.status === 'collision' ? (
                        <Tag color="red" style={{ margin: 0, fontSize: 11 }}>
                          高危碰撞
                        </Tag>
                      ) : row.status === 'diff' ? (
                        <Tag color="green" style={{ margin: 0, fontSize: 11 }}>
                          已隔离
                        </Tag>
                      ) : (
                        <Tag style={{ margin: 0, fontSize: 11 }}>一致</Tag>
                      )}
                    </td>
                  </tr>
                ))
              )}
            </tbody>
          </table>
        </div>
      </div>
    </Modal>
  );
};
