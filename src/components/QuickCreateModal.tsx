import { useRequests } from '../runtime/useRequests';
import React, { useEffect, useMemo, useState } from 'react';
import {
  ArrowRight,
  Check,
  Globe,
  Play,
  Shield,
  ShoppingBag,
  SlidersHorizontal,
  Sparkles,
  Users,
  Video,
  Wifi,
  Zap,
} from 'lucide-react';
import { api } from '../api/client';
import type { FingerprintConfig } from '../api/types';
import { cn } from '../lib/cn';
import { useAppStore } from '../store/useAppStore';
import { Badge, Button, Dialog, Input, Select, Separator, toast } from './ui';

type ScenePresetId = 'amazon' | 'tiktok' | 'social' | 'anonymous';
type ProxyStrategy = 'direct' | 'fastest' | 'specific';

interface ScenePresetDef {
  id: ScenePresetId;
  title: string;
  desc: string;
  badge: string;
  os: FingerprintConfig['os'];
  runtime: 'chromium' | 'camoucat';
  timezone: string;
  languages: string[];
  webrtc: FingerprintConfig['webrtc'];
  icon: React.ReactNode;
}

const SCENE_PRESETS: ScenePresetDef[] = [
  {
    id: 'amazon',
    title: '跨境电商店铺',
    desc: 'Win11 · 稳定桌面硬件 · 美西环境',
    badge: 'Amazon / Shopify',
    os: 'windows',
    runtime: 'chromium',
    timezone: 'America/Los_Angeles',
    languages: ['en-US', 'en'],
    webrtc: 'disabled',
    icon: <ShoppingBag className="h-4 w-4" />,
  },
  {
    id: 'tiktok',
    title: '短视频与直播',
    desc: 'macOS · 高清屏 · 媒体独立噪点',
    badge: 'TikTok / YouTube',
    os: 'macos',
    runtime: 'chromium',
    timezone: 'America/New_York',
    languages: ['en-US', 'en'],
    webrtc: 'disabled',
    icon: <Video className="h-4 w-4" />,
  },
  {
    id: 'social',
    title: '社媒多号矩阵',
    desc: 'Win11 · 轻量化隔离 · 东京时区',
    badge: 'X / Meta / TG',
    os: 'windows',
    runtime: 'chromium',
    timezone: 'Asia/Tokyo',
    languages: ['ja-JP', 'ja', 'en-US'],
    webrtc: 'disabled',
    icon: <Users className="h-4 w-4" />,
  },
  {
    id: 'anonymous',
    title: '高隐私防关联',
    desc: 'C++ 防指纹核 · 严控端口与 WebRTC',
    badge: '高强度隔离',
    os: 'windows',
    runtime: 'chromium',
    timezone: 'Europe/London',
    languages: ['en-GB', 'en'],
    webrtc: 'disabled',
    icon: <Shield className="h-4 w-4" />,
  },
];

export const QuickCreateModal: React.FC = () => {
  const open = useAppStore((s) => s.quickCreateOpen);
  const bootstrap = useAppStore((s) => s.bootstrap);
  const setQuickCreateOpen = useAppStore((s) => s.setQuickCreateOpen);
  const openCreateProfile = useAppStore((s) => s.openCreateProfile);
  const refreshState = useAppStore((s) => s.refreshState);
  const setPage = useAppStore((s) => s.setPage);

  const profiles = bootstrap?.profiles ?? [];
  const routes = bootstrap?.routes ?? [];
  const projects = bootstrap?.projects ?? [];
  const prefs = bootstrap?.prefs;

  const [name, setName] = useState('');
  const [project, setProject] = useState<string>('__default__');
  const [presetId, setPresetId] = useState<ScenePresetId>('amazon');
  const [proxyStrategy, setProxyStrategy] = useState<ProxyStrategy>('direct');
  const [selectedRouteId, setSelectedRouteId] = useState<string>('');
  const [submitting, setSubmitting] = useState<'create' | 'open' | null>(null);

  const healthyRoutes = useMemo(
    () =>
      routes
        .filter((r) => !r.lastError)
        .sort((a, b) => (a.lastLatencyMs ?? 99999) - (b.lastLatencyMs ?? 99999)),
    [routes]
  );

  const requests = useRequests(open);
  const fastestRoute = healthyRoutes[0] ?? null;

  // Live route health may change while the user types. Seed the form only on open.
  useEffect(() => {
    if (!open) return;
    setName('');
    setProject('__default__');
    setPresetId('amazon');
    setProxyStrategy(fastestRoute ? 'fastest' : 'direct');
    setSelectedRouteId(fastestRoute?.id ?? routes[0]?.id ?? '');
  }, [open]);

  const projectOptions = useMemo(() => {
    const base = [{ value: '__default__', label: '默认项目' }];
    for (const pr of projects) {
      if (!pr.name) continue;
      base.push({
        value: pr.name,
        label: `${pr.favorite ? '★ ' : ''}${pr.label}`,
      });
    }
    return base;
  }, [projects]);

  const routeOptions = useMemo(
    () =>
      routes.map((r) => ({
        value: r.id,
        label: `${r.name} · ${r.addressDisplay}${r.lastLatencyMs ? ` (${r.lastLatencyMs}ms)` : r.lastError ? ' [异常]' : ''}`,
      })),
    [routes]
  );

  const handleSubmit = async (openAfter: boolean) => {
    if (!prefs || submitting) return;
    const chosenRouteId = proxyStrategy === 'fastest' ? fastestRoute?.id
      : proxyStrategy === 'specific' ? selectedRouteId : '';
    if (proxyStrategy !== 'direct' && !routes.some((r) => r.id === chosenRouteId)) {
      toast.warning('所选代理已不可用，请重新选择线路或切换为直连');
      return;
    }
    const current = requests.begin();
    const preset = SCENE_PRESETS.find((p) => p.id === presetId) ?? SCENE_PRESETS[0];
    setSubmitting(openAfter ? 'open' : 'create');
    try {
      const cr = bootstrap?.detectedEngines.find((e) => e.family === 'chromium' && e.available);
      const major = cr?.version?.split('.')[0] || undefined;
      const baseFp = await api.generateFingerprint(preset.os, undefined, 'all', major);
      if (!current()) return;
      const nextIndex = profiles.length + 1;
      const finalName = name.trim() || `${preset.title} ${String(nextIndex).padStart(2, '0')}`;
      const chosenGroup = project === '__default__' ? '' : project;

      const fp: FingerprintConfig = {
        ...baseFp,
        timezone: preset.timezone,
        timezoneMode: 'custom',
        languages: preset.languages,
        languageMode: 'custom',
        webrtc: preset.webrtc,
        portScanProtection: true,
      };

      const saved = await api.saveProfile(
        0,
        {
          ...prefs.quick,
          name: finalName,
          group: chosenGroup,
          runtime: prefs.defaultEngine || preset.runtime,
          proxy: '',
          fingerprint: fp,
        },
        1
      );

      const createdProfileId = saved?.[0];

      if (createdProfileId && chosenRouteId) {
        await api.assignProxiesToProfiles([createdProfileId], [chosenRouteId], false, true);
      }

      await refreshState();
      if (!current()) return;
      setQuickCreateOpen(false);
      setPage('windows');

      if (openAfter && createdProfileId) {
        await api.openProfile(createdProfileId);
        toast.success(`已创建并正在启动「${finalName}」`);
      } else {
        toast.success(`已创建隔离窗口「${finalName}」`);
      }
    } catch (e) {
      toast.error(String(e));
    } finally {
      setSubmitting(null);
    }
  };

  return (
    <Dialog
      open={open}
      onOpenChange={(next) => {
        if (!submitting) setQuickCreateOpen(next);
      }}
      width={560}
      data-testid="quick-create-modal"
      title={
        <div className="flex items-center gap-2">
          <Zap className="h-4 w-4 text-accent shrink-0" />
          <span>3 秒快速创建窗口</span>
        </div>
      }
      description="选好业务场景与出口策略即可创建独立 46 项指纹环境，随时可展开完整配置。"
      footer={
        <div className="flex w-full flex-wrap items-center justify-between gap-2">
          <button
            type="button"
            data-testid="quick-create-advanced-link"
            data-preload="create"
            onClick={() => openCreateProfile()}
            className="inline-flex items-center gap-1 text-[12px] font-medium text-accent hover:underline cursor-pointer"
          >
            <SlidersHorizontal className="h-3.5 w-3.5" />
            <span>展开全部 46 项高级指纹配置</span>
            <ArrowRight className="h-3 w-3" />
          </button>
          <div className="flex items-center gap-2">
            <Button
              variant="outline"
              data-testid="quick-create-only-btn"
              loading={submitting === 'create'}
              disabled={submitting !== null && submitting !== 'create'}
              onClick={() => void handleSubmit(false)}
            >
              仅创建
            </Button>
            <Button
              variant="primary"
              data-testid="quick-create-open-btn"
              loading={submitting === 'open'}
              disabled={submitting !== null && submitting !== 'open'}
              onClick={() => void handleSubmit(true)}
            >
              <Play className="h-3.5 w-3.5" />
              <span>创建并打开</span>
            </Button>
          </div>
        </div>
      }
    >
      <div className="flex flex-col gap-4">
        {/* Name + Project */}
        <div className="grid grid-cols-1 sm:grid-cols-3 gap-3">
          <div className="sm:col-span-2 flex flex-col gap-1.5">
            <label htmlFor="qc-name" className="text-[12px] font-medium text-ink">
              窗口名称
            </label>
            <Input
              id="qc-name"
              autoFocus
              data-testid="quick-create-name-input"
              placeholder="留空自动编号，例如：日本旗舰主店 02"
              value={name}
              onChange={(e) => setName(e.target.value)}
              onKeyDown={(e) => {
                if (e.key === 'Enter' && !submitting) void handleSubmit(false);
              }}
            />
          </div>
          <div className="flex flex-col gap-1.5">
            <label className="text-[12px] font-medium text-ink">所属项目</label>
            <Select
              aria-label="所属项目"
              data-testid="quick-create-project-select"
              className="w-full"
              value={project}
              onValueChange={(v) => setProject(v || '__default__')}
              options={projectOptions}
            />
          </div>
        </div>

        <Separator />

        {/* 4 Scene Presets (Borderless tonal tiles matching ProfileEditorPage) */}
        <div className="flex flex-col gap-2">
          <div className="flex items-center justify-between gap-2">
            <span className="text-[12.5px] font-semibold text-ink">业务场景预设</span>
            <span className="text-[11.5px] text-ink-muted">自动匹配系统、硬件与抗检测矩阵</span>
          </div>
          <div className="grid grid-cols-2 gap-2.5">
            {SCENE_PRESETS.map((preset) => {
              const active = presetId === preset.id;
              return (
                <button
                  key={preset.id}
                  type="button"
                  data-testid={`quick-preset-${preset.id}`}
                  data-active={active ? '1' : '0'}
                  onClick={() => setPresetId(preset.id)}
                  className={cn(
                    'flex flex-col gap-1.5 rounded-[10px] border p-3 text-left transition-colors cursor-pointer',
                    active
                      ? 'border-accent bg-accent-soft'
                      : 'border-transparent bg-subtle/60 hover:bg-hover'
                  )}
                >
                  <div className="flex items-center justify-between gap-2">
                    <div className="flex items-center gap-2 min-w-0">
                      <span className={cn('shrink-0', active ? 'text-accent' : 'text-ink-secondary')}>
                        {preset.icon}
                      </span>
                      <span className="text-[12.5px] font-semibold text-ink truncate">
                        {preset.title}
                      </span>
                    </div>
                    <span
                      className={cn(
                        'inline-flex h-4 w-4 shrink-0 items-center justify-center rounded-full',
                        active ? 'bg-accent text-white' : 'border border-strong bg-canvas'
                      )}
                    >
                      {active && <Check className="h-2.5 w-2.5" strokeWidth={3} />}
                    </span>
                  </div>
                  <div className="text-[11.5px] text-ink-secondary leading-relaxed">
                    {preset.desc}
                  </div>
                </button>
              );
            })}
          </div>
        </div>

        <Separator />

        {/* Proxy Strategy */}
        <div className="flex flex-col gap-2">
          <div className="flex items-center justify-between gap-2">
            <span className="text-[12.5px] font-semibold text-ink">代理出口策略</span>
            {fastestRoute && proxyStrategy === 'fastest' && (
              <Badge variant="success" className="tabular-nums">
                推荐：{fastestRoute.name}
                {fastestRoute.lastLatencyMs ? ` · ${fastestRoute.lastLatencyMs}ms` : ''}
              </Badge>
            )}
          </div>
          <div className="grid grid-cols-3 gap-2">
            {(
              [
                {
                  id: 'direct' as const,
                  label: '本机网络',
                  sub: '自动跟随系统代理',
                  icon: <Wifi className="h-3.5 w-3.5" />,
                  disabled: false,
                },
                {
                  id: 'fastest' as const,
                  label: '最快健康代理',
                  sub: fastestRoute ? `${fastestRoute.countryCode || '可用'} · 优选` : '暂无健康线路',
                  icon: <Sparkles className="h-3.5 w-3.5" />,
                  disabled: !fastestRoute,
                },
                {
                  id: 'specific' as const,
                  label: '指定线路',
                  sub: routes.length > 0 ? `共 ${routes.length} 条可选` : '代理库为空',
                  icon: <Globe className="h-3.5 w-3.5" />,
                  disabled: routes.length === 0,
                },
              ] as const
            ).map((opt) => {
              const active = proxyStrategy === opt.id;
              return (
                <button
                  key={opt.id}
                  type="button"
                  disabled={opt.disabled}
                  data-testid={`quick-proxy-mode-${opt.id}`}
                  onClick={() => setProxyStrategy(opt.id)}
                  className={cn(
                    'flex flex-col gap-1 rounded-[10px] border px-3 py-2.5 text-left transition-colors',
                    opt.disabled
                      ? 'opacity-45 cursor-not-allowed border-transparent bg-subtle/50'
                      : active
                        ? 'border-accent bg-accent-soft cursor-pointer'
                        : 'border-transparent bg-subtle/60 hover:bg-hover cursor-pointer'
                  )}
                >
                  <div className="flex items-center gap-1.5 text-[12px] font-semibold text-ink">
                    <span className={active ? 'text-accent' : 'text-ink-muted'}>{opt.icon}</span>
                    <span>{opt.label}</span>
                  </div>
                  <div className="text-[11.5px] text-ink-muted truncate">{opt.sub}</div>
                </button>
              );
            })}
          </div>
          {proxyStrategy === 'specific' && routes.length > 0 && (
            <Select
              aria-label="选择指定代理线路"
              data-testid="quick-proxy-route-select"
              className="w-full"
              placeholder="选择一条代理 IP 线路"
              value={selectedRouteId || null}
              onValueChange={(v) => setSelectedRouteId(v || '')}
              options={routeOptions}
            />
          )}
        </div>
      </div>
    </Dialog>
  );
};
