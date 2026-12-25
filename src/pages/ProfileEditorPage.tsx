import React, { useEffect, useMemo, useRef, useState } from 'react';
import {
  Activity,
  AlertTriangle,
  ArrowLeft,
  BookmarkPlus,
  Check,
  CheckCircle2,
  ChevronDown,
  ChevronRight,
  Copy,
  Cpu,
  Dices,
  Download,
  Globe,
  Play,
  Plus,
  Save,
  ShieldCheck,
  Sparkles,
  Upload,
  X,
} from 'lucide-react';
import { api } from '../api/client';
import type { EngineFamily, FingerprintConfig, ProfileConfig } from '../api/types';
import { cn } from '../lib/cn';
import { useAppStore } from '../store/useAppStore';
import { KEEP_PROXY_SENTINEL, resolveActualKernelMeta } from '../theme/tokens';
import {
  auditFingerprintConsistency,
  autoAlignFingerprintConfig,
  parseFingerprintPreset,
  serializeFingerprintPreset,
} from '../utils/fingerprintAudit';
import { OsIcon } from '../components/BrandLogo';
import {
  Badge,
  Button,
  Checkbox,
  Dialog,
  Input,
  Popover,
  SegmentedTabs,
  Select,
  Separator,
  Switch,
  Textarea,
  toast,
} from '../components/ui';

interface ScenePreset {
  id: string;
  label: string;
  os: FingerprintConfig['os'];
  timezone: string;
  languages: string[];
  screenWidth: number;
  screenHeight: number;
  tag: string;
  note: string;
  namePrefix: string;
}

const SCENE_PRESETS: ScenePreset[] = [
  {
    id: 'amazon',
    label: 'Amazon 跨境店铺',
    os: 'windows',
    timezone: 'America/New_York',
    languages: ['en-US', 'en'],
    screenWidth: 1920,
    screenHeight: 1080,
    tag: 'Amazon',
    note: '跨境电商独立运营环境',
    namePrefix: 'Amazon 店铺',
  },
  {
    id: 'tiktok',
    label: 'TikTok 广告投放',
    os: 'macos',
    timezone: 'America/Los_Angeles',
    languages: ['en-US', 'en'],
    screenWidth: 1440,
    screenHeight: 900,
    tag: 'TikTok',
    note: '美区短视频与广告投放',
    namePrefix: 'TikTok 投放',
  },
  {
    id: 'social',
    label: '社媒独立号',
    os: 'windows',
    timezone: 'Asia/Tokyo',
    languages: ['ja-JP', 'ja', 'en-US'],
    screenWidth: 1920,
    screenHeight: 1080,
    tag: 'Social',
    note: '社媒矩阵独立账号',
    namePrefix: '社媒独立号',
  },
  {
    id: 'anon',
    label: '通用匿名防关联',
    os: 'windows',
    timezone: 'Europe/London',
    languages: ['en-GB', 'en'],
    screenWidth: 1536,
    screenHeight: 864,
    tag: 'Private',
    note: '高隔离匿名浏览环境',
    namePrefix: '隐私窗口',
  },
];

const TIMEZONE_PRESETS = [
  'Asia/Tokyo',
  'America/New_York',
  'America/Los_Angeles',
  'America/Chicago',
  'Europe/London',
  'Europe/Berlin',
  'Europe/Paris',
  'Europe/Amsterdam',
  'Asia/Singapore',
  'Asia/Hong_Kong',
  'Asia/Shanghai',
  'Asia/Seoul',
  'Australia/Sydney',
  'America/Toronto',
];

const RESOLUTION_PRESETS = [
  { label: '1920 × 1080 (FHD)', w: 1920, h: 1080 },
  { label: '2560 × 1440 (2K)', w: 2560, h: 1440 },
  { label: '1440 × 900 (Mac)', w: 1440, h: 900 },
  { label: '1536 × 864 (Laptop)', w: 1536, h: 864 },
  { label: '1366 × 768 (HD)', w: 1366, h: 768 },
  { label: '3840 × 2160 (4K)', w: 3840, h: 2160 },
];

/**
 * Masks any proxy string so plaintext proxy credentials NEVER echo into the summary card DOM.
 */
function maskProxyForSummary(raw: string): string {
  const s = raw.trim();
  if (!s) return '直连网络';
  const protoMatch = s.match(/^(socks5|http|https):\/\/(.*)$/i);
  const scheme = (protoMatch ? protoMatch[1] : 'http').toUpperCase();
  const rest = (protoMatch ? protoMatch[2] : s).split(/[/?#]/)[0];

  if (rest.includes('@')) {
    const idx = rest.lastIndexOf('@');
    const hostPort = rest.slice(idx + 1).trim();
    return hostPort ? `${scheme} · ${hostPort} (已认证)` : `${scheme} · 已认证代理`;
  }
  const parts = rest.split(':');
  if (parts.length === 4 && /^\d+$/.test(parts[1])) {
    return `${scheme} · ${parts[0]}:${parts[1]} (已认证)`;
  }
  return `${scheme} · ${rest}`;
}

function cloneDefaultConfig(
  bootstrap: ReturnType<typeof useAppStore.getState>['bootstrap']
): ProfileConfig {
  const base = bootstrap?.prefs.quick;
  if (base) {
    return structuredClone({
      ...base,
      name: `浏览器窗口 ${String((bootstrap?.profiles.length ?? 0) + 1).padStart(2, '0')}`,
      runtime: bootstrap?.prefs.defaultEngine || 'chromium',
      proxy: '',
    });
  }
  return {
    fingerprint: {
      enabled: true,
      seed: Math.floor(Math.random() * 2_000_000_000) + 1,
      os: 'windows',
      osVersion: '11',
      browserVersion: '148',
      userAgentMode: 'auto',
      userAgent:
        'Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/148.0.0.0 Safari/537.36',
      platform: 'Win32',
      languageMode: 'custom',
      languages: ['en-US', 'en'],
      timezoneMode: 'custom',
      timezone: 'America/New_York',
      geolocationMode: 'prompt',
      geoLatitude: 40.7128,
      geoLongitude: -74.006,
      geoAccuracy: 35,
      webrtc: 'disabled',
      webrtcPublicIp: '',
      webrtcLocalIp: '',
      screenMode: 'custom',
      screenWidth: 1920,
      screenHeight: 1080,
      colorDepth: 24,
      devicePixelRatio: 1,
      cpuCores: 8,
      deviceMemory: 16,
      canvas: 'noise',
      webglImage: 'noise',
      webglMetadata: 'custom',
      webglVendor: 'Google Inc. (NVIDIA)',
      webglRenderer: 'ANGLE (NVIDIA, NVIDIA GeForce RTX 4060 Direct3D11 vs_5_0 ps_5_0, D3D11)',
      audio: 'noise',
      clientRects: 'noise',
      fontsMode: 'custom',
      fonts: ['Arial', 'Segoe UI', 'Microsoft YaHei', 'Verdana'],
      mediaDevices: 'noise',
      mediaMicrophones: 1,
      mediaCameras: 1,
      mediaSpeakers: 1,
      speechVoices: 'noise',
      doNotTrack: 'default',
      portScanProtection: true,
      portScanAllowlist: [],
      hardwareAcceleration: true,
      deviceName: 'DESKTOP-LUMA01',
      macAddress: '02:A1:4C:9E:12:08',
    },
    runtime: 'chromium',
    runtimeVersion: '',
    extensionIds: [],
    extensions: [],
    bridgeAlways: true,
    name: '新浏览器窗口',
    group: '',
    note: '',
    tags: [],
    home: '',
    pages: [],
    proxy: '',
    engine: 'google',
    restore: false,
    mute: false,
    restricted: false,
    blockImages: false,
    blockMedia: false,
    zoom: 100,
    width: 1280,
    height: 840,
    theme: 'system',
    placement: 'default',
  };
}

export const ProfileEditorPage: React.FC = () => {
  const bootstrap = useAppStore((s) => s.bootstrap);
  const editingProfileId = useAppStore((s) => s.editingProfileId);
  const setPage = useAppStore((s) => s.setPage);
  const refreshState = useAppStore((s) => s.refreshState);

  const existingProfile = useMemo(
    () =>
      editingProfileId > 0
        ? (bootstrap?.profiles.find((p) => p.id === editingProfileId) ?? null)
        : null,
    [bootstrap, editingProfileId]
  );

  const [config, setConfig] = useState<ProfileConfig>(() =>
    existingProfile ? structuredClone(existingProfile.config) : cloneDefaultConfig(bootstrap)
  );
  const [batchCount, setBatchCount] = useState<number>(1);
  const [selectedRouteId, setSelectedRouteId] = useState<string>('');
  const [customProxyInput, setCustomProxyInput] = useState<string>('');
  const [syncGeo, setSyncGeo] = useState<boolean>(true);
  const [saving, setSaving] = useState(false);

  const [tplModalOpen, setTplModalOpen] = useState(false);
  const [tplName, setTplName] = useState('');
  const [deleteTplName, setDeleteTplName] = useState<string | null>(null);
  const [activeSceneId, setActiveSceneId] = useState<string>('');
  const [probingCustomProxy, setProbingCustomProxy] = useState(false);
  const [auditExpanded, setAuditExpanded] = useState(true);
  const [presetModalMode, setPresetModalMode] = useState<'export' | 'import' | null>(null);
  const [presetJsonText, setPresetJsonText] = useState('');
  const [tagInputVal, setTagInputVal] = useState('');

  // Collapsible sections
  const [openSections, setOpenSections] = useState<Record<string, boolean>>({
    'fp-46': false,
    'ext-startup': false,
    'prefs-window': false,
  });

  const toggleSection = (key: string) =>
    setOpenSections((prev) => ({ ...prev, [key]: !prev[key] }));

  const handleProbeCustomProxy = async () => {
    const raw = customProxyInput.trim();
    if (!raw) {
      toast.warning('请先在输入框粘贴自定义代理地址');
      return;
    }
    setProbingCustomProxy(true);
    try {
      const res = await api.probeProxyAddress(raw);
      if (res?.ok) {
        setConfig((prev) => ({
          ...prev,
          fingerprint: {
            ...prev.fingerprint,
            timezoneMode: res.timezone ? 'custom' : prev.fingerprint.timezoneMode,
            timezone: res.timezone || prev.fingerprint.timezone,
            languageMode: res.languages?.length ? 'custom' : prev.fingerprint.languageMode,
            languages: res.languages?.length ? res.languages : prev.fingerprint.languages,
            geolocationMode:
              res.latitude !== null && res.longitude !== null
                ? 'custom'
                : prev.fingerprint.geolocationMode,
            geoLatitude: res.latitude ?? prev.fingerprint.geoLatitude,
            geoLongitude: res.longitude ?? prev.fingerprint.geoLongitude,
          },
        }));
        toast.success(
          `代理连通 ${res.ms}ms · ${res.ip} (${res.country || res.countryCode})，已自动对齐时区 ${res.timezone}`
        );
      } else {
        toast.error(res?.error || '自定义代理探活失败');
      }
    } catch (e) {
      toast.error(String(e));
    } finally {
      setProbingCustomProxy(false);
    }
  };

  const applyScenePreset = async (preset: ScenePreset) => {
    setActiveSceneId(preset.id);
    try {
      const fp = await api.generateFingerprint(preset.os, config.fingerprint, 'all');
      const nextNum = String((bootstrap?.profiles.length ?? 0) + 1).padStart(2, '0');
      setConfig((prev) => ({
        ...prev,
        name: editingProfileId > 0 ? prev.name : `${preset.namePrefix} ${nextNum}`,
        note: preset.note,
        tags: prev.tags.includes(preset.tag) ? prev.tags : [...prev.tags, preset.tag],
        fingerprint: {
          ...(fp || prev.fingerprint),
          timezoneMode: 'custom',
          timezone: preset.timezone,
          languageMode: 'custom',
          languages: preset.languages,
          screenMode: 'custom',
          screenWidth: preset.screenWidth,
          screenHeight: preset.screenHeight,
          webrtc: 'disabled',
          portScanProtection: true,
        },
      }));
      toast.success(`已套用「${preset.label}」一键场景配置`);
    } catch (e) {
      toast.error(String(e));
    }
  };

  const initializedEditKeyRef = useRef<string | null>(null);

  useEffect(() => {
    const key = `${editingProfileId}:${existingProfile ? existingProfile.id : 'new'}`;
    if (initializedEditKeyRef.current === key) return;
    initializedEditKeyRef.current = key;

    if (existingProfile) {
      setConfig(structuredClone(existingProfile.config));
      setBatchCount(1);
      setSelectedRouteId('');
      setCustomProxyInput(
        existingProfile.config.proxy === KEEP_PROXY_SENTINEL ? '' : existingProfile.config.proxy
      );
    } else {
      const next = cloneDefaultConfig(bootstrap);
      setConfig(next);
      setBatchCount(1);
      setSelectedRouteId('');
      setCustomProxyInput('');
      void api
        .generateFingerprint('windows')
        .then((fp) => {
          if (fp) setConfig((prev) => ({ ...prev, fingerprint: fp }));
        })
        .catch(() => {});
    }
  }, [bootstrap, existingProfile, editingProfileId]);

  const updateFp = <K extends keyof FingerprintConfig>(key: K, val: FingerprintConfig[K]) => {
    setConfig((prev) => ({
      ...prev,
      fingerprint: { ...prev.fingerprint, [key]: val },
    }));
  };

  const handleRandomize = async (os?: FingerprintConfig['os'], scope = 'all') => {
    try {
      const targetOs = os ?? config.fingerprint.os;
      const fp = await api.generateFingerprint(targetOs, config.fingerprint, scope);
      if (fp) {
        setConfig((prev) => ({ ...prev, fingerprint: fp }));
        toast.success(`已生成全新 ${targetOs.toUpperCase()} 一致性指纹`);
      }
    } catch (e) {
      toast.error(String(e));
    }
  };

  const handleSave = async (openAfter = false) => {
    if (!config.name.trim()) {
      toast.warning('请输入窗口名称');
      return;
    }
    setSaving(true);
    try {
      const payload: ProfileConfig = structuredClone(config);
      if (selectedRouteId) {
        payload.proxy =
          existingProfile && config.proxy === KEEP_PROXY_SENTINEL ? KEEP_PROXY_SENTINEL : '';
      } else if (customProxyInput.trim()) {
        payload.proxy = customProxyInput.trim();
      } else if (existingProfile && config.proxy === KEEP_PROXY_SENTINEL) {
        payload.proxy = KEEP_PROXY_SENTINEL;
      } else {
        payload.proxy = '';
      }

      const ids = await api.saveProfile(
        editingProfileId,
        payload,
        editingProfileId > 0 ? 1 : batchCount
      );
      if (selectedRouteId && ids && ids.length > 0) {
        await api.assignProxiesToProfiles(ids, [selectedRouteId], false, syncGeo);
      }
      await refreshState();
      toast.success(
        editingProfileId > 0
          ? `已保存窗口「${payload.name}」`
          : `已创建 ${ids?.length || batchCount} 个浏览器窗口`
      );
      if (openAfter && ids && ids[0]) {
        try {
          await api.openProfile(ids[0]);
        } catch (e) {
          toast.warning(`已保存配置，启动窗口提示：${String(e)}`);
        }
      }
      setPage('windows');
    } catch (e) {
      toast.error(String(e));
    } finally {
      setSaving(false);
    }
  };

  const handleSaveTemplate = async () => {
    if (!tplName.trim()) {
      toast.warning('请输入模板名称');
      return;
    }
    try {
      await api.saveTemplate(tplName.trim(), config);
      await refreshState();
      setTplModalOpen(false);
      setTplName('');
      toast.success(`已保存为环境模板「${tplName.trim()}」`);
    } catch (e) {
      toast.error(String(e));
    }
  };

  const fp = config.fingerprint;
  const routes = bootstrap?.routes ?? [];
  const selectedRoute =
    routes.find((r) => r.id === selectedRouteId) ??
    (existingProfile && !customProxyInput.trim() && existingProfile.proxyDisplay
      ? (routes.find(
          (r) =>
            r.addressDisplay === existingProfile.proxyDisplay ||
            (r.hostPort && existingProfile.proxyDisplay.includes(r.hostPort))
        ) ?? null)
      : null);
  const hasAnyProxyBound = Boolean(
    selectedRoute ||
      customProxyInput.trim() ||
      (existingProfile && config.proxy === KEEP_PROXY_SENTINEL) ||
      config.proxy.trim()
  );
  const chromiumEngine = bootstrap?.detectedEngines.find((e) => e.family === 'chromium');
  const camoucatEngine = bootstrap?.detectedEngines.find((e) => e.family === 'camoucat');
  const kernelMeta = resolveActualKernelMeta(
    config.runtime,
    bootstrap?.detectedEngines,
    fp.browserVersion,
    fp.userAgentMode
  );
  const allTagOptions = Object.keys(bootstrap?.prefs.tags ?? {});

  const fpConflicts = useMemo(
    () =>
      auditFingerprintConsistency(config, selectedRoute, bootstrap?.detectedEngines, hasAnyProxyBound),
    [bootstrap?.detectedEngines, config, hasAnyProxyBound, selectedRoute]
  );

  const noiseStrategy: 'balanced' | 'zero_noise' =
    fp.canvas === 'real' &&
    fp.webglImage === 'real' &&
    fp.webglMetadata === 'real' &&
    fp.audio === 'real' &&
    fp.clientRects === 'real' &&
    fp.fontsMode === 'real'
      ? 'zero_noise'
      : 'balanced';

  const handleApplyNoiseStrategy = (mode: 'balanced' | 'zero_noise') => {
    setConfig((prev) => ({
      ...prev,
      fingerprint: {
        ...prev.fingerprint,
        canvas: mode === 'zero_noise' ? 'real' : 'noise',
        webglImage: mode === 'zero_noise' ? 'real' : 'noise',
        webglMetadata: mode === 'zero_noise' ? 'real' : 'custom',
        audio: mode === 'zero_noise' ? 'real' : 'noise',
        clientRects: mode === 'zero_noise' ? 'real' : 'noise',
        fontsMode: mode === 'zero_noise' ? 'real' : 'custom',
        speechVoices: mode === 'zero_noise' ? 'real' : 'noise',
      },
    }));
    toast.success(
      mode === 'zero_noise'
        ? '已切换为「高兼容零噪点直通」策略（自动关闭全部 5 项噪点）'
        : '已切换为「均衡防追踪」C++ 确定性噪点策略'
    );
  };

  const handleAutoAlignConflicts = () => {
    const fixed = autoAlignFingerprintConfig(
      config,
      selectedRoute,
      bootstrap?.detectedEngines,
      hasAnyProxyBound
    );
    setConfig(fixed);
    toast.success('已一键自动对齐全部指纹冲突项');
  };

  const handleOpenExportPreset = () => {
    setPresetJsonText(serializeFingerprintPreset(fp));
    setPresetModalMode('export');
  };

  const handleOpenImportPreset = () => {
    setPresetJsonText('');
    setPresetModalMode('import');
  };

  const handleConfirmImportPreset = () => {
    if (!presetJsonText.trim()) {
      toast.warning('请粘贴指纹预设 JSON 内容');
      return;
    }
    try {
      const importedFp = parseFingerprintPreset(presetJsonText, fp);
      setConfig((prev) => ({ ...prev, fingerprint: importedFp }));
      setPresetModalMode(null);
      setPresetJsonText('');
      toast.success(
        `已导入指纹预设（${importedFp.os.toUpperCase()} · v${importedFp.browserVersion}）`
      );
    } catch (e) {
      toast.error(e instanceof Error ? e.message : String(e));
    }
  };

  const proxyPreviewLabel = selectedRoute
    ? `${selectedRoute.name} (${selectedRoute.addressDisplay})`
    : customProxyInput.trim()
      ? maskProxyForSummary(customProxyInput)
      : existingProfile && config.proxy === KEEP_PROXY_SENTINEL
        ? `${existingProfile.proxyDisplay}（DPAPI 加密保持）`
        : '直连网络';

  const addCustomTag = () => {
    const t = tagInputVal.trim();
    if (!t) return;
    if (!config.tags.includes(t)) {
      setConfig((prev) => ({ ...prev, tags: [...prev.tags, t] }));
    }
    setTagInputVal('');
  };

  const hasErrorConflict = fpConflicts.some((c) => c.severity === 'error');

  return (
    <div className="flex h-full flex-col overflow-hidden">
      <div className="flex-1 min-h-0 overflow-y-auto px-5 py-4">
        <div className="mx-auto grid max-w-[1260px] grid-cols-1 lg:grid-cols-[minmax(0,1fr)_328px] gap-4 items-start">
          {/* Left Main Editor Column */}
          <div className="flex flex-col gap-3.5 min-w-0">
            {/* Quick Mode Card */}
            <section className="rounded-[12px] border border-hairline bg-canvas p-4 flex flex-col gap-3.5">
              <div className="flex flex-wrap items-start justify-between gap-2.5">
                <div>
                  <h2 className="m-0 text-[15px] font-semibold text-ink">基础环境与 46 项指纹配置</h2>
                  <p className="m-0 mt-0.5 text-[12px] text-ink-muted">
                    填写名称、选择真实独立内核与代理即可开箱使用；底层 46 项指纹自动保持一致性。
                  </p>
                </div>
                <div className="flex flex-wrap items-center gap-1.5">
                  {(bootstrap?.templates?.length ?? 0) > 0 && (
                    <Select
                      size="sm"
                      placeholder="套用已存模板"
                      aria-label="套用已存模板"
                      className="w-[148px]"
                      value={null}
                      onValueChange={(name) => {
                        if (!name) return;
                        const found = bootstrap?.templates.find((t) => t.name === name);
                        if (found) {
                          setConfig(structuredClone({ ...found, name: config.name }));
                          toast.success(`已套用模板「${name}」`);
                        }
                      }}
                      options={(bootstrap?.templates ?? []).map((t) => ({
                        value: t.name,
                        label: t.name,
                      }))}
                    />
                  )}
                  <Button
                    size="xs"
                    variant="outline"
                    data-testid="fp-preset-import-btn"
                    onClick={handleOpenImportPreset}
                  >
                    <Upload className="h-3 w-3" />
                    <span>导入预设</span>
                  </Button>
                  <Button
                    size="xs"
                    variant="outline"
                    data-testid="fp-preset-export-btn"
                    onClick={handleOpenExportPreset}
                  >
                    <Download className="h-3 w-3" />
                    <span>导出预设</span>
                  </Button>
                  <Button
                    size="xs"
                    variant="secondary"
                    onClick={() => void handleRandomize(fp.os, 'all')}
                  >
                    <Dices className="h-3.5 w-3.5" />
                    <span>随机指纹</span>
                  </Button>
                </div>
              </div>

              {/* Scene Presets */}
              <div className="flex flex-wrap items-center gap-1.5">
                <span className="text-[11.5px] text-ink-muted">一键场景预设：</span>
                {SCENE_PRESETS.map((preset) => (
                  <button
                    key={preset.id}
                    type="button"
                    data-testid={`scene-preset-${preset.id}`}
                    onClick={() => void applyScenePreset(preset)}
                    className={cn(
                      'inline-flex h-6 items-center rounded-full border px-2.5 text-[11.5px] font-medium transition-colors cursor-pointer',
                      activeSceneId === preset.id
                        ? 'bg-accent-soft border-accent/35 text-accent'
                        : 'bg-subtle border-hairline text-ink-secondary hover:bg-hover hover:text-ink'
                    )}
                  >
                    {preset.label}
                  </button>
                ))}
              </div>

              {/* Custom Templates Bar */}
              {(bootstrap?.templates?.length ?? 0) > 0 && (
                <div
                  data-testid="custom-templates-bar"
                  className="flex flex-wrap items-center gap-1.5"
                >
                  <span className="text-[11.5px] text-ink-muted">我的自定义模板：</span>
                  {(bootstrap?.templates ?? []).map((tpl) => (
                    <span
                      key={tpl.name}
                      className="inline-flex h-6 items-center gap-1 rounded-full bg-subtle border border-hairline px-2 text-[11.5px] text-ink-secondary hover:bg-hover"
                    >
                      <button
                        type="button"
                        onClick={() => {
                          setConfig(structuredClone({ ...tpl, name: config.name }));
                          toast.success(`已套用自定义模板「${tpl.name}」`);
                        }}
                        className="cursor-pointer hover:text-ink"
                      >
                        {tpl.name}
                      </button>
                      <Popover
                        open={deleteTplName === tpl.name}
                        onOpenChange={(open) => setDeleteTplName(open ? tpl.name : null)}
                        align="start"
                        trigger={
                          <button
                            type="button"
                            aria-label={`删除模板 ${tpl.name}`}
                            className="inline-flex opacity-65 hover:opacity-100 hover:text-danger cursor-pointer"
                          >
                            <X className="h-3 w-3" />
                          </button>
                        }
                        content={
                          <div className="w-[196px] flex flex-col gap-2">
                            <div className="text-[12px] font-semibold text-ink">
                              删除模板「{tpl.name}」？
                            </div>
                            <div className="flex justify-end gap-1.5">
                              <Button
                                size="xs"
                                variant="outline"
                                onClick={() => setDeleteTplName(null)}
                              >
                                取消
                              </Button>
                              <Button
                                size="xs"
                                variant="danger"
                                onClick={async () => {
                                  setDeleteTplName(null);
                                  await api.deleteTemplate(tpl.name);
                                  await refreshState();
                                  toast.success(`已删除模板「${tpl.name}」`);
                                }}
                              >
                                删除
                              </Button>
                            </div>
                          </div>
                        }
                      />
                    </span>
                  ))}
                </div>
              )}

              {/* Name & Batch Count */}
              <div
                className={cn(
                  'grid gap-3',
                  editingProfileId > 0 ? 'grid-cols-1' : 'grid-cols-1 sm:grid-cols-[1fr_132px]'
                )}
              >
                <div className="flex flex-col gap-1">
                  <label className="text-[12px] font-medium text-ink">窗口名称</label>
                  <Input
                    data-testid="editor-name-input"
                    placeholder="例如：Amazon JP 旗舰店 01"
                    value={config.name}
                    onChange={(e) => setConfig((prev) => ({ ...prev, name: e.target.value }))}
                  />
                </div>
                {editingProfileId === 0 && (
                  <div className="flex flex-col gap-1">
                    <label className="text-[12px] font-medium text-ink">批量创建数</label>
                    <Input
                      type="number"
                      min={1}
                      max={100}
                      className="tabular-nums"
                      value={String(batchCount)}
                      onChange={(e) =>
                        setBatchCount(Math.max(1, Math.min(100, Number(e.target.value) || 1)))
                      }
                    />
                  </div>
                )}
              </div>

              {/* Project, Tags, Note */}
              <div className="grid grid-cols-1 sm:grid-cols-3 gap-3">
                <div className="flex flex-col gap-1">
                  <label className="text-[12px] font-medium text-ink">所属项目</label>
                  <Select
                    aria-label="所属项目"
                    className="w-full"
                    value={config.group || '__default__'}
                    onValueChange={(v) =>
                      setConfig((prev) => ({
                        ...prev,
                        group: !v || v === '__default__' ? '' : v,
                      }))
                    }
                    options={(bootstrap?.projects ?? [{ name: '', label: '默认项目' }]).map(
                      (pr) => ({
                        value: pr.name || '__default__',
                        label: pr.label,
                      })
                    )}
                  />
                </div>
                <div className="flex flex-col gap-1">
                  <label className="text-[12px] font-medium text-ink">备注</label>
                  <Input
                    placeholder="业务用途或店铺标识"
                    value={config.note}
                    onChange={(e) => setConfig((prev) => ({ ...prev, note: e.target.value }))}
                  />
                </div>
                <div className="flex flex-col gap-1">
                  <label className="text-[12px] font-medium text-ink">添加标签</label>
                  <div className="flex items-center gap-1">
                    <Input
                      containerClassName="flex-1"
                      placeholder="输入标签回车"
                      value={tagInputVal}
                      onChange={(e) => setTagInputVal(e.target.value)}
                      onKeyDown={(e) => {
                        if (e.key === 'Enter') {
                          e.preventDefault();
                          addCustomTag();
                        }
                      }}
                    />
                    <Button size="icon" variant="outline" aria-label="添加标签" onClick={addCustomTag}>
                      <Plus className="h-3.5 w-3.5" />
                    </Button>
                  </div>
                </div>
              </div>

              {(config.tags.length > 0 || allTagOptions.length > 0) && (
                <div className="flex flex-wrap items-center gap-1.5">
                  {config.tags.map((t) => (
                    <span
                      key={t}
                      className="inline-flex items-center gap-1 rounded-full bg-accent-soft border border-accent/30 px-2 py-0.5 text-[11px] font-medium text-accent"
                    >
                      <span>{t}</span>
                      <button
                        type="button"
                        aria-label={`移除标签 ${t}`}
                        onClick={() =>
                          setConfig((prev) => ({
                            ...prev,
                            tags: prev.tags.filter((x) => x !== t),
                          }))
                        }
                        className="cursor-pointer hover:opacity-75"
                      >
                        <X className="h-2.5 w-2.5" />
                      </button>
                    </span>
                  ))}
                  {allTagOptions
                    .filter((t) => !config.tags.includes(t))
                    .slice(0, 8)
                    .map((t) => (
                      <button
                        key={t}
                        type="button"
                        onClick={() => setConfig((prev) => ({ ...prev, tags: [...prev.tags, t] }))}
                        className="rounded-full bg-subtle border border-hairline px-2 py-0.5 text-[11px] text-ink-muted hover:bg-hover hover:text-ink cursor-pointer"
                      >
                        + {t}
                      </button>
                    ))}
                </div>
              )}

              <Separator />

              {/* Engine Selection */}
              <div className="flex flex-col gap-2">
                <div className="flex items-center gap-1.5 text-[12.5px] font-semibold text-ink">
                  <Cpu className="h-3.5 w-3.5 text-accent" />
                  <span>真实独立内核引擎</span>
                </div>
                <div className="grid grid-cols-1 sm:grid-cols-2 gap-2.5">
                  {(
                    [
                      {
                        id: 'chromium' as EngineFamily,
                        title: 'Fingerprint-Chromium / Chrome',
                        desc: chromiumEngine?.available
                          ? `就绪 · ${chromiumEngine.detectedName || 'Chromium'} ${chromiumEngine.version}`
                          : '未检测到本地 Chromium 内核，可前往内核中心一键下载',
                      },
                      {
                        id: 'camoucat' as EngineFamily,
                        title: 'Camoucat (Gecko C++ 高风控)',
                        desc: camoucatEngine?.available
                          ? `就绪 · Camoucat ${camoucatEngine.version}`
                          : '可选 Gecko 底层指纹内核（内核中心支持在线安装）',
                      },
                    ] as const
                  ).map((eng) => {
                    const active = config.runtime === eng.id;
                    return (
                      <button
                        key={eng.id}
                        type="button"
                        onClick={() => setConfig((prev) => ({ ...prev, runtime: eng.id }))}
                        className={cn(
                          'flex items-start gap-2.5 rounded-[10px] border p-3 text-left transition-all cursor-pointer',
                          active
                            ? 'border-accent bg-accent-soft/60'
                            : 'border-hairline bg-subtle/50 hover:border-strong'
                        )}
                      >
                        <span
                          className={cn(
                            'mt-0.5 inline-flex h-4 w-4 shrink-0 items-center justify-center rounded-full border',
                            active
                              ? 'border-accent bg-accent text-white'
                              : 'border-strong bg-canvas'
                          )}
                        >
                          {active && <Check className="h-2.5 w-2.5" strokeWidth={3} />}
                        </span>
                        <div className="min-w-0">
                          <div className="text-[12.5px] font-semibold text-ink">{eng.title}</div>
                          <div className="mt-0.5 text-[11.5px] text-ink-secondary">{eng.desc}</div>
                        </div>
                      </button>
                    );
                  })}
                </div>
              </div>

              <Separator />

              {/* Proxy & Noise Strategy */}
              <div className="flex flex-col gap-2.5">
                <div className="flex flex-wrap items-center justify-between gap-2">
                  <span className="inline-flex items-center gap-1.5 text-[12.5px] font-semibold text-ink">
                    <Globe className="h-3.5 w-3.5 text-accent" />
                    <span>独立代理出口（支持本地桥接认证与运行中热切）</span>
                  </span>
                  {existingProfile?.hasProxyAuth && config.proxy === KEEP_PROXY_SENTINEL && (
                    <div className="flex items-center gap-2">
                      <Badge variant="success">
                        <ShieldCheck className="h-3 w-3" />
                        <span>已保留 DPAPI 加密代理</span>
                      </Badge>
                      <button
                        type="button"
                        onClick={() => {
                          setConfig((prev) => ({ ...prev, proxy: '' }));
                          setCustomProxyInput('');
                          setSelectedRouteId('');
                        }}
                        className="text-[11.5px] text-danger hover:underline cursor-pointer"
                      >
                        清除代理
                      </button>
                    </div>
                  )}
                </div>

                <div className="grid grid-cols-1 sm:grid-cols-2 gap-2.5">
                  <Select
                    allowClear
                    data-testid="editor-route-select"
                    aria-label="从代理库选择线路"
                    className="w-full"
                    placeholder="从代理 IP 库选择线路（推荐）"
                    value={selectedRouteId || null}
                    onValueChange={(v) => {
                      setSelectedRouteId(v || '');
                      if (v) setCustomProxyInput('');
                    }}
                    options={routes.map((r) => ({
                      value: r.id,
                      label: `${r.name} · ${r.addressDisplay}${r.countryCode ? ` [${r.countryCode}]` : ''}`,
                    }))}
                  />
                  <div className="flex items-center gap-1.5">
                    <Input
                      containerClassName="flex-1"
                      data-testid="editor-custom-proxy-input"
                      placeholder="或粘贴自定义代理（socks5://user:pass@ip:port）"
                      value={customProxyInput}
                      onChange={(e) => {
                        setCustomProxyInput(e.target.value);
                        if (e.target.value.trim()) setSelectedRouteId('');
                      }}
                    />
                    <Button
                      size="md"
                      variant="outline"
                      data-testid="editor-probe-proxy-btn"
                      loading={probingCustomProxy}
                      disabled={!customProxyInput.trim()}
                      onClick={() => void handleProbeCustomProxy()}
                    >
                      <Activity className="h-3.5 w-3.5" />
                      <span>探活同步</span>
                    </Button>
                  </div>
                </div>

                <div className="flex items-center justify-between text-[12px] text-ink-secondary">
                  <span>选择代理库线路后自动按出口地区对齐时区与语言指纹</span>
                  <Switch
                    size="sm"
                    aria-label="按代理地区对齐时区与语言"
                    checked={syncGeo}
                    onCheckedChange={setSyncGeo}
                  />
                </div>

                <Separator />

                <div className="flex flex-wrap items-center justify-between gap-2">
                  <div>
                    <div className="text-[12.5px] font-semibold text-ink">
                      C++ 底层噪点策略快捷切换
                    </div>
                    <div className="text-[11.5px] text-ink-muted">
                      在多号防关联与高兼容零噪点直通模式间一键切换
                    </div>
                  </div>
                  <div data-testid="noise-strategy-toggle">
                    <SegmentedTabs
                      value={noiseStrategy}
                      onValueChange={(v) =>
                        handleApplyNoiseStrategy(v as 'balanced' | 'zero_noise')
                      }
                      items={[
                        { value: 'balanced', label: '均衡防追踪（推荐）' },
                        { value: 'zero_noise', label: '高兼容零噪点直通' },
                      ]}
                    />
                  </div>
                </div>
              </div>
            </section>

            {/* Collapsible Section 1: Complete 46 Fingerprint Parameters */}
            <section className="rounded-[12px] border border-hairline bg-canvas overflow-hidden">
              <button
                type="button"
                data-testid="fp-advanced-collapse"
                onClick={() => toggleSection('fp-46')}
                className="flex w-full items-center justify-between gap-2 px-4 py-3 text-left hover:bg-subtle/60 transition-colors cursor-pointer"
              >
                <span className="inline-flex items-center gap-2 text-[13.5px] font-semibold text-ink">
                  {openSections['fp-46'] ? (
                    <ChevronDown className="h-4 w-4 text-ink-muted" />
                  ) : (
                    <ChevronRight className="h-4 w-4 text-ink-muted" />
                  )}
                  <span>高级指纹配置（完整 46 项底层参数 · 当前 Seed {fp.seed}）</span>
                </span>
                <Badge variant={fp.enabled ? 'success' : 'default'}>
                  {fp.enabled ? '已启用' : '原生'}
                </Badge>
              </button>

              {openSections['fp-46'] && (
                <div className="border-t border-hairline p-4 flex flex-col gap-3.5">
                  <div className="flex flex-wrap items-center justify-between gap-2">
                    <label className="inline-flex items-center gap-2 text-[12.5px] font-medium text-ink cursor-pointer">
                      <Switch
                        size="sm"
                        checked={fp.enabled}
                        onCheckedChange={(v) => updateFp('enabled', v)}
                      />
                      <span>启用底层抗关联指纹保护</span>
                    </label>
                    <div className="flex items-center gap-1.5">
                      <Button
                        size="xs"
                        variant="outline"
                        onClick={() => void handleRandomize(fp.os, 'hardware')}
                      >
                        仅随机硬件/显卡
                      </Button>
                      <Button
                        size="xs"
                        variant="outline"
                        className="border-accent/35 text-accent hover:bg-accent-soft"
                        onClick={() => void handleRandomize(fp.os, 'all')}
                      >
                        <Dices className="h-3 w-3" />
                        <span>重新随机全部 46 项</span>
                      </Button>
                    </div>
                  </div>

                  {/* Group 1: OS & Version */}
                  <div className="grid grid-cols-2 sm:grid-cols-4 gap-2.5">
                    <div className="flex flex-col gap-1">
                      <span className="text-[11.5px] text-ink-secondary">操作系统</span>
                      <Select
                        size="sm"
                        className="w-full"
                        value={fp.os}
                        onValueChange={(v) => {
                          if (v) void handleRandomize(v as FingerprintConfig['os'], 'all');
                        }}
                        options={[
                          { value: 'windows', label: 'Windows' },
                          { value: 'macos', label: 'macOS' },
                          { value: 'linux', label: 'Linux' },
                          { value: 'android', label: 'Android' },
                          { value: 'ios', label: 'iOS' },
                        ]}
                      />
                    </div>
                    <div className="flex flex-col gap-1">
                      <span className="text-[11.5px] text-ink-secondary">系统版本</span>
                      <Input
                        size="sm"
                        value={fp.osVersion}
                        onChange={(e) => updateFp('osVersion', e.target.value)}
                      />
                    </div>
                    <div className="flex flex-col gap-1">
                      <span className="text-[11.5px] text-ink-secondary">浏览器主版本</span>
                      <Select
                        size="sm"
                        data-testid="fp-browser-version-select"
                        className="w-full"
                        value={fp.browserVersion}
                        onValueChange={(v) => {
                          if (v) updateFp('browserVersion', v);
                        }}
                        options={['159', '150', '148', '146', '144', '140', '134'].map((v) => ({
                          value: v,
                          label: `v${v}`,
                        }))}
                      />
                    </div>
                    <div className="flex flex-col gap-1">
                      <span className="text-[11.5px] text-ink-secondary">指纹种子 (Seed)</span>
                      <Input
                        size="sm"
                        type="number"
                        min={1}
                        className="tabular-nums"
                        value={String(fp.seed)}
                        onChange={(e) => updateFp('seed', Number(e.target.value) || 1)}
                      />
                    </div>
                  </div>

                  {/* UA & Platform */}
                  <div className="grid grid-cols-1 sm:grid-cols-[130px_1fr_130px] gap-2.5">
                    <div className="flex flex-col gap-1">
                      <span className="text-[11.5px] text-ink-secondary">UA 模式</span>
                      <Select
                        size="sm"
                        className="w-full"
                        value={fp.userAgentMode}
                        onValueChange={(v) => {
                          if (v) updateFp('userAgentMode', v as FingerprintConfig['userAgentMode']);
                        }}
                        options={[
                          { value: 'auto', label: '自动对齐' },
                          { value: 'custom', label: '自定义' },
                        ]}
                      />
                    </div>
                    <div className="flex flex-col gap-1">
                      <span className="text-[11.5px] text-ink-secondary">User-Agent</span>
                      <Input
                        size="sm"
                        data-testid="fp-ua-input"
                        value={fp.userAgent}
                        onChange={(e) => updateFp('userAgent', e.target.value)}
                      />
                    </div>
                    <div className="flex flex-col gap-1">
                      <span className="text-[11.5px] text-ink-secondary">Platform</span>
                      <Input
                        size="sm"
                        data-testid="fp-platform-input"
                        value={fp.platform}
                        onChange={(e) => updateFp('platform', e.target.value)}
                      />
                    </div>
                  </div>

                  {/* Geo, Timezone, Language, WebRTC */}
                  <div className="grid grid-cols-1 sm:grid-cols-2 lg:grid-cols-4 gap-2.5">
                    <div className="flex flex-col gap-1">
                      <span className="text-[11.5px] text-ink-secondary">时区模式 / 时区</span>
                      <div className="flex gap-1">
                        <Select
                          size="sm"
                          className="w-[44%]"
                          value={fp.timezoneMode}
                          onValueChange={(v) => {
                            if (v) updateFp('timezoneMode', v as FingerprintConfig['timezoneMode']);
                          }}
                          options={[
                            { value: 'ip', label: '随 IP' },
                            { value: 'custom', label: '自定义' },
                            { value: 'system', label: '本机' },
                          ]}
                        />
                        <Select
                          size="sm"
                          className="w-[56%]"
                          value={fp.timezone}
                          onValueChange={(v) => {
                            if (v) updateFp('timezone', v);
                          }}
                          options={TIMEZONE_PRESETS.map((tz) => ({ value: tz, label: tz }))}
                        />
                      </div>
                    </div>
                    <div className="flex flex-col gap-1">
                      <span className="text-[11.5px] text-ink-secondary">语言模式 / 语言</span>
                      <div className="flex gap-1">
                        <Select
                          size="sm"
                          className="w-[42%]"
                          value={fp.languageMode}
                          onValueChange={(v) => {
                            if (v) updateFp('languageMode', v as FingerprintConfig['languageMode']);
                          }}
                          options={[
                            { value: 'ip', label: '随 IP' },
                            { value: 'custom', label: '自定义' },
                            { value: 'system', label: '本机' },
                          ]}
                        />
                        <Input
                          size="sm"
                          containerClassName="w-[58%]"
                          className="w-[58%]"
                          value={fp.languages.join(', ')}
                          onChange={(e) =>
                            updateFp(
                              'languages',
                              e.target.value
                                .split(',')
                                .map((s) => s.trim())
                                .filter(Boolean)
                            )
                          }
                        />
                      </div>
                    </div>
                    <div className="flex flex-col gap-1">
                      <span className="text-[11.5px] text-ink-secondary">WebRTC 策略</span>
                      <Select
                        size="sm"
                        data-testid="fp-webrtc-select"
                        className="w-full"
                        value={fp.webrtc}
                        onValueChange={(v) => {
                          if (v) updateFp('webrtc', v as FingerprintConfig['webrtc']);
                        }}
                        options={[
                          { value: 'disabled', label: '禁用防泄漏（推荐）' },
                          { value: 'proxy_only', label: '仅走代理 UDP' },
                          { value: 'replace', label: '替换出口 IP' },
                          { value: 'real', label: '真实本机' },
                        ]}
                      />
                    </div>
                    <div className="flex flex-col gap-1">
                      <span className="text-[11.5px] text-ink-secondary">地理位置权限</span>
                      <Select
                        size="sm"
                        className="w-full"
                        value={fp.geolocationMode}
                        onValueChange={(v) => {
                          if (v) {
                            updateFp('geolocationMode', v as FingerprintConfig['geolocationMode']);
                          }
                        }}
                        options={[
                          { value: 'prompt', label: '询问（匹配代理）' },
                          { value: 'ip', label: '按 IP 自动填充' },
                          { value: 'custom', label: '自定义经纬度' },
                          { value: 'block', label: '拒绝访问' },
                        ]}
                      />
                    </div>
                  </div>

                  {fp.geolocationMode === 'custom' && (
                    <div className="grid grid-cols-3 gap-2.5">
                      <Input
                        size="sm"
                        type="number"
                        placeholder="纬度"
                        value={String(fp.geoLatitude)}
                        onChange={(e) => updateFp('geoLatitude', Number(e.target.value) || 0)}
                      />
                      <Input
                        size="sm"
                        type="number"
                        placeholder="经度"
                        value={String(fp.geoLongitude)}
                        onChange={(e) => updateFp('geoLongitude', Number(e.target.value) || 0)}
                      />
                      <Input
                        size="sm"
                        type="number"
                        placeholder="精度 (m)"
                        value={String(fp.geoAccuracy)}
                        onChange={(e) => updateFp('geoAccuracy', Number(e.target.value) || 35)}
                      />
                    </div>
                  )}

                  {fp.webrtc === 'replace' && (
                    <div className="grid grid-cols-2 gap-2.5">
                      <Input
                        size="sm"
                        placeholder="公网 IP"
                        value={fp.webrtcPublicIp}
                        onChange={(e) => updateFp('webrtcPublicIp', e.target.value)}
                      />
                      <Input
                        size="sm"
                        placeholder="内网 IP"
                        value={fp.webrtcLocalIp}
                        onChange={(e) => updateFp('webrtcLocalIp', e.target.value)}
                      />
                    </div>
                  )}

                  {/* Screen & Hardware */}
                  <div className="grid grid-cols-2 sm:grid-cols-4 gap-2.5">
                    <div className="flex flex-col gap-1">
                      <span className="text-[11.5px] text-ink-secondary">屏幕模式</span>
                      <Select
                        size="sm"
                        className="w-full"
                        value={fp.screenMode}
                        onValueChange={(v) => {
                          if (v) updateFp('screenMode', v as FingerprintConfig['screenMode']);
                        }}
                        options={[
                          { value: 'custom', label: '自定义分辨率' },
                          { value: 'real', label: '跟随显示器' },
                        ]}
                      />
                    </div>
                    <div className="flex flex-col gap-1">
                      <span className="text-[11.5px] text-ink-secondary">分辨率预设</span>
                      <Select
                        size="sm"
                        className="w-full"
                        value={`${fp.screenWidth}x${fp.screenHeight}`}
                        onValueChange={(val) => {
                          if (!val) return;
                          const [w, h] = val.split('x').map(Number);
                          if (w && h) {
                            updateFp('screenWidth', w);
                            updateFp('screenHeight', h);
                          }
                        }}
                        options={RESOLUTION_PRESETS.map((r) => ({
                          value: `${r.w}x${r.h}`,
                          label: r.label,
                        }))}
                      />
                    </div>
                    <div className="flex flex-col gap-1">
                      <span className="text-[11.5px] text-ink-secondary">CPU / 内存</span>
                      <div className="flex gap-1">
                        <Select
                          size="sm"
                          className="w-1/2"
                          value={String(fp.cpuCores)}
                          onValueChange={(v) => {
                            if (v) updateFp('cpuCores', Number(v));
                          }}
                          options={[2, 4, 6, 8, 12, 16, 24].map((n) => ({
                            value: String(n),
                            label: `${n} 核`,
                          }))}
                        />
                        <Select
                          size="sm"
                          className="w-1/2"
                          value={String(fp.deviceMemory)}
                          onValueChange={(v) => {
                            if (v) updateFp('deviceMemory', Number(v));
                          }}
                          options={[4, 8, 16, 32].map((n) => ({
                            value: String(n),
                            label: `${n} GB`,
                          }))}
                        />
                      </div>
                    </div>
                    <div className="flex flex-col gap-1">
                      <span className="text-[11.5px] text-ink-secondary">缩放 DPR / 色深</span>
                      <div className="flex gap-1">
                        <Select
                          size="sm"
                          className="w-1/2"
                          value={String(fp.devicePixelRatio)}
                          onValueChange={(v) => {
                            if (v) updateFp('devicePixelRatio', Number(v));
                          }}
                          options={[1, 1.25, 1.5, 2].map((n) => ({
                            value: String(n),
                            label: `${n}x`,
                          }))}
                        />
                        <Select
                          size="sm"
                          className="w-1/2"
                          value={String(fp.colorDepth)}
                          onValueChange={(v) => {
                            if (v) updateFp('colorDepth', Number(v));
                          }}
                          options={[24, 30, 32].map((n) => ({
                            value: String(n),
                            label: `${n}bit`,
                          }))}
                        />
                      </div>
                    </div>
                  </div>

                  {/* Noise Matrix */}
                  <div className="grid grid-cols-2 sm:grid-cols-4 gap-2.5">
                    <div className="flex flex-col gap-1">
                      <span className="text-[11.5px] text-ink-secondary">Canvas 指纹</span>
                      <Select
                        size="sm"
                        className="w-full"
                        value={fp.canvas}
                        onValueChange={(v) => {
                          if (v) updateFp('canvas', v as FingerprintConfig['canvas']);
                        }}
                        options={[
                          { value: 'noise', label: '确定性噪点' },
                          { value: 'real', label: '真实' },
                          { value: 'block', label: '屏蔽读取' },
                        ]}
                      />
                    </div>
                    <div className="flex flex-col gap-1">
                      <span className="text-[11.5px] text-ink-secondary">WebGL 图像 / 元数据</span>
                      <div className="flex gap-1">
                        <Select
                          size="sm"
                          className="w-1/2"
                          value={fp.webglImage}
                          onValueChange={(v) => {
                            if (v) updateFp('webglImage', v as FingerprintConfig['webglImage']);
                          }}
                          options={[
                            { value: 'noise', label: '噪点' },
                            { value: 'real', label: '真实' },
                          ]}
                        />
                        <Select
                          size="sm"
                          className="w-1/2"
                          value={fp.webglMetadata}
                          onValueChange={(v) => {
                            if (v) updateFp('webglMetadata', v as FingerprintConfig['webglMetadata']);
                          }}
                          options={[
                            { value: 'custom', label: '伪装' },
                            { value: 'real', label: '真实' },
                          ]}
                        />
                      </div>
                    </div>
                    <div className="flex flex-col gap-1">
                      <span className="text-[11.5px] text-ink-secondary">Audio / ClientRects</span>
                      <div className="flex gap-1">
                        <Select
                          size="sm"
                          className="w-1/2"
                          value={fp.audio}
                          onValueChange={(v) => {
                            if (v) updateFp('audio', v as FingerprintConfig['audio']);
                          }}
                          options={[
                            { value: 'noise', label: '噪点' },
                            { value: 'real', label: '真实' },
                          ]}
                        />
                        <Select
                          size="sm"
                          className="w-1/2"
                          value={fp.clientRects}
                          onValueChange={(v) => {
                            if (v) updateFp('clientRects', v as FingerprintConfig['clientRects']);
                          }}
                          options={[
                            { value: 'noise', label: '噪点' },
                            { value: 'real', label: '真实' },
                          ]}
                        />
                      </div>
                    </div>
                    <div className="flex flex-col gap-1">
                      <span className="text-[11.5px] text-ink-secondary">媒体设备 / 语音库</span>
                      <div className="flex gap-1">
                        <Select
                          size="sm"
                          className="w-1/2"
                          value={fp.mediaDevices}
                          onValueChange={(v) => {
                            if (v) updateFp('mediaDevices', v as FingerprintConfig['mediaDevices']);
                          }}
                          options={[
                            { value: 'noise', label: '噪点' },
                            { value: 'real', label: '真实' },
                            { value: 'block', label: '隐藏' },
                          ]}
                        />
                        <Select
                          size="sm"
                          className="w-1/2"
                          value={fp.speechVoices}
                          onValueChange={(v) => {
                            if (v) updateFp('speechVoices', v as FingerprintConfig['speechVoices']);
                          }}
                          options={[
                            { value: 'noise', label: '噪点' },
                            { value: 'real', label: '真实' },
                          ]}
                        />
                      </div>
                    </div>
                  </div>

                  {/* WebGL Strings */}
                  <div className="grid grid-cols-1 sm:grid-cols-3 gap-2.5">
                    <div className="flex flex-col gap-1">
                      <span className="text-[11.5px] text-ink-secondary">WebGL Vendor</span>
                      <Input
                        size="sm"
                        value={fp.webglVendor}
                        onChange={(e) => updateFp('webglVendor', e.target.value)}
                      />
                    </div>
                    <div className="sm:col-span-2 flex flex-col gap-1">
                      <span className="text-[11.5px] text-ink-secondary">WebGL Renderer</span>
                      <Input
                        size="sm"
                        value={fp.webglRenderer}
                        onChange={(e) => updateFp('webglRenderer', e.target.value)}
                      />
                    </div>
                  </div>

                  {/* Device / MAC / DNT / Fonts */}
                  <div className="grid grid-cols-2 sm:grid-cols-4 gap-2.5">
                    <div className="flex flex-col gap-1">
                      <span className="text-[11.5px] text-ink-secondary">设备名称 (Hostname)</span>
                      <Input
                        size="sm"
                        value={fp.deviceName}
                        onChange={(e) => updateFp('deviceName', e.target.value)}
                      />
                    </div>
                    <div className="flex flex-col gap-1">
                      <span className="text-[11.5px] text-ink-secondary">MAC 地址标识</span>
                      <Input
                        size="sm"
                        value={fp.macAddress}
                        onChange={(e) => updateFp('macAddress', e.target.value)}
                      />
                    </div>
                    <div className="flex flex-col gap-1">
                      <span className="text-[11.5px] text-ink-secondary">Do Not Track</span>
                      <Select
                        size="sm"
                        className="w-full"
                        value={fp.doNotTrack}
                        onValueChange={(v) => {
                          if (v) updateFp('doNotTrack', v as FingerprintConfig['doNotTrack']);
                        }}
                        options={[
                          { value: 'default', label: '默认（不发送）' },
                          { value: 'on', label: '开启 (1)' },
                          { value: 'off', label: '关闭 (0)' },
                        ]}
                      />
                    </div>
                    <div className="flex flex-col gap-1">
                      <span className="text-[11.5px] text-ink-secondary">字体伪装模式</span>
                      <Select
                        size="sm"
                        className="w-full"
                        value={fp.fontsMode}
                        onValueChange={(v) => {
                          if (v) updateFp('fontsMode', v as FingerprintConfig['fontsMode']);
                        }}
                        options={[
                          { value: 'custom', label: '白名单字体集' },
                          { value: 'real', label: '真实系统字体' },
                        ]}
                      />
                    </div>
                  </div>

                  <div className="flex flex-wrap gap-5 pt-1">
                    <label className="inline-flex items-center gap-2 text-[12.5px] text-ink cursor-pointer">
                      <Switch
                        size="sm"
                        checked={fp.portScanProtection}
                        onCheckedChange={(v) => updateFp('portScanProtection', v)}
                      />
                      <span>本机端口扫描防护</span>
                    </label>
                    <label className="inline-flex items-center gap-2 text-[12.5px] text-ink cursor-pointer">
                      <Switch
                        size="sm"
                        checked={fp.hardwareAcceleration}
                        onCheckedChange={(v) => updateFp('hardwareAcceleration', v)}
                      />
                      <span>启用 GPU 硬件加速</span>
                    </label>
                  </div>
                </div>
              )}
            </section>

            {/* Collapsible Section 2: Extensions & Startup Pages */}
            <section className="rounded-[12px] border border-hairline bg-canvas overflow-hidden">
              <button
                type="button"
                onClick={() => toggleSection('ext-startup')}
                className="flex w-full items-center justify-between gap-2 px-4 py-3 text-left hover:bg-subtle/60 transition-colors cursor-pointer"
              >
                <span className="inline-flex items-center gap-2 text-[13.5px] font-semibold text-ink">
                  {openSections['ext-startup'] ? (
                    <ChevronDown className="h-4 w-4 text-ink-muted" />
                  ) : (
                    <ChevronRight className="h-4 w-4 text-ink-muted" />
                  )}
                  <span>扩展挂载与启动页</span>
                </span>
                {config.extensionIds.length > 0 && (
                  <Badge variant="accent">已选 {config.extensionIds.length} 个扩展</Badge>
                )}
              </button>

              {openSections['ext-startup'] && (
                <div className="border-t border-hairline p-4 flex flex-col gap-3">
                  <div className="flex flex-col gap-1.5">
                    <span className="text-[12px] font-medium text-ink">从扩展库挂载扩展</span>
                    {(bootstrap?.extensions?.length ?? 0) === 0 ? (
                      <div className="rounded-[8px] bg-subtle border border-hairline px-3 py-2 text-[12px] text-ink-muted">
                        扩展库暂无扩展，可在左侧「扩展库」导入 .crx 或解压目录
                      </div>
                    ) : (
                      <div className="flex flex-wrap gap-2 rounded-[8px] bg-subtle border border-hairline p-2.5">
                        {(bootstrap?.extensions ?? []).map((ext) => {
                          const checked = config.extensionIds.includes(ext.id);
                          return (
                            <label
                              key={ext.id}
                              className="inline-flex items-center gap-1.5 rounded-[7px] bg-canvas border border-hairline px-2 py-1 text-[12px] cursor-pointer"
                            >
                              <Checkbox
                                checked={checked}
                                onCheckedChange={(v) =>
                                  setConfig((prev) => ({
                                    ...prev,
                                    extensionIds: v
                                      ? [...prev.extensionIds, ext.id]
                                      : prev.extensionIds.filter((id) => id !== ext.id),
                                  }))
                                }
                              />
                              <span className="text-ink">
                                {ext.name} v{ext.version}
                              </span>
                            </label>
                          );
                        })}
                      </div>
                    )}
                  </div>
                  <div className="grid grid-cols-1 sm:grid-cols-3 gap-2.5">
                    <div className="sm:col-span-2 flex flex-col gap-1">
                      <span className="text-[12px] font-medium text-ink">启动主页 URL</span>
                      <Input
                        placeholder="留空则打开空白页，例如 https://sellercentral.amazon.com"
                        value={config.home}
                        onChange={(e) => setConfig((prev) => ({ ...prev, home: e.target.value }))}
                      />
                    </div>
                    <div className="flex flex-col gap-1">
                      <span className="text-[12px] font-medium text-ink">默认搜索引擎</span>
                      <Select
                        className="w-full"
                        value={config.engine}
                        onValueChange={(v) => {
                          if (v) setConfig((prev) => ({ ...prev, engine: v as ProfileConfig['engine'] }));
                        }}
                        options={[
                          { value: 'google', label: 'Google' },
                          { value: 'bing', label: 'Bing' },
                          { value: 'duckduckgo', label: 'DuckDuckGo' },
                          { value: 'baidu', label: 'Baidu' },
                          { value: 'yahoo', label: 'Yahoo' },
                        ]}
                      />
                    </div>
                  </div>
                  <div className="flex flex-col gap-1">
                    <span className="text-[12px] font-medium text-ink">
                      额外启动标签页（每行一个 URL）
                    </span>
                    <Textarea
                      rows={3}
                      placeholder="https://browserleaks.com/ip"
                      value={config.pages.join('\n')}
                      onChange={(e) =>
                        setConfig((prev) => ({
                          ...prev,
                          pages: e.target.value
                            .split('\n')
                            .map((s) => s.trim())
                            .filter(Boolean),
                        }))
                      }
                    />
                  </div>
                </div>
              )}
            </section>

            {/* Collapsible Section 3: Window Dimensions & Prefs */}
            <section className="rounded-[12px] border border-hairline bg-canvas overflow-hidden">
              <button
                type="button"
                onClick={() => toggleSection('prefs-window')}
                className="flex w-full items-center justify-between gap-2 px-4 py-3 text-left hover:bg-subtle/60 transition-colors cursor-pointer"
              >
                <span className="inline-flex items-center gap-2 text-[13.5px] font-semibold text-ink">
                  {openSections['prefs-window'] ? (
                    <ChevronDown className="h-4 w-4 text-ink-muted" />
                  ) : (
                    <ChevronRight className="h-4 w-4 text-ink-muted" />
                  )}
                  <span>窗口尺寸、媒体与桥接偏好</span>
                </span>
              </button>

              {openSections['prefs-window'] && (
                <div className="border-t border-hairline p-4 flex flex-col gap-3">
                  <div className="grid grid-cols-3 gap-2.5">
                    <div className="flex flex-col gap-1">
                      <span className="text-[11.5px] text-ink-secondary">窗口宽度</span>
                      <Input
                        size="sm"
                        type="number"
                        min={640}
                        max={3840}
                        value={String(config.width)}
                        onChange={(e) =>
                          setConfig((prev) => ({ ...prev, width: Number(e.target.value) || 1280 }))
                        }
                      />
                    </div>
                    <div className="flex flex-col gap-1">
                      <span className="text-[11.5px] text-ink-secondary">窗口高度</span>
                      <Input
                        size="sm"
                        type="number"
                        min={480}
                        max={2160}
                        value={String(config.height)}
                        onChange={(e) =>
                          setConfig((prev) => ({ ...prev, height: Number(e.target.value) || 840 }))
                        }
                      />
                    </div>
                    <div className="flex flex-col gap-1">
                      <span className="text-[11.5px] text-ink-secondary">启动位置</span>
                      <Select
                        size="sm"
                        className="w-full"
                        value={config.placement}
                        onValueChange={(v) => {
                          if (v) {
                            setConfig((prev) => ({
                              ...prev,
                              placement: v as ProfileConfig['placement'],
                            }));
                          }
                        }}
                        options={[
                          { value: 'default', label: '默认位置' },
                          { value: 'center', label: '屏幕居中' },
                          { value: 'maximized', label: '启动最大化' },
                          { value: 'left', label: '左侧半屏' },
                          { value: 'right', label: '右侧半屏' },
                        ]}
                      />
                    </div>
                  </div>
                  <div className="flex flex-wrap gap-4">
                    <label className="inline-flex items-center gap-2 text-[12px] text-ink cursor-pointer">
                      <Switch
                        size="sm"
                        checked={config.bridgeAlways}
                        onCheckedChange={(v) =>
                          setConfig((prev) => ({ ...prev, bridgeAlways: v }))
                        }
                      />
                      <span>始终启用本地代理桥接（支持热切代理）</span>
                    </label>
                    <label className="inline-flex items-center gap-2 text-[12px] text-ink cursor-pointer">
                      <Switch
                        size="sm"
                        checked={config.restore}
                        onCheckedChange={(v) => setConfig((prev) => ({ ...prev, restore: v }))}
                      />
                      <span>启动恢复上次标签页</span>
                    </label>
                    <label className="inline-flex items-center gap-2 text-[12px] text-ink cursor-pointer">
                      <Switch
                        size="sm"
                        checked={config.mute}
                        onCheckedChange={(v) => setConfig((prev) => ({ ...prev, mute: v }))}
                      />
                      <span>窗口静音</span>
                    </label>
                    <label className="inline-flex items-center gap-2 text-[12px] text-ink cursor-pointer">
                      <Switch
                        size="sm"
                        checked={config.blockImages}
                        onCheckedChange={(v) => setConfig((prev) => ({ ...prev, blockImages: v }))}
                      />
                      <span>省流模式（屏蔽图片）</span>
                    </label>
                  </div>
                </div>
              )}
            </section>
          </div>

          {/* Right Sticky Live Health Audit & Fingerprint Summary */}
          <aside className="sticky top-0 flex flex-col gap-3">
            {/* Plain-Language Green/Amber/Red Live Consistency Audit Card */}
            {fp.enabled && (
              <div
                data-testid={fpConflicts.length > 0 ? 'fp-audit-banner' : 'fp-audit-ok'}
                data-conflict-count={fpConflicts.length}
                className={cn(
                  'rounded-[12px] border p-3.5 flex flex-col gap-2',
                  fpConflicts.length === 0
                    ? 'border-success/35 bg-success-soft'
                    : hasErrorConflict
                      ? 'border-danger/35 bg-danger-soft'
                      : 'border-warning/35 bg-warning-soft'
                )}
              >
                <div className="flex items-center justify-between gap-2">
                  <span
                    className={cn(
                      'inline-flex items-center gap-1.5 text-[12.5px] font-semibold',
                      fpConflicts.length === 0
                        ? 'text-success'
                        : hasErrorConflict
                          ? 'text-danger'
                          : 'text-warning'
                    )}
                  >
                    {fpConflicts.length === 0 ? (
                      <>
                        <CheckCircle2 className="h-4 w-4 shrink-0" />
                        <span>指纹一致性体检通过（0 冲突）</span>
                      </>
                    ) : (
                      <>
                        <AlertTriangle className="h-4 w-4 shrink-0" />
                        <span>发现 {fpConflicts.length} 项指纹冲突隐患</span>
                      </>
                    )}
                  </span>
                  {fpConflicts.length > 0 && (
                    <button
                      type="button"
                      onClick={() => setAuditExpanded((v) => !v)}
                      className="text-[11.5px] font-medium text-accent hover:underline cursor-pointer"
                    >
                      {auditExpanded ? '收起' : '展开'}
                    </button>
                  )}
                </div>

                {fpConflicts.length > 0 && (
                  <>
                    {auditExpanded && (
                      <div className="flex flex-col gap-1.5">
                        {fpConflicts.map((c) => (
                          <div
                            key={c.id}
                            data-testid={`fp-conflict-${c.id}`}
                            className="rounded-[8px] border border-hairline bg-canvas px-2.5 py-2 text-[11.5px] leading-snug"
                          >
                            <div className="flex items-center gap-1.5 font-semibold text-ink">
                              <Badge
                                variant={c.severity === 'error' ? 'danger' : 'warning'}
                                className="py-0 text-[10px]"
                              >
                                {c.severity === 'error' ? '高危' : '警告'}
                              </Badge>
                              <span>{c.title}</span>
                            </div>
                            <div className="mt-1 text-ink-secondary">{c.detail}</div>
                          </div>
                        ))}
                      </div>
                    )}
                    <Button
                      size="sm"
                      variant="primary"
                      className="w-full"
                      data-testid="fp-auto-align-btn"
                      onClick={handleAutoAlignConflicts}
                    >
                      <Sparkles className="h-3.5 w-3.5" />
                      <span>一键全部自动对齐 ({fpConflicts.length} 项)</span>
                    </Button>
                  </>
                )}
              </div>
            )}

            {/* Live Environment Summary Card */}
            <div className="rounded-[12px] border border-hairline bg-subtle/60 p-4 flex flex-col gap-3">
              <div className="flex items-center justify-between gap-2">
                <span className="text-[13.5px] font-semibold text-ink">实时环境摘要</span>
                <Badge variant={fp.enabled ? 'success' : 'default'}>
                  {fp.enabled ? '46 项指纹已防护' : '原生模式'}
                </Badge>
              </div>

              <div className="flex flex-col gap-2 text-[12px]">
                <div className="flex items-center justify-between gap-2">
                  <span className="text-ink-muted">实际内核</span>
                  <span className="font-semibold text-ink text-right">{kernelMeta.shortBadge}</span>
                </div>
                <div className="flex items-center justify-between gap-2">
                  <span className="text-ink-muted">指纹模式</span>
                  <span className="text-ink-secondary text-right">{kernelMeta.modeTag}</span>
                </div>
                <div className="flex items-center justify-between gap-2">
                  <span className="text-ink-muted">系统身份</span>
                  <span className="inline-flex items-center gap-1.5 font-medium text-ink">
                    <OsIcon os={fp.os} size={13} />
                    {fp.os.toUpperCase()} {fp.osVersion}
                  </span>
                </div>
                <div className="flex items-start justify-between gap-2">
                  <span className="text-ink-muted shrink-0">出口代理</span>
                  <span
                    data-testid="editor-summary-proxy"
                    className="font-medium text-ink text-right break-words"
                  >
                    {proxyPreviewLabel}
                  </span>
                </div>
                <div className="flex items-center justify-between gap-2">
                  <span className="text-ink-muted">时区 / 语言</span>
                  <span className="text-ink-secondary text-right">
                    {fp.timezone} · {fp.languages[0] || 'auto'}
                  </span>
                </div>
                <div className="flex items-center justify-between gap-2">
                  <span className="text-ink-muted">屏幕 / 硬件</span>
                  <span className="tabular-nums text-ink-secondary text-right">
                    {fp.screenWidth}×{fp.screenHeight} · {fp.cpuCores}C/{fp.deviceMemory}G
                  </span>
                </div>
                <div className="flex items-center justify-between gap-2">
                  <span className="text-ink-muted">WebRTC / 端口防护</span>
                  <span className="text-ink-secondary text-right">
                    {fp.webrtc} · {fp.portScanProtection ? '已防护' : '关闭'}
                  </span>
                </div>
                <div className="flex items-center justify-between gap-2">
                  <span className="text-ink-muted">噪点矩阵</span>
                  <span className="text-ink-secondary text-right">
                    Canvas({fp.canvas}) / Audio({fp.audio})
                  </span>
                </div>

                <Separator />

                <div>
                  <div className="text-[11px] text-ink-muted mb-0.5">WebGL Renderer</div>
                  <div className="text-[11.5px] text-ink-secondary leading-snug break-words">
                    {kernelMeta.isFingerprintPatched
                      ? fp.webglImage === 'real' && fp.webglMetadata === 'real'
                        ? '宿主机真实 GPU 直通（C++ 未开启 WebGL 噪点）'
                        : `C++ 底层真实硬件 GPU + 确定性噪点（seed ${fp.seed}）`
                      : fp.webglRenderer}
                  </div>
                </div>
                <div>
                  <div className="text-[11px] text-ink-muted mb-0.5">User-Agent</div>
                  <div className="text-[11.5px] text-ink-secondary leading-snug break-words">
                    {fp.userAgent}
                  </div>
                </div>
              </div>
            </div>
          </aside>
        </div>
      </div>

      {/* Sticky Footer Action Bar */}
      <footer className="flex shrink-0 flex-wrap items-center justify-between gap-2 border-t border-hairline bg-canvas px-5 py-2.5">
        <div className="flex items-center gap-2">
          <Button size="sm" variant="outline" onClick={() => setPage('windows')}>
            <ArrowLeft className="h-3.5 w-3.5" />
            <span>返回窗口列表</span>
          </Button>
          <Button size="sm" variant="outline" onClick={() => setTplModalOpen(true)}>
            <BookmarkPlus className="h-3.5 w-3.5" />
            <span>存为模板</span>
          </Button>
        </div>
        <div className="flex items-center gap-2">
          <Button size="sm" variant="outline" onClick={() => setPage('windows')}>
            取消
          </Button>
          <Button
            size="sm"
            variant="primary"
            loading={saving}
            data-testid="editor-save-btn"
            onClick={() => void handleSave(false)}
          >
            <Save className="h-3.5 w-3.5" />
            <span>
              {editingProfileId > 0
                ? '保存修改'
                : batchCount > 1
                  ? `批量创建 (${batchCount})`
                  : '保存窗口'}
            </span>
          </Button>
          {batchCount === 1 && (
            <Button
              size="sm"
              variant="outline"
              className="border-accent/40 text-accent hover:bg-accent-soft"
              loading={saving}
              onClick={() => void handleSave(true)}
            >
              <Play className="h-3.5 w-3.5" />
              <span>保存并打开</span>
            </Button>
          )}
        </div>
      </footer>

      {/* Save Template Dialog */}
      <Dialog
        open={tplModalOpen}
        onOpenChange={setTplModalOpen}
        width={420}
        title="保存为环境模板"
        footer={
          <>
            <Button variant="outline" onClick={() => setTplModalOpen(false)}>
              取消
            </Button>
            <Button variant="primary" onClick={() => void handleSaveTemplate()}>
              保存模板
            </Button>
          </>
        }
      >
        <Input
          autoFocus
          placeholder="输入模板名称，例如：美西住宅 Win11 标准模板"
          value={tplName}
          onChange={(e) => setTplName(e.target.value)}
          onKeyDown={(e) => {
            if (e.key === 'Enter') void handleSaveTemplate();
          }}
        />
      </Dialog>

      {/* Preset Import / Export Dialog */}
      <Dialog
        open={presetModalMode !== null}
        onOpenChange={(open) => {
          if (!open) setPresetModalMode(null);
        }}
        width={560}
        title={presetModalMode === 'export' ? '导出脱敏指纹预设 JSON' : '导入指纹预设 JSON'}
        footer={
          presetModalMode === 'export' ? (
            <>
              <Button
                variant="outline"
                data-testid="fp-preset-copy-btn"
                onClick={async () => {
                  await api.copyToClipboard(presetJsonText);
                  toast.success('已复制脱敏指纹预设 JSON 到剪贴板');
                }}
              >
                <Copy className="h-3.5 w-3.5" />
                <span>复制 JSON</span>
              </Button>
              <Button
                variant="outline"
                onClick={() => {
                  const blob = new Blob([presetJsonText], { type: 'application/json' });
                  const url = URL.createObjectURL(blob);
                  const a = document.createElement('a');
                  a.href = url;
                  a.download = `lumabrowse-fingerprint-${fp.os}-v${fp.browserVersion}.json`;
                  a.click();
                  URL.revokeObjectURL(url);
                }}
              >
                <Download className="h-3.5 w-3.5" />
                <span>下载 .json 文件</span>
              </Button>
              <Button variant="primary" onClick={() => setPresetModalMode(null)}>
                关闭
              </Button>
            </>
          ) : (
            <>
              <Button variant="outline" onClick={() => setPresetModalMode(null)}>
                取消
              </Button>
              <Button
                variant="primary"
                data-testid="fp-preset-apply-btn"
                onClick={handleConfirmImportPreset}
              >
                应用指纹预设
              </Button>
            </>
          )
        }
      >
        <div data-testid="fp-preset-modal" className="flex flex-col gap-2.5">
          <div className="text-[12px] text-ink-muted">
            {presetModalMode === 'export'
              ? '仅包含 46 项指纹参数，严格不含窗口名称、代理地址账密、Cookie 或任何敏感凭据。'
              : '粘贴通过 LumaBrowse 导出的脱敏指纹预设 JSON，即可一键套用底层 46 项指纹参数。'}
          </div>
          <Textarea
            rows={12}
            data-testid="fp-preset-textarea"
            readOnly={presetModalMode === 'export'}
            placeholder='{"format": "lumabrowse-fingerprint-preset-v1", "fingerprint": { ... }}'
            className="font-mono text-[12px]"
            value={presetJsonText}
            onChange={(e) => setPresetJsonText(e.target.value)}
          />
        </div>
      </Dialog>
    </div>
  );
};
