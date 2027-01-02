import React, { useMemo, useState } from 'react';
import { Copy, ShieldCheck } from 'lucide-react';
import { api, isTauriRuntime } from '../../api/client';
import { flagshipApi } from '../../api/flagshipClient';
import { cn } from '../../lib/cn';
import { useFields } from '../../store/bootstrap/selectors';
import { useAppStore } from '../../store/useAppStore';
import {
  findRouteForProfile,
  formatProfileCode,
  formatTimestamp,
  resolveActualKernelMeta,
} from '../../theme/tokens';
import { Badge, Button, Popover, Separator, toast } from '../ui';
import type { DrawerProps } from './types';
import { PhoneSync } from './PhoneSync';
import { Snapshots } from './Snapshots';

function AuditScore({ profile, runningSession }: DrawerProps) {
  const [score, setScore] = useState<number>();
  const [auditing, setAuditing] = useState(false);
  const audit = async () => {
    setAuditing(true);
    try {
      const report = await api.auditProfileEnvironment(profile.id, null, !!runningSession);
      setScore(report.score);
    } catch (e) {
      toast.error(String(e));
    } finally {
      setAuditing(false);
    }
  };
  return (
    <Button
      size="xs"
      variant="soft"
      data-testid="drawer-audit-score"
      title={runningSession ? '检查当前配置和运行环境' : '检查已保存的配置'}
      loading={auditing}
      onClick={() => void audit()}
    >
      {score == null ? '体检打分' : `${score}/100`}
    </Button>
  );
}

export function Overview({ profile, runningSession }: DrawerProps) {
  const bootstrap = useFields('routes', 'detectedEngines');
  const setInspectorProfileId = useAppStore((s) => s.setInspectorProfileId);
  const setPage = useAppStore((s) => s.setPage);
  const refreshState = useAppStore((s) => s.refreshState);
  const [clearCacheConfirmOpen, setClearCacheConfirmOpen] = useState(false);
  const [aligning, setAligning] = useState(false);
  const matchedRoute = useMemo(
    () => (profile && bootstrap ? findRouteForProfile(profile, bootstrap.routes) : null),
    [bootstrap, profile]
  );

  const fp = profile.config.fingerprint;
  const kernelMeta = resolveActualKernelMeta(
    profile.config.runtime,
    bootstrap?.detectedEngines,
    fp.browserVersion,
    fp.userAgentMode
  );
  const activeEngineMajor = (
    bootstrap?.detectedEngines.find(
      (e) => e.family === (profile.config.runtime === 'camoucat' ? 'camoucat' : 'chromium')
    )?.version || ''
  ).split('.')[0];
  const hasVersionMismatch = Boolean(
    activeEngineMajor &&
      fp.browserVersion &&
      fp.browserVersion !== activeEngineMajor &&
      profile.config.runtime === 'chromium'
  );

  const handleAlignKernelVersion = async () => {
    if (!activeEngineMajor) return;
    try {
      const alignedFp = await api.generateFingerprint(fp.os, fp, 'ua', activeEngineMajor);
      await api.saveProfile(
        profile.id,
        {
          ...profile.config,
          fingerprint: {
            ...(alignedFp || fp),
            browserVersion: activeEngineMajor,
            userAgentMode: 'auto',
          },
        },
        1
      );
      await refreshState();
      toast.success(`已将窗口内核主版本与 UA 对齐至 v${activeEngineMajor}`);
    } catch (e) {
      toast.error(String(e));
    }
  };

  const handleSyncGeo = async () => {
    setAligning(true);
    try {
      const report = await flagshipApi.alignProfileGeo(profile.id, true);
      if (!report.changedFields.length) {
        toast.info('当前地区设置已与代理出口一致');
        return;
      }
      await refreshState();
      toast.success(`已同步 ${report.timezone} · ${report.languages[0]}，已保存快照${runningSession ? '，下次启动生效' : ''}`);
    } catch (e) {
      toast.error(String(e));
    } finally {
      setAligning(false);
    }
  };

  const specRows: Array<{ label: string; value: React.ReactNode; full?: boolean }> = [
    { label: '操作系统', value: `${fp.os.toUpperCase()} ${fp.osVersion}` },
    { label: '内核主版本', value: `v${fp.browserVersion}` },
    { label: '时区', value: fp.timezone || fp.timezoneMode },
    { label: '语言', value: fp.languages.join(', ') || fp.languageMode },
    {
      label: '屏幕分辨率',
      value: (
        <span className="tabular-nums">
          {fp.screenWidth} × {fp.screenHeight} ({fp.devicePixelRatio}x)
        </span>
      ),
    },
    {
      label: '硬件规格',
      value: (
        <span className="tabular-nums">
          {fp.cpuCores} 核 / {fp.deviceMemory} GB
        </span>
      ),
    },
    { label: 'WebRTC 策略', value: fp.webrtc },
    {
      label: '抗检测噪点',
      value: `Canvas:${fp.canvas} · Audio:${fp.audio} · Rects:${fp.clientRects}`,
    },
    {
      label: 'WebGL 显卡',
      full: true,
      value: kernelMeta.isFingerprintPatched
        ? fp.webglImage === 'real' && fp.webglMetadata === 'real'
          ? '宿主机真实 GPU 直通（C++ 未开启 WebGL 噪点）'
          : `C++ 底层真实硬件 GPU + 确定性噪点（seed ${fp.seed}，杜绝假显卡字符串与扩展参数矛盾）`
        : `${fp.webglVendor} / ${fp.webglRenderer}`,
    },
    {
      label: 'User-Agent',
      full: true,
      value: (
        <span className="luma-selectable text-[11.5px] text-ink-secondary break-words leading-relaxed">
          {fp.userAgent}
        </span>
      ),
    },
    {
      label: '设备名 / MAC',
      full: true,
      value: (
        <span className="tabular-nums">
          {fp.deviceName || '—'} · {fp.macAddress || '—'} · 端口扫描保护：
          {fp.portScanProtection ? '开启' : '关闭'}
        </span>
      ),
    },
    {
      label: '最后打开 / 创建',
      full: true,
      value: (
        <span className="tabular-nums">
          {formatTimestamp(profile.lastUsed)} / {formatTimestamp(profile.created)}
        </span>
      ),
    },
  ];

  const auditItems = [
    {
      ok: kernelMeta.isFingerprintPatched,
      warn: false,
      label: kernelMeta.isFingerprintPatched ? 'C++ 底层指纹核' : 'CDP + Stealth 模式',
    },
    {
      ok: !hasVersionMismatch,
      warn: hasVersionMismatch,
      label: hasVersionMismatch
        ? `版本撕裂：配置 v${fp.browserVersion} ≠ 实机 v${activeEngineMajor}`
        : `UA / Client Hints 对齐 v${fp.browserVersion}`,
    },
    {
      ok: fp.webrtc !== 'real',
      warn: fp.webrtc === 'real',
      label: fp.webrtc !== 'real' ? 'WebRTC 防泄漏已启用' : 'WebRTC 真实直连',
    },
    {
      ok: fp.timezoneMode !== 'system',
      warn: false,
      label: fp.timezoneMode !== 'system' ? `时区隔离 ${fp.timezone}` : '跟随本机时区',
    },
    {
      ok: fp.portScanProtection,
      warn: false,
      label: fp.portScanProtection ? '本机端口扫描防护' : '端口防护关闭',
    },
  ];

  return (
    <div className="flex flex-col gap-4 pb-2">
      {/* 1. Kernel Hero Summary (Borderless tonal well) */}
      <div className="rounded-[10px] bg-subtle/60 p-3.5 flex flex-col gap-2.5">
        <div className="flex items-start justify-between gap-2 flex-wrap">
          <div className="min-w-0">
            <div className="text-[11.5px] text-ink-muted">当前实际解析的独立内核</div>
            <div
              data-testid="drawer-kernel-title"
              className="mt-1 flex flex-wrap items-center gap-1.5 text-[13.5px] font-semibold text-ink"
            >
              <span>{runningSession?.engineLabel || kernelMeta.title}</span>
              <Badge variant={kernelMeta.isFingerprintPatched ? 'success' : 'accent'}>
                {kernelMeta.modeTag}
              </Badge>
              {runningSession?.launchMs ? (
                <Badge variant="accent" data-testid="drawer-launch-ms" className="tabular-nums">
                  就绪耗时 {runningSession.launchMs} ms
                </Badge>
              ) : null}
            </div>
            {!kernelMeta.isFingerprintPatched && profile.config.runtime === 'chromium' && (
              <button
                type="button"
                onClick={() => {
                  setInspectorProfileId(null);
                  setPage('kernels');
                }}
                className="mt-1 text-[11.5px] font-medium text-accent hover:underline cursor-pointer"
              >
                去内核中心安装 Fingerprint-Chromium C++ 指纹核 →
              </button>
            )}
          </div>

          <div className="flex flex-wrap items-center gap-1.5">
            <Button
              size="xs"
              variant="outline"
              data-testid="drawer-copy-summary-btn"
              onClick={async () => {
                const proxyInfo = profile.proxyDisplay
                  ? `${profile.proxyDisplay}${
                      matchedRoute?.lastIp
                        ? ` (${matchedRoute.countryCode || ''} ${matchedRoute.lastIp})`
                        : ''
                    }`
                  : '直连网络';
                const summary = `${formatProfileCode(profile.id)} | ${
                  profile.config.name
                } | ${fp.os.toUpperCase()} Cr${fp.browserVersion} | ${proxyInfo}`;
                try {
                  if (isTauriRuntime()) {
                    await api.copyToClipboard(summary);
                  } else if (navigator.clipboard) {
                    await navigator.clipboard.writeText(summary);
                  }
                  toast.success('已复制脱敏窗口摘要');
                } catch (e) {
                  toast.error(String(e));
                }
              }}
            >
              <Copy className="h-3 w-3" />
              <span>复制摘要</span>
            </Button>
            {runningSession?.cdpPort && (
              <Button
                size="xs"
                variant="outline"
                data-testid="drawer-copy-cdp-btn"
                onClick={async () => {
                  const cdpUrl = `http://127.0.0.1:${runningSession.cdpPort}`;
                  try {
                    if (isTauriRuntime()) {
                      await api.copyToClipboard(cdpUrl);
                    } else if (navigator.clipboard) {
                      await navigator.clipboard.writeText(cdpUrl);
                    }
                    toast.success(`已复制 CDP 地址 ${cdpUrl}`);
                  } catch (e) {
                    toast.error(String(e));
                  }
                }}
              >
                <Copy className="h-3 w-3" />
                <span>复制 CDP</span>
              </Button>
            )}
            <Popover
              open={clearCacheConfirmOpen}
              onOpenChange={setClearCacheConfirmOpen}
              align="end"
              trigger={
                <Button size="xs" variant="outline">
                  清理缓存
                </Button>
              }
              content={
                <div style={{ width: 220 }} className="flex flex-col gap-2">
                  <div className="text-[12.5px] font-semibold text-ink">清理本地缓存？</div>
                  <div className="text-[11.5px] text-ink-secondary leading-relaxed">
                    保留账号配置与 Cookie，仅释放浏览器临时缓存文件。
                  </div>
                  <div className="flex justify-end gap-1.5 pt-1">
                    <Button
                      size="xs"
                      variant="outline"
                      onClick={() => setClearCacheConfirmOpen(false)}
                    >
                      取消
                    </Button>
                    <Button
                      size="xs"
                      variant="primary"
                      onClick={async () => {
                        setClearCacheConfirmOpen(false);
                        try {
                          await api.clearProfileData(profile.id, false);
                          toast.success('已清理窗口缓存');
                        } catch (e) {
                          toast.error(String(e));
                        }
                      }}
                    >
                      确认清理
                    </Button>
                  </div>
                </div>
              }
            />
          </div>
        </div>
      </div>

      {/* 2. Anti-detect Consistency Audit (Calm canvas-native checklist, zero badge clutter) */}
      <div data-testid="drawer-antidetect-audit" className="flex flex-col gap-2.5">
        <div className="flex items-center justify-between gap-2">
          <span className="inline-flex items-center gap-1.5 text-[12.5px] font-semibold text-ink">
            <ShieldCheck
              className={cn('h-3.5 w-3.5', hasVersionMismatch ? 'text-warning' : 'text-success')}
            />
            <span>防关联一致性体检</span>
            <AuditScore
              key={`${profile.syncRevision}-${runningSession?.pid}`}
              profile={profile}
              runningSession={runningSession}
            />
          </span>
          <div className="flex flex-wrap gap-1.5">
            {hasVersionMismatch && !runningSession && (
              <Button size="xs" variant="accent" onClick={() => void handleAlignKernelVersion()}>
                一键对齐 v{activeEngineMajor}
              </Button>
            )}
            <Button
              size="xs"
              variant="outline"
              data-testid="drawer-align-geo"
              loading={aligning}
              disabled={!profile.config.proxy || aligning}
              title={profile.config.proxy
                ? '无近期缓存时通过代理联网探测。保存快照后同步时区、语言及可用的出口坐标，限制 WebRTC 直连。'
                : '请先为此窗口绑定代理'}
              onClick={() => void handleSyncGeo()}
            >
              按代理校准地理
            </Button>
          </div>
        </div>
        <div className="flex flex-wrap gap-x-4 gap-y-1.5 text-[12px]">
          {auditItems.map((it) => (
            <span
              key={it.label}
              className="inline-flex items-center gap-1.5 text-ink-secondary"
            >
              <span
                className={cn(
                  'h-1.5 w-1.5 shrink-0 rounded-full',
                  it.warn ? 'bg-warning' : it.ok ? 'bg-success' : 'bg-ink-muted'
                )}
              />
              <span className={it.warn ? 'text-warning font-medium' : undefined}>{it.label}</span>
            </span>
          ))}
        </div>
      </div>

      <Separator />

      {/* 3. Phone Sync Tonal Row */}
      <PhoneSync profile={profile} />

      <Separator />

      {/* 4. Clean Canvas-Native Spec Sheet (Zero heavy outer grid box) */}
      <dl className="m-0 grid grid-cols-2 gap-x-6 gap-y-3 text-[12px]">
        {specRows.map((item) => (
          <div
            key={item.label}
            className={cn('flex flex-col gap-0.5 min-w-0', item.full && 'col-span-2')}
          >
            <dt className="text-[11.5px] font-medium text-ink-muted">{item.label}</dt>
            <dd className="m-0 text-ink leading-relaxed break-words">{item.value}</dd>
          </div>
        ))}
        {profile.config.note && (
          <div className="col-span-2 flex flex-col gap-1 rounded-[10px] bg-subtle/50 px-3.5 py-2.5">
            <dt className="text-[11.5px] font-medium text-ink-muted">运营交接备注</dt>
            <dd
              data-testid="drawer-profile-note"
              className="m-0 luma-selectable whitespace-pre-wrap text-[12.5px] leading-relaxed text-ink"
            >
              {profile.config.note}
            </dd>
          </div>
        )}
      </dl>

      <Separator />

      {/* 5. Time Machine Snapshots */}
      <Snapshots profile={profile} />
    </div>
  );
}
