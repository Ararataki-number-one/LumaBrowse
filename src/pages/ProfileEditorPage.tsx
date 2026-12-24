import React, { useEffect, useMemo, useState } from 'react';
import {
  App as AntApp,
  Button,
  Collapse,
  Divider,
  Input,
  InputNumber,
  Modal,
  Popconfirm,
  Radio,
  Select,
  Space,
  Switch,
  Tag,
} from 'antd';
import {
  Activity,
  AlertTriangle,
  ArrowLeft,
  BookmarkPlus,
  CheckCircle2,
  Copy,
  Cpu,
  Dices,
  Download,
  Globe,
  Play,
  Save,
  ShieldCheck,
  Sparkles,
  Upload,
  X,
} from 'lucide-react';
import { api } from '../api/client';
import type { EngineFamily, FingerprintConfig, ProfileConfig } from '../api/types';
import { useAppStore } from '../store/useAppStore';
import {
  KEEP_PROXY_SENTINEL,
  resolveActualKernelMeta,
} from '../theme/tokens';
import {
  auditFingerprintConsistency,
  autoAlignFingerprintConfig,
  parseFingerprintPreset,
  serializeFingerprintPreset,
} from '../utils/fingerprintAudit';
import { OsIcon } from '../components/BrandLogo';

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
 * Masks any proxy string (protocol://user:pass@host:port, host:port:user:pass, user:pass@host:port)
 * so plaintext proxy credentials NEVER echo into the summary card DOM (anti-shoulder-surfing / anti-recording).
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

function cloneDefaultConfig(bootstrap: ReturnType<typeof useAppStore.getState>['bootstrap']): ProfileConfig {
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
  const { message } = AntApp.useApp();
  const { bootstrap, editingProfileId, setPage, refreshState } = useAppStore();

  const existingProfile = useMemo(
    () =>
      editingProfileId > 0
        ? bootstrap?.profiles.find((p) => p.id === editingProfileId) ?? null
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
  const [activeSceneId, setActiveSceneId] = useState<string>('');
  const [probingCustomProxy, setProbingCustomProxy] = useState(false);
  const [auditExpanded, setAuditExpanded] = useState(true);
  const [presetModalMode, setPresetModalMode] = useState<'export' | 'import' | null>(null);
  const [presetJsonText, setPresetJsonText] = useState('');

  const handleProbeCustomProxy = async () => {
    const raw = customProxyInput.trim();
    if (!raw) {
      message.warning('请先在输入框粘贴自定义代理地址');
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
        message.success(
          `代理连通 ${res.ms}ms · ${res.ip} (${res.country || res.countryCode})，已自动对齐时区 ${res.timezone}`
        );
      } else {
        message.error(res?.error || '自定义代理探活失败');
      }
    } catch (e) {
      message.error(String(e));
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
      message.success(`已套用「${preset.label}」一键场景配置`);
    } catch (e) {
      message.error(String(e));
    }
  };

  useEffect(() => {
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
  }, [existingProfile, editingProfileId]);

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
        message.success(`已生成全新 ${targetOs.toUpperCase()} 一致性指纹`);
      }
    } catch (e) {
      message.error(String(e));
    }
  };

  const handleSave = async (openAfter = false) => {
    if (!config.name.trim()) {
      message.warning('请输入窗口名称');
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
      message.success(
        editingProfileId > 0
          ? `已保存窗口「${payload.name}」`
          : `已创建 ${ids?.length || batchCount} 个浏览器窗口`
      );
      if (openAfter && ids && ids[0]) {
        try {
          await api.openProfile(ids[0]);
        } catch (e) {
          message.warning(`已保存配置，启动窗口提示：${String(e)}`);
        }
      }
      setPage('windows');
    } catch (e) {
      message.error(String(e));
    } finally {
      setSaving(false);
    }
  };

  const handleSaveTemplate = async () => {
    if (!tplName.trim()) {
      message.warning('请输入模板名称');
      return;
    }
    try {
      await api.saveTemplate(tplName.trim(), config);
      await refreshState();
      setTplModalOpen(false);
      setTplName('');
      message.success(`已保存为环境模板「${tplName.trim()}」`);
    } catch (e) {
      message.error(String(e));
    }
  };

  const fp = config.fingerprint;
  const routes = bootstrap?.routes ?? [];
  const selectedRoute =
    routes.find((r) => r.id === selectedRouteId) ??
    (existingProfile && !customProxyInput.trim() && existingProfile.proxyDisplay
      ? routes.find(
          (r) =>
            r.addressDisplay === existingProfile.proxyDisplay ||
            (r.hostPort && existingProfile.proxyDisplay.includes(r.hostPort))
        ) ?? null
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
    fp.browserVersion
  );
  const allTagOptions = Object.keys(bootstrap?.prefs.tags ?? {});

  const fpConflicts = useMemo(
    () =>
      auditFingerprintConsistency(
        config,
        selectedRoute,
        bootstrap?.detectedEngines,
        hasAnyProxyBound
      ),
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
    message.success(
      mode === 'zero_noise'
        ? '已切换为「高兼容零噪点直通」策略（自动关闭全部 5 项噪点，Pixelscan 零 Masking）'
        : '已切换为「均衡防追踪」C++ 确定性噪点策略（BrowserScan / IPHey 推荐）'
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
    message.success('已一键自动对齐全部指纹冲突项');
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
      message.warning('请粘贴指纹预设 JSON 内容');
      return;
    }
    try {
      const importedFp = parseFingerprintPreset(presetJsonText, fp);
      setConfig((prev) => ({ ...prev, fingerprint: importedFp }));
      setPresetModalMode(null);
      setPresetJsonText('');
      message.success(`已导入指纹预设（${importedFp.os.toUpperCase()} · v${importedFp.browserVersion}）`);
    } catch (e) {
      message.error(e instanceof Error ? e.message : String(e));
    }
  };

  const proxyPreviewLabel = selectedRoute
    ? `${selectedRoute.name} (${selectedRoute.addressDisplay})`
    : customProxyInput.trim()
      ? maskProxyForSummary(customProxyInput)
      : existingProfile && config.proxy === KEEP_PROXY_SENTINEL
        ? `${existingProfile.proxyDisplay}（DPAPI 加密保持）`
        : '直连网络';

  return (
    <div style={{ display: 'flex', flexDirection: 'column', height: '100%', overflow: 'hidden' }}>
      <div className="luma-page-scroll">
        <div className="luma-editor-layout">
          <div style={{ display: 'flex', flexDirection: 'column', gap: 14, minWidth: 0 }}>
            {/* Quick Mode Card */}
            <div className="luma-surface-card" style={{ padding: '16px 18px' }}>
              <div
                style={{
                  display: 'flex',
                  alignItems: 'center',
                  justifyContent: 'space-between',
                  marginBottom: 14,
                  gap: 10,
                  flexWrap: 'wrap',
                }}
              >
                <div>
                  <div style={{ fontSize: 15, fontWeight: 650 }}>3 秒极速配置</div>
                  <div style={{ fontSize: 12, color: 'var(--luma-text-muted)', marginTop: 2 }}>
                    填写名称、选择真实独立内核与代理即可开箱使用；底层 46 项指纹默认自动对齐一致。
                  </div>
                </div>
                <Space size={8} wrap>
                  {(bootstrap?.templates?.length ?? 0) > 0 && (
                    <Select
                      placeholder="套用已存模板"
                      style={{ width: 165 }}
                      onChange={(name) => {
                        const found = bootstrap?.templates.find((t) => t.name === name);
                        if (found) {
                          setConfig(structuredClone({ ...found, name: config.name }));
                          message.success(`已套用模板「${name}」`);
                        }
                      }}
                      options={(bootstrap?.templates ?? []).map((t) => ({
                        value: t.name,
                        label: t.name,
                      }))}
                    />
                  )}
                  <Button
                    size="small"
                    icon={<Upload size={13} />}
                    data-testid="fp-preset-import-btn"
                    onClick={handleOpenImportPreset}
                  >
                    导入预设
                  </Button>
                  <Button
                    size="small"
                    icon={<Download size={13} />}
                    data-testid="fp-preset-export-btn"
                    onClick={handleOpenExportPreset}
                  >
                    导出预设
                  </Button>
                  <Button
                    icon={<Dices size={14} />}
                    onClick={() => void handleRandomize(fp.os, 'all')}
                  >
                    随机指纹
                  </Button>
                </Space>
              </div>

              <div
                style={{
                  display: 'flex',
                  alignItems: 'center',
                  gap: 8,
                  flexWrap: 'wrap',
                  marginBottom: 14,
                }}
              >
                <span style={{ fontSize: 12, color: 'var(--luma-text-muted)' }}>一键场景预设：</span>
                {SCENE_PRESETS.map((preset) => (
                  <button
                    key={preset.id}
                    type="button"
                    data-testid={`scene-preset-${preset.id}`}
                    className={`luma-preset-pill${activeSceneId === preset.id ? ' active' : ''}`}
                    onClick={() => void applyScenePreset(preset)}
                  >
                    <span>{preset.label}</span>
                  </button>
                ))}
              </div>

              {(bootstrap?.templates?.length ?? 0) > 0 && (
                <div
                  data-testid="custom-templates-bar"
                  style={{
                    display: 'flex',
                    alignItems: 'center',
                    gap: 8,
                    flexWrap: 'wrap',
                    marginBottom: 14,
                  }}
                >
                  <span style={{ fontSize: 12, color: 'var(--luma-text-muted)' }}>我的自定义模板：</span>
                  {(bootstrap?.templates ?? []).map((tpl) => (
                    <span
                      key={tpl.name}
                      className="luma-preset-pill"
                      onClick={() => {
                        setConfig(structuredClone({ ...tpl, name: config.name }));
                        message.success(`已套用自定义模板「${tpl.name}」`);
                      }}
                    >
                      <span>{tpl.name}</span>
                      <Popconfirm
                        title={`删除模板「${tpl.name}」？`}
                        onConfirm={async (ev) => {
                          ev?.stopPropagation();
                          await api.deleteTemplate(tpl.name);
                          await refreshState();
                          message.success(`已删除模板「${tpl.name}」`);
                        }}
                      >
                        <X
                          size={11}
                          style={{ opacity: 0.72 }}
                          onClick={(ev) => ev.stopPropagation()}
                        />
                      </Popconfirm>
                    </span>
                  ))}
                </div>
              )}

              <div
                style={{
                  display: 'grid',
                  gridTemplateColumns: editingProfileId > 0 ? '1fr' : 'minmax(0, 1fr) 130px',
                  gap: 12,
                  marginBottom: 12,
                }}
              >
                <div>
                  <div style={{ fontSize: 12.5, fontWeight: 500, marginBottom: 5 }}>窗口名称</div>
                  <Input
                    data-testid="editor-name-input"
                    placeholder="例如：Amazon JP 旗舰店 01"
                    value={config.name}
                    onChange={(e) => setConfig((prev) => ({ ...prev, name: e.target.value }))}
                  />
                </div>
                {editingProfileId === 0 && (
                  <div>
                    <div style={{ fontSize: 12.5, fontWeight: 500, marginBottom: 5 }}>批量创建数</div>
                    <InputNumber
                      min={1}
                      max={100}
                      style={{ width: '100%' }}
                      value={batchCount}
                      onChange={(v) => setBatchCount(Number(v) || 1)}
                    />
                  </div>
                )}
              </div>

              <div
                style={{
                  display: 'grid',
                  gridTemplateColumns: 'repeat(auto-fit, minmax(190px, 1fr))',
                  gap: 12,
                  marginBottom: 12,
                }}
              >
                <div>
                  <div style={{ fontSize: 12.5, fontWeight: 500, marginBottom: 5 }}>所属项目</div>
                  <Select
                    style={{ width: '100%' }}
                    value={config.group}
                    onChange={(v) => setConfig((prev) => ({ ...prev, group: v }))}
                    options={(bootstrap?.projects ?? [{ name: '', label: '默认项目' }]).map((pr) => ({
                      value: pr.name,
                      label: pr.label,
                    }))}
                  />
                </div>
                <div>
                  <div style={{ fontSize: 12.5, fontWeight: 500, marginBottom: 5 }}>标签</div>
                  <Select
                    mode="tags"
                    style={{ width: '100%' }}
                    placeholder="输入或选择标签"
                    value={config.tags}
                    onChange={(tags) => setConfig((prev) => ({ ...prev, tags }))}
                    options={allTagOptions.map((t) => ({ value: t, label: t }))}
                  />
                </div>
                <div>
                  <div style={{ fontSize: 12.5, fontWeight: 500, marginBottom: 5 }}>备注</div>
                  <Input
                    placeholder="业务用途或店铺标识"
                    value={config.note}
                    onChange={(e) => setConfig((prev) => ({ ...prev, note: e.target.value }))}
                  />
                </div>
              </div>

              <Divider style={{ margin: '14px 0' }} />

              <div style={{ marginBottom: 12 }}>
                <div
                  style={{
                    fontSize: 12.5,
                    fontWeight: 600,
                    marginBottom: 8,
                    display: 'flex',
                    alignItems: 'center',
                    gap: 6,
                  }}
                >
                  <Cpu size={14} color="var(--luma-accent)" />
                  <span>真实独立内核引擎（零 WebView2 假浏览壳）</span>
                </div>
                <Radio.Group
                  value={config.runtime}
                  onChange={(e) =>
                    setConfig((prev) => ({ ...prev, runtime: e.target.value as EngineFamily }))
                  }
                  style={{ width: '100%' }}
                >
                  <div
                    style={{
                      display: 'grid',
                      gridTemplateColumns: 'repeat(auto-fit, minmax(220px, 1fr))',
                      gap: 10,
                    }}
                  >
                    <label
                      className="luma-subtle-box"
                      style={{
                        padding: '10px 12px',
                        cursor: 'pointer',
                        borderColor:
                          config.runtime === 'chromium' ? 'var(--luma-accent)' : 'var(--luma-border)',
                        background:
                          config.runtime === 'chromium'
                            ? 'var(--luma-accent-soft)'
                            : 'var(--luma-bg-subtle)',
                      }}
                    >
                      <Radio value="chromium">
                        <span style={{ fontWeight: 600 }}>Fingerprint-Chromium / Chrome</span>
                      </Radio>
                      <div style={{ fontSize: 11.5, color: 'var(--luma-text-secondary)', marginTop: 4, paddingLeft: 24 }}>
                        {chromiumEngine?.available
                          ? `就绪 · ${chromiumEngine.detectedName || 'Chromium'} ${chromiumEngine.version}`
                          : '未检测到本地 Chromium 内核，可前往内核中心一键下载'}
                      </div>
                    </label>
                    <label
                      className="luma-subtle-box"
                      style={{
                        padding: '10px 12px',
                        cursor: 'pointer',
                        borderColor:
                          config.runtime === 'camoucat' ? 'var(--luma-accent)' : 'var(--luma-border)',
                        background:
                          config.runtime === 'camoucat'
                            ? 'var(--luma-accent-soft)'
                            : 'var(--luma-bg-subtle)',
                      }}
                    >
                      <Radio value="camoucat">
                        <span style={{ fontWeight: 600 }}>Camoucat (Gecko C++ 高风控)</span>
                      </Radio>
                      <div style={{ fontSize: 11.5, color: 'var(--luma-text-secondary)', marginTop: 4, paddingLeft: 24 }}>
                        {camoucatEngine?.available
                          ? `就绪 · Camoucat ${camoucatEngine.version}`
                          : '可选 Gecko 底层指纹内核（内核中心支持在线安装）'}
                      </div>
                    </label>
                  </div>
                </Radio.Group>
              </div>

              <Divider style={{ margin: '14px 0' }} />

              <div>
                <div
                  style={{
                    fontSize: 12.5,
                    fontWeight: 600,
                    marginBottom: 8,
                    display: 'flex',
                    alignItems: 'center',
                    justifyContent: 'space-between',
                  }}
                >
                  <span style={{ display: 'inline-flex', alignItems: 'center', gap: 6 }}>
                    <Globe size={14} color="var(--luma-accent)" />
                    <span>独立代理出口（支持本地桥接认证与运行中热切）</span>
                  </span>
                  {existingProfile?.hasProxyAuth && config.proxy === KEEP_PROXY_SENTINEL && (
                    <Space size={6}>
                      <Tag icon={<ShieldCheck size={11} />} color="green" style={{ margin: 0 }}>
                        已保留 DPAPI 加密代理
                      </Tag>
                      <Button
                        size="small"
                        type="link"
                        danger
                        style={{ padding: 0, height: 'auto' }}
                        onClick={() => {
                          setConfig((prev) => ({ ...prev, proxy: '' }));
                          setCustomProxyInput('');
                          setSelectedRouteId('');
                        }}
                      >
                        清除代理
                      </Button>
                    </Space>
                  )}
                </div>

                <div
                  style={{
                    display: 'grid',
                    gridTemplateColumns: 'repeat(auto-fit, minmax(220px, 1fr))',
                    gap: 10,
                  }}
                >
                  <Select
                    allowClear
                    showSearch
                    data-testid="editor-route-select"
                    placeholder="从代理 IP 库选择线路（推荐）"
                    value={selectedRouteId || undefined}
                    onChange={(v) => {
                      setSelectedRouteId(v || '');
                      if (v) setCustomProxyInput('');
                    }}
                    options={routes.map((r) => ({
                      value: r.id,
                      label: `${r.name} · ${r.addressDisplay}${r.countryCode ? ` [${r.countryCode}]` : ''}`,
                    }))}
                  />
                  <Space.Compact style={{ width: '100%' }}>
                    <Input
                      data-testid="editor-custom-proxy-input"
                      placeholder="或粘贴自定义代理（socks5://user:pass@ip:port / ip:port:user:pass）"
                      value={customProxyInput}
                      onChange={(e) => {
                        setCustomProxyInput(e.target.value);
                        if (e.target.value.trim()) setSelectedRouteId('');
                      }}
                    />
                    <Button
                      icon={<Activity size={13} />}
                      data-testid="editor-probe-proxy-btn"
                      loading={probingCustomProxy}
                      disabled={!customProxyInput.trim()}
                      onClick={() => void handleProbeCustomProxy()}
                    >
                      探活同步
                    </Button>
                  </Space.Compact>
                </div>
                <div
                  style={{
                    marginTop: 8,
                    display: 'flex',
                    alignItems: 'center',
                    justifyContent: 'space-between',
                    fontSize: 12,
                    color: 'var(--luma-text-secondary)',
                  }}
                >
                  <span>选择代理库线路后自动按出口地区对齐时区与语言指纹</span>
                  <Switch size="small" checked={syncGeo} onChange={setSyncGeo} />
                </div>

                <Divider style={{ margin: '12px 0' }} />

                <div
                  style={{
                    display: 'flex',
                    alignItems: 'center',
                    justifyContent: 'space-between',
                    gap: 10,
                    flexWrap: 'wrap',
                  }}
                >
                  <div>
                    <div style={{ fontSize: 12.5, fontWeight: 600 }}>C++ 底层噪点策略快捷切换</div>
                    <div style={{ fontSize: 11.5, color: 'var(--luma-text-muted)' }}>
                      在多号防关联与 Pixelscan 零 Masking 兼容模式间一键切换
                    </div>
                  </div>
                  <Radio.Group
                    size="small"
                    optionType="button"
                    buttonStyle="solid"
                    data-testid="noise-strategy-toggle"
                    value={noiseStrategy}
                    onChange={(e) =>
                      handleApplyNoiseStrategy(e.target.value as 'balanced' | 'zero_noise')
                    }
                    options={[
                      { label: '均衡防追踪（推荐）', value: 'balanced' },
                      { label: '高兼容零噪点直通', value: 'zero_noise' },
                    ]}
                  />
                </div>
              </div>
            </div>

            {/* Collapsible Advanced Sections */}
            <Collapse
              defaultActiveKey={[]}
              items={[
                {
                  key: 'fp-46',
                  label: (
                    <span data-testid="fp-advanced-collapse" style={{ fontWeight: 600 }}>
                      高级指纹配置（完整 46 项底层参数 · 当前 Seed {fp.seed}）
                    </span>
                  ),
                  children: (
                    <div style={{ display: 'flex', flexDirection: 'column', gap: 16 }}>
                      <div
                        style={{
                          display: 'flex',
                          alignItems: 'center',
                          justifyContent: 'space-between',
                          flexWrap: 'wrap',
                          gap: 8,
                        }}
                      >
                        <Space>
                          <Switch
                            checked={fp.enabled}
                            onChange={(v) => updateFp('enabled', v)}
                          />
                          <span style={{ fontWeight: 500 }}>启用底层抗关联指纹保护</span>
                        </Space>
                        <Space size={8}>
                          <Button size="small" onClick={() => void handleRandomize(fp.os, 'hardware')}>
                            仅随机硬件/显卡
                          </Button>
                          <Button
                            size="small"
                            type="primary"
                            ghost
                            icon={<Dices size={13} />}
                            onClick={() => void handleRandomize(fp.os, 'all')}
                          >
                            重新随机全部 46 项
                          </Button>
                        </Space>
                      </div>

                      {/* Group 1: OS & UA */}
                      <div
                        style={{
                          display: 'grid',
                          gridTemplateColumns: 'repeat(auto-fit, minmax(170px, 1fr))',
                          gap: 10,
                        }}
                      >
                        <div>
                          <div style={{ fontSize: 12, marginBottom: 4 }}>操作系统</div>
                          <Select
                            style={{ width: '100%' }}
                            value={fp.os}
                            onChange={(v) => void handleRandomize(v, 'all')}
                            options={[
                              { value: 'windows', label: 'Windows' },
                              { value: 'macos', label: 'macOS' },
                              { value: 'linux', label: 'Linux' },
                              { value: 'android', label: 'Android' },
                              { value: 'ios', label: 'iOS' },
                            ]}
                          />
                        </div>
                        <div>
                          <div style={{ fontSize: 12, marginBottom: 4 }}>系统版本</div>
                          <Input
                            value={fp.osVersion}
                            onChange={(e) => updateFp('osVersion', e.target.value)}
                          />
                        </div>
                        <div>
                          <div style={{ fontSize: 12, marginBottom: 4 }}>浏览器主版本</div>
                          <Select
                            data-testid="fp-browser-version-select"
                            style={{ width: '100%' }}
                            value={fp.browserVersion}
                            onChange={(v) => updateFp('browserVersion', v)}
                            options={['159', '150', '148', '146', '144', '140', '134'].map((v) => ({
                              value: v,
                              label: `v${v}`,
                            }))}
                          />
                        </div>
                        <div>
                          <div style={{ fontSize: 12, marginBottom: 4 }}>指纹种子 (Seed)</div>
                          <InputNumber
                            style={{ width: '100%' }}
                            min={1}
                            value={fp.seed}
                            onChange={(v) => updateFp('seed', Number(v) || 1)}
                          />
                        </div>
                      </div>

                      <div style={{ display: 'grid', gridTemplateColumns: '140px 1fr 140px', gap: 10 }}>
                        <div>
                          <div style={{ fontSize: 12, marginBottom: 4 }}>UA 模式</div>
                          <Select
                            style={{ width: '100%' }}
                            value={fp.userAgentMode}
                            onChange={(v) => updateFp('userAgentMode', v)}
                            options={[
                              { value: 'auto', label: '自动对齐' },
                              { value: 'custom', label: '自定义' },
                            ]}
                          />
                        </div>
                        <div>
                          <div style={{ fontSize: 12, marginBottom: 4 }}>User-Agent</div>
                          <Input
                            data-testid="fp-ua-input"
                            value={fp.userAgent}
                            onChange={(e) => updateFp('userAgent', e.target.value)}
                          />
                        </div>
                        <div>
                          <div style={{ fontSize: 12, marginBottom: 4 }}>Platform</div>
                          <Input
                            data-testid="fp-platform-input"
                            value={fp.platform}
                            onChange={(e) => updateFp('platform', e.target.value)}
                          />
                        </div>
                      </div>

                      {/* Group 2: Geo, Timezone, Language, WebRTC */}
                      <div
                        style={{
                          display: 'grid',
                          gridTemplateColumns: 'repeat(auto-fit, minmax(175px, 1fr))',
                          gap: 10,
                        }}
                      >
                        <div>
                          <div style={{ fontSize: 12, marginBottom: 4 }}>时区模式 / 时区</div>
                          <Space.Compact style={{ width: '100%' }}>
                            <Select
                              style={{ width: '42%' }}
                              value={fp.timezoneMode}
                              onChange={(v) => updateFp('timezoneMode', v)}
                              options={[
                                { value: 'ip', label: '随 IP' },
                                { value: 'custom', label: '自定义' },
                                { value: 'system', label: '跟随本机' },
                              ]}
                            />
                            <Select
                              showSearch
                              style={{ width: '58%' }}
                              value={fp.timezone}
                              onChange={(v) => updateFp('timezone', v)}
                              options={TIMEZONE_PRESETS.map((tz) => ({ value: tz, label: tz }))}
                            />
                          </Space.Compact>
                        </div>
                        <div>
                          <div style={{ fontSize: 12, marginBottom: 4 }}>语言模式 / Accept-Language</div>
                          <Space.Compact style={{ width: '100%' }}>
                            <Select
                              style={{ width: '40%' }}
                              value={fp.languageMode}
                              onChange={(v) => updateFp('languageMode', v)}
                              options={[
                                { value: 'ip', label: '随 IP' },
                                { value: 'custom', label: '自定义' },
                                { value: 'system', label: '本机' },
                              ]}
                            />
                            <Input
                              style={{ width: '60%' }}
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
                          </Space.Compact>
                        </div>
                        <div>
                          <div style={{ fontSize: 12, marginBottom: 4 }}>WebRTC 策略</div>
                          <Select
                            data-testid="fp-webrtc-select"
                            style={{ width: '100%' }}
                            value={fp.webrtc}
                            onChange={(v) => updateFp('webrtc', v)}
                            options={[
                              { value: 'disabled', label: '禁用防泄漏（推荐）' },
                              { value: 'proxy_only', label: '仅走代理 UDP' },
                              { value: 'replace', label: '替换出口 IP' },
                              { value: 'real', label: '真实本机' },
                            ]}
                          />
                        </div>
                        <div>
                          <div style={{ fontSize: 12, marginBottom: 4 }}>地理位置权限</div>
                          <Select
                            style={{ width: '100%' }}
                            value={fp.geolocationMode}
                            onChange={(v) => updateFp('geolocationMode', v)}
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
                        <div style={{ display: 'grid', gridTemplateColumns: '1fr 1fr 1fr', gap: 10 }}>
                          <InputNumber
                            addonBefore="纬度"
                            style={{ width: '100%' }}
                            value={fp.geoLatitude}
                            onChange={(v) => updateFp('geoLatitude', Number(v) || 0)}
                          />
                          <InputNumber
                            addonBefore="经度"
                            style={{ width: '100%' }}
                            value={fp.geoLongitude}
                            onChange={(v) => updateFp('geoLongitude', Number(v) || 0)}
                          />
                          <InputNumber
                            addonBefore="精度(m)"
                            style={{ width: '100%' }}
                            value={fp.geoAccuracy}
                            onChange={(v) => updateFp('geoAccuracy', Number(v) || 35)}
                          />
                        </div>
                      )}

                      {fp.webrtc === 'replace' && (
                        <div style={{ display: 'grid', gridTemplateColumns: '1fr 1fr', gap: 10 }}>
                          <Input
                            addonBefore="公网 IP"
                            value={fp.webrtcPublicIp}
                            onChange={(e) => updateFp('webrtcPublicIp', e.target.value)}
                          />
                          <Input
                            addonBefore="内网 IP"
                            value={fp.webrtcLocalIp}
                            onChange={(e) => updateFp('webrtcLocalIp', e.target.value)}
                          />
                        </div>
                      )}

                      {/* Group 3: Screen & Hardware */}
                      <div
                        style={{
                          display: 'grid',
                          gridTemplateColumns: 'repeat(auto-fit, minmax(150px, 1fr))',
                          gap: 10,
                        }}
                      >
                        <div>
                          <div style={{ fontSize: 12, marginBottom: 4 }}>屏幕模式</div>
                          <Select
                            style={{ width: '100%' }}
                            value={fp.screenMode}
                            onChange={(v) => updateFp('screenMode', v)}
                            options={[
                              { value: 'custom', label: '自定义分辨率' },
                              { value: 'real', label: '跟随显示器' },
                            ]}
                          />
                        </div>
                        <div>
                          <div style={{ fontSize: 12, marginBottom: 4 }}>分辨率预设</div>
                          <Select
                            style={{ width: '100%' }}
                            value={`${fp.screenWidth}x${fp.screenHeight}`}
                            onChange={(val) => {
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
                        <div>
                          <div style={{ fontSize: 12, marginBottom: 4 }}>CPU 核数 / 内存 GB</div>
                          <Space.Compact style={{ width: '100%' }}>
                            <Select
                              style={{ width: '50%' }}
                              value={fp.cpuCores}
                              onChange={(v) => updateFp('cpuCores', v)}
                              options={[2, 4, 6, 8, 12, 16, 24].map((n) => ({
                                value: n,
                                label: `${n} 核`,
                              }))}
                            />
                            <Select
                              style={{ width: '50%' }}
                              value={fp.deviceMemory}
                              onChange={(v) => updateFp('deviceMemory', v)}
                              options={[4, 8, 16, 32].map((n) => ({
                                value: n,
                                label: `${n} GB`,
                              }))}
                            />
                          </Space.Compact>
                        </div>
                        <div>
                          <div style={{ fontSize: 12, marginBottom: 4 }}>缩放 DPR / 色深</div>
                          <Space.Compact style={{ width: '100%' }}>
                            <Select
                              style={{ width: '50%' }}
                              value={fp.devicePixelRatio}
                              onChange={(v) => updateFp('devicePixelRatio', v)}
                              options={[1, 1.25, 1.5, 2].map((n) => ({ value: n, label: `${n}x` }))}
                            />
                            <Select
                              style={{ width: '50%' }}
                              value={fp.colorDepth}
                              onChange={(v) => updateFp('colorDepth', v)}
                              options={[24, 30, 32].map((n) => ({ value: n, label: `${n}bit` }))}
                            />
                          </Space.Compact>
                        </div>
                      </div>

                      {/* Group 4: Canvas, WebGL, Audio, Fonts, Media, PortScan */}
                      <div
                        style={{
                          display: 'grid',
                          gridTemplateColumns: 'repeat(auto-fit, minmax(150px, 1fr))',
                          gap: 10,
                        }}
                      >
                        <div>
                          <div style={{ fontSize: 12, marginBottom: 4 }}>Canvas 指纹</div>
                          <Select
                            style={{ width: '100%' }}
                            value={fp.canvas}
                            onChange={(v) => updateFp('canvas', v)}
                            options={[
                              { value: 'noise', label: '确定性噪点' },
                              { value: 'real', label: '真实' },
                              { value: 'block', label: '屏蔽读取' },
                            ]}
                          />
                        </div>
                        <div>
                          <div style={{ fontSize: 12, marginBottom: 4 }}>WebGL 图像 / 元数据</div>
                          <Space.Compact style={{ width: '100%' }}>
                            <Select
                              style={{ width: '50%' }}
                              value={fp.webglImage}
                              onChange={(v) => updateFp('webglImage', v)}
                              options={[
                                { value: 'noise', label: '噪点' },
                                { value: 'real', label: '真实' },
                              ]}
                            />
                            <Select
                              style={{ width: '50%' }}
                              value={fp.webglMetadata}
                              onChange={(v) => updateFp('webglMetadata', v)}
                              options={[
                                { value: 'custom', label: '伪装' },
                                { value: 'real', label: '真实' },
                              ]}
                            />
                          </Space.Compact>
                        </div>
                        <div>
                          <div style={{ fontSize: 12, marginBottom: 4 }}>Audio / ClientRects</div>
                          <Space.Compact style={{ width: '100%' }}>
                            <Select
                              style={{ width: '50%' }}
                              value={fp.audio}
                              onChange={(v) => updateFp('audio', v)}
                              options={[
                                { value: 'noise', label: '噪点' },
                                { value: 'real', label: '真实' },
                              ]}
                            />
                            <Select
                              style={{ width: '50%' }}
                              value={fp.clientRects}
                              onChange={(v) => updateFp('clientRects', v)}
                              options={[
                                { value: 'noise', label: '噪点' },
                                { value: 'real', label: '真实' },
                              ]}
                            />
                          </Space.Compact>
                        </div>
                        <div>
                          <div style={{ fontSize: 12, marginBottom: 4 }}>媒体设备 / 语音库</div>
                          <Space.Compact style={{ width: '100%' }}>
                            <Select
                              style={{ width: '50%' }}
                              value={fp.mediaDevices}
                              onChange={(v) => updateFp('mediaDevices', v)}
                              options={[
                                { value: 'noise', label: '噪点' },
                                { value: 'real', label: '真实' },
                                { value: 'block', label: '隐藏' },
                              ]}
                            />
                            <Select
                              style={{ width: '50%' }}
                              value={fp.speechVoices}
                              onChange={(v) => updateFp('speechVoices', v)}
                              options={[
                                { value: 'noise', label: '噪点' },
                                { value: 'real', label: '真实' },
                              ]}
                            />
                          </Space.Compact>
                        </div>
                      </div>

                      <div style={{ display: 'grid', gridTemplateColumns: '1fr 2fr', gap: 10 }}>
                        <div>
                          <div style={{ fontSize: 12, marginBottom: 4 }}>WebGL Vendor</div>
                          <Input
                            value={fp.webglVendor}
                            onChange={(e) => updateFp('webglVendor', e.target.value)}
                          />
                        </div>
                        <div>
                          <div style={{ fontSize: 12, marginBottom: 4 }}>WebGL Renderer</div>
                          <Input
                            value={fp.webglRenderer}
                            onChange={(e) => updateFp('webglRenderer', e.target.value)}
                          />
                        </div>
                      </div>

                      <div
                        style={{
                          display: 'grid',
                          gridTemplateColumns: 'repeat(auto-fit, minmax(170px, 1fr))',
                          gap: 10,
                        }}
                      >
                        <div>
                          <div style={{ fontSize: 12, marginBottom: 4 }}>设备名称 (Hostname)</div>
                          <Input
                            value={fp.deviceName}
                            onChange={(e) => updateFp('deviceName', e.target.value)}
                          />
                        </div>
                        <div>
                          <div style={{ fontSize: 12, marginBottom: 4 }}>MAC 地址标识</div>
                          <Input
                            value={fp.macAddress}
                            onChange={(e) => updateFp('macAddress', e.target.value)}
                          />
                        </div>
                        <div>
                          <div style={{ fontSize: 12, marginBottom: 4 }}>Do Not Track</div>
                          <Select
                            style={{ width: '100%' }}
                            value={fp.doNotTrack}
                            onChange={(v) => updateFp('doNotTrack', v)}
                            options={[
                              { value: 'default', label: '默认（不发送）' },
                              { value: 'on', label: '开启 (1)' },
                              { value: 'off', label: '关闭 (0)' },
                            ]}
                          />
                        </div>
                        <div>
                          <div style={{ fontSize: 12, marginBottom: 4 }}>字体伪装模式</div>
                          <Select
                            style={{ width: '100%' }}
                            value={fp.fontsMode}
                            onChange={(v) => updateFp('fontsMode', v)}
                            options={[
                              { value: 'custom', label: '白名单字体集' },
                              { value: 'real', label: '真实系统字体' },
                            ]}
                          />
                        </div>
                      </div>

                      <div style={{ display: 'flex', gap: 20, flexWrap: 'wrap' }}>
                        <Space>
                          <Switch
                            size="small"
                            checked={fp.portScanProtection}
                            onChange={(v) => updateFp('portScanProtection', v)}
                          />
                          <span style={{ fontSize: 12.5 }}>本机端口扫描防护</span>
                        </Space>
                        <Space>
                          <Switch
                            size="small"
                            checked={fp.hardwareAcceleration}
                            onChange={(v) => updateFp('hardwareAcceleration', v)}
                          />
                          <span style={{ fontSize: 12.5 }}>启用 GPU 硬件加速</span>
                        </Space>
                      </div>
                    </div>
                  ),
                },
                {
                  key: 'ext-startup',
                  label: <span style={{ fontWeight: 600 }}>扩展挂载与启动页</span>,
                  children: (
                    <div style={{ display: 'flex', flexDirection: 'column', gap: 12 }}>
                      <div>
                        <div style={{ fontSize: 12.5, marginBottom: 5 }}>从扩展库挂载扩展</div>
                        <Select
                          mode="multiple"
                          style={{ width: '100%' }}
                          placeholder="选择需要随此窗口加载的扩展（Chromium 系支持）"
                          value={config.extensionIds}
                          onChange={(ids) => setConfig((prev) => ({ ...prev, extensionIds: ids }))}
                          options={(bootstrap?.extensions ?? []).map((ext) => ({
                            value: ext.id,
                            label: `${ext.name} v${ext.version}${ext.group ? ` [${ext.group}]` : ''}`,
                          }))}
                        />
                      </div>
                      <div style={{ display: 'grid', gridTemplateColumns: '2fr 1fr', gap: 10 }}>
                        <div>
                          <div style={{ fontSize: 12.5, marginBottom: 5 }}>启动主页 URL</div>
                          <Input
                            placeholder="留空则打开空白页，例如 https://sellercentral.amazon.com"
                            value={config.home}
                            onChange={(e) => setConfig((prev) => ({ ...prev, home: e.target.value }))}
                          />
                        </div>
                        <div>
                          <div style={{ fontSize: 12.5, marginBottom: 5 }}>默认搜索引擎</div>
                          <Select
                            style={{ width: '100%' }}
                            value={config.engine}
                            onChange={(v) => setConfig((prev) => ({ ...prev, engine: v }))}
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
                      <div>
                        <div style={{ fontSize: 12.5, marginBottom: 5 }}>额外启动标签页（每行一个 URL）</div>
                        <Input.TextArea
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
                  ),
                },
                {
                  key: 'prefs-window',
                  label: <span style={{ fontWeight: 600 }}>窗口尺寸、媒体与桥接偏好</span>,
                  children: (
                    <div style={{ display: 'flex', flexDirection: 'column', gap: 12 }}>
                      <div
                        style={{
                          display: 'grid',
                          gridTemplateColumns: 'repeat(auto-fit, minmax(140px, 1fr))',
                          gap: 10,
                        }}
                      >
                        <InputNumber
                          addonBefore="宽"
                          min={640}
                          max={3840}
                          style={{ width: '100%' }}
                          value={config.width}
                          onChange={(v) => setConfig((prev) => ({ ...prev, width: Number(v) || 1280 }))}
                        />
                        <InputNumber
                          addonBefore="高"
                          min={480}
                          max={2160}
                          style={{ width: '100%' }}
                          value={config.height}
                          onChange={(v) => setConfig((prev) => ({ ...prev, height: Number(v) || 840 }))}
                        />
                        <Select
                          value={config.placement}
                          onChange={(v) => setConfig((prev) => ({ ...prev, placement: v }))}
                          options={[
                            { value: 'default', label: '默认位置' },
                            { value: 'center', label: '屏幕居中' },
                            { value: 'maximized', label: '启动最大化' },
                            { value: 'left', label: '左侧半屏' },
                            { value: 'right', label: '右侧半屏' },
                          ]}
                        />
                      </div>
                      <div style={{ display: 'flex', gap: 18, flexWrap: 'wrap' }}>
                        <Space>
                          <Switch
                            size="small"
                            checked={config.bridgeAlways}
                            onChange={(v) => setConfig((prev) => ({ ...prev, bridgeAlways: v }))}
                          />
                          <span style={{ fontSize: 12.5 }}>始终启用本地代理桥接（支持热切代理）</span>
                        </Space>
                        <Space>
                          <Switch
                            size="small"
                            checked={config.restore}
                            onChange={(v) => setConfig((prev) => ({ ...prev, restore: v }))}
                          />
                          <span style={{ fontSize: 12.5 }}>启动恢复上次标签页</span>
                        </Space>
                        <Space>
                          <Switch
                            size="small"
                            checked={config.mute}
                            onChange={(v) => setConfig((prev) => ({ ...prev, mute: v }))}
                          />
                          <span style={{ fontSize: 12.5 }}>窗口静音</span>
                        </Space>
                        <Space>
                          <Switch
                            size="small"
                            checked={config.blockImages}
                            onChange={(v) => setConfig((prev) => ({ ...prev, blockImages: v }))}
                          />
                          <span style={{ fontSize: 12.5 }}>省流模式（屏蔽图片）</span>
                        </Space>
                      </div>
                    </div>
                  ),
                },
              ]}
            />
          </div>

          {/* Sticky Live Fingerprint Summary Card */}
          <aside className="luma-editor-sticky">
            {/* 46-Item Live Consistency Audit Panel */}
            {fp.enabled && (
              <div
                data-testid={fpConflicts.length > 0 ? 'fp-audit-banner' : 'fp-audit-ok'}
                data-conflict-count={fpConflicts.length}
                className={`luma-fp-audit-card ${
                  fpConflicts.length === 0
                    ? 'ok'
                    : fpConflicts.some((c) => c.severity === 'error')
                      ? 'error'
                      : 'warn'
                }`}
              >
                <div
                  style={{
                    display: 'flex',
                    alignItems: 'center',
                    justifyContent: 'space-between',
                    gap: 8,
                  }}
                >
                  <span
                    style={{
                      display: 'inline-flex',
                      alignItems: 'center',
                      gap: 6,
                      fontWeight: 650,
                      fontSize: 12.5,
                      color:
                        fpConflicts.length === 0
                          ? '#15803d'
                          : fpConflicts.some((c) => c.severity === 'error')
                            ? '#e11d48'
                            : '#b45309',
                    }}
                  >
                    {fpConflicts.length === 0 ? (
                      <>
                        <CheckCircle2 size={14} />
                        <span>指纹一致性体检通过（0 冲突）</span>
                      </>
                    ) : (
                      <>
                        <AlertTriangle size={14} />
                        <span>发现 {fpConflicts.length} 项指纹冲突隐患</span>
                      </>
                    )}
                  </span>
                  {fpConflicts.length > 0 && (
                    <Button
                      size="small"
                      type="link"
                      style={{ padding: 0, height: 'auto', fontSize: 12 }}
                      onClick={() => setAuditExpanded((v) => !v)}
                    >
                      {auditExpanded ? '收起' : '展开'}
                    </Button>
                  )}
                </div>

                {fpConflicts.length > 0 && (
                  <>
                    {auditExpanded && (
                      <div
                        style={{
                          display: 'flex',
                          flexDirection: 'column',
                          gap: 6,
                          marginTop: 8,
                          marginBottom: 8,
                        }}
                      >
                        {fpConflicts.map((c) => (
                          <div
                            key={c.id}
                            data-testid={`fp-conflict-${c.id}`}
                            style={{
                              fontSize: 11.5,
                              lineHeight: 1.45,
                              padding: '6px 8px',
                              borderRadius: 6,
                              background: 'var(--luma-bg-canvas)',
                              border: '1px solid var(--luma-border)',
                            }}
                          >
                            <div style={{ fontWeight: 600, color: 'var(--luma-text-primary)' }}>
                              <Tag
                                color={c.severity === 'error' ? 'red' : 'orange'}
                                style={{ marginRight: 5, fontSize: 10.5, lineHeight: '16px' }}
                              >
                                {c.severity === 'error' ? '高危' : '警告'}
                              </Tag>
                              {c.title}
                            </div>
                            <div style={{ color: 'var(--luma-text-secondary)', marginTop: 2 }}>
                              {c.detail}
                            </div>
                          </div>
                        ))}
                      </div>
                    )}
                    <Button
                      size="small"
                      type="primary"
                      block
                      icon={<Sparkles size={13} />}
                      data-testid="fp-auto-align-btn"
                      onClick={handleAutoAlignConflicts}
                    >
                      一键全部自动对齐 ({fpConflicts.length} 项)
                    </Button>
                  </>
                )}
              </div>
            )}

            <div className="luma-subtle-box" style={{ padding: '16px' }}>
              <div
                style={{
                  display: 'flex',
                  alignItems: 'center',
                  justifyContent: 'space-between',
                  marginBottom: 12,
                }}
              >
                <span style={{ fontWeight: 650, fontSize: 14 }}>实时环境摘要</span>
                <Tag color={fp.enabled ? 'green' : 'default'} style={{ margin: 0 }}>
                  {fp.enabled ? '46 项指纹已防护' : '原生模式'}
                </Tag>
              </div>

              <div style={{ display: 'flex', flexDirection: 'column', gap: 10, fontSize: 12.5 }}>
                <div style={{ display: 'flex', justifyContent: 'space-between', gap: 10 }}>
                  <span style={{ color: 'var(--luma-text-muted)' }}>实际内核</span>
                  <span style={{ fontWeight: 600, textAlign: 'right' }}>{kernelMeta.shortBadge}</span>
                </div>
                <div style={{ display: 'flex', justifyContent: 'space-between', gap: 10 }}>
                  <span style={{ color: 'var(--luma-text-muted)' }}>指纹模式</span>
                  <span style={{ fontSize: 12, color: 'var(--luma-text-secondary)', textAlign: 'right' }}>
                    {kernelMeta.modeTag}
                  </span>
                </div>
                <div style={{ display: 'flex', justifyContent: 'space-between', gap: 10 }}>
                  <span style={{ color: 'var(--luma-text-muted)' }}>系统身份</span>
                  <span style={{ display: 'inline-flex', alignItems: 'center', gap: 5, fontWeight: 500 }}>
                    <OsIcon os={fp.os} size={13} />
                    {fp.os.toUpperCase()} {fp.osVersion}
                  </span>
                </div>
                <div style={{ display: 'flex', justifyContent: 'space-between', gap: 10 }}>
                  <span style={{ color: 'var(--luma-text-muted)', flexShrink: 0 }}>出口代理</span>
                  <span
                    data-testid="editor-summary-proxy"
                    style={{
                      fontWeight: 500,
                      textAlign: 'right',
                      wordBreak: 'break-word',
                    }}
                  >
                    {proxyPreviewLabel}
                  </span>
                </div>
                <div style={{ display: 'flex', justifyContent: 'space-between', gap: 10 }}>
                  <span style={{ color: 'var(--luma-text-muted)' }}>时区 / 语言</span>
                  <span style={{ textAlign: 'right' }}>
                    {fp.timezone} · {fp.languages[0] || 'auto'}
                  </span>
                </div>
                <div style={{ display: 'flex', justifyContent: 'space-between', gap: 10 }}>
                  <span style={{ color: 'var(--luma-text-muted)' }}>屏幕 / 硬件</span>
                  <span className="tabular-nums" style={{ textAlign: 'right' }}>
                    {fp.screenWidth}×{fp.screenHeight} · {fp.cpuCores}C/{fp.deviceMemory}G
                  </span>
                </div>
                <div style={{ display: 'flex', justifyContent: 'space-between', gap: 10 }}>
                  <span style={{ color: 'var(--luma-text-muted)' }}>WebRTC / 端口防护</span>
                  <span style={{ textAlign: 'right' }}>
                    {fp.webrtc} · {fp.portScanProtection ? '已防护' : '关闭'}
                  </span>
                </div>
                <div style={{ display: 'flex', justifyContent: 'space-between', gap: 10 }}>
                  <span style={{ color: 'var(--luma-text-muted)' }}>噪点矩阵</span>
                  <span style={{ textAlign: 'right' }}>
                    Canvas({fp.canvas}) / Audio({fp.audio})
                  </span>
                </div>
                <Divider style={{ margin: '4px 0' }} />
                <div>
                  <div style={{ color: 'var(--luma-text-muted)', marginBottom: 4, fontSize: 11.5 }}>
                    WebGL Renderer
                  </div>
                  <div
                    style={{
                      fontSize: 11.5,
                      color: 'var(--luma-text-secondary)',
                      lineHeight: 1.45,
                      wordBreak: 'break-word',
                    }}
                  >
                    {kernelMeta.isFingerprintPatched
                      ? fp.webglImage === 'real' && fp.webglMetadata === 'real'
                        ? '宿主机真实 GPU 直通（C++ 未开启 WebGL 噪点）'
                        : `C++ 底层真实硬件 GPU + 确定性噪点（seed ${fp.seed}）`
                      : fp.webglRenderer}
                  </div>
                </div>
                <div>
                  <div style={{ color: 'var(--luma-text-muted)', marginBottom: 4, fontSize: 11.5 }}>
                    User-Agent
                  </div>
                  <div
                    style={{
                      fontSize: 11.5,
                      color: 'var(--luma-text-secondary)',
                      lineHeight: 1.45,
                      wordBreak: 'break-word',
                    }}
                  >
                    {fp.userAgent}
                  </div>
                </div>
              </div>
            </div>
          </aside>
        </div>
      </div>

      <footer className="luma-editor-footer">
        <Space size={8}>
          <Button icon={<ArrowLeft size={14} />} onClick={() => setPage('windows')}>
            返回窗口列表
          </Button>
          <Button icon={<BookmarkPlus size={14} />} onClick={() => setTplModalOpen(true)}>
            存为模板
          </Button>
        </Space>
        <Space size={8}>
          <Button onClick={() => setPage('windows')}>取消</Button>
          <Button
            type="primary"
            icon={<Save size={14} />}
            loading={saving}
            data-testid="editor-save-btn"
            onClick={() => void handleSave(false)}
          >
            {editingProfileId > 0 ? '保存修改' : batchCount > 1 ? `批量创建 (${batchCount})` : '保存窗口'}
          </Button>
          {batchCount === 1 && (
            <Button
              type="primary"
              ghost
              icon={<Play size={14} />}
              loading={saving}
              onClick={() => void handleSave(true)}
            >
              保存并打开
            </Button>
          )}
        </Space>
      </footer>

      <Modal
        title="保存为环境模板"
        open={tplModalOpen}
        onCancel={() => setTplModalOpen(false)}
        onOk={() => void handleSaveTemplate()}
        okText="保存模板"
      >
        <Input
          placeholder="输入模板名称，例如：美西住宅 Win11 标准模板"
          value={tplName}
          onChange={(e) => setTplName(e.target.value)}
        />
      </Modal>

      <Modal
        title={presetModalMode === 'export' ? '导出脱敏指纹预设 JSON' : '导入指纹预设 JSON'}
        open={presetModalMode !== null}
        transitionName=""
        width={560}
        onCancel={() => setPresetModalMode(null)}
        footer={
          presetModalMode === 'export' ? (
            <Space>
              <Button
                icon={<Copy size={13} />}
                data-testid="fp-preset-copy-btn"
                onClick={async () => {
                  await api.copyToClipboard(presetJsonText);
                  message.success('已复制脱敏指纹预设 JSON 到剪贴板');
                }}
              >
                复制 JSON
              </Button>
              <Button
                icon={<Download size={13} />}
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
                下载 .json 文件
              </Button>
              <Button type="primary" onClick={() => setPresetModalMode(null)}>
                关闭
              </Button>
            </Space>
          ) : (
            <Space>
              <Button onClick={() => setPresetModalMode(null)}>取消</Button>
              <Button
                type="primary"
                data-testid="fp-preset-apply-btn"
                onClick={handleConfirmImportPreset}
              >
                应用指纹预设
              </Button>
            </Space>
          )
        }
      >
        <div data-testid="fp-preset-modal" style={{ display: 'flex', flexDirection: 'column', gap: 10 }}>
          <div style={{ fontSize: 12, color: 'var(--luma-text-muted)' }}>
            {presetModalMode === 'export'
              ? '仅包含 46 项指纹参数，严格不含窗口名称、代理地址账密、Cookie 或任何敏感凭据。'
              : '粘贴通过 LumaBrowse 导出的脱敏指纹预设 JSON，即可一键套用底层 46 项指纹参数。'}
          </div>
          <Input.TextArea
            rows={12}
            data-testid="fp-preset-textarea"
            readOnly={presetModalMode === 'export'}
            placeholder='{"format": "lumabrowse-fingerprint-preset-v1", "fingerprint": { ... }}'
            style={{ fontFamily: 'ui-monospace, Consolas, monospace', fontSize: 12 }}
            value={presetJsonText}
            onChange={(e) => setPresetJsonText(e.target.value)}
          />
        </div>
      </Modal>
    </div>
  );
};
