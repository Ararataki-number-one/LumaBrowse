import { useRequests } from '../../runtime/useRequests';
import { useEffect, useLayoutEffect, useMemo, useRef, useState } from 'react';
import { api } from '../../api/client';
import type { FingerprintConfig, ProfileConfig } from '../../api/types';
import { toast } from '../../components/ui';
import { routeIndex, useFields } from '../../store/bootstrap/selectors';
import { useAppStore } from '../../store/useAppStore';
import { KEEP_PROXY_SENTINEL, resolveActualKernelMeta } from '../../theme/tokens';
import {
  auditFingerprintConsistency,
  useFingerprintPreview,
  autoAlignFingerprintConfig,
  serializeFingerprintPreset,
} from '../../utils/fingerprintAudit';

import { cloneDefaultConfig, maskProxyForSummary } from './defaults';
import { ScenePreset } from './presets';
export type ProfileEditorPageModel = ReturnType<typeof useProfileEditorPageModel>;
export function useProfileEditorPageModel() {
  const bootstrap = useFields(
    'profiles',
    'prefs',
    'routes',
    'detectedEngines',
    'templates',
    'projects',
    'extensions'
  );
  const editingProfileId = useAppStore((s) => s.editingProfileId);
  const setPage = useAppStore((s) => s.setPage);
  const refreshState = useAppStore((s) => s.refreshState);

  const existingProfile = useMemo(
    () =>
      editingProfileId > 0 ? bootstrap?.profiles.find((p) => p.id === editingProfileId) ?? null : null,
    [bootstrap?.profiles, editingProfileId]
  );

  const [config, setConfig] = useState<ProfileConfig>(() =>
    existingProfile ? structuredClone(existingProfile.config) : cloneDefaultConfig(bootstrap)
  );
  const [batchCount, setBatchCount] = useState<number>(1);
  const [selectedRouteId, setSelectedRouteId] = useState<string>('');
  const [customProxyInput, setCustomProxyInput] = useState(() =>
    existingProfile?.config.proxy === KEEP_PROXY_SENTINEL ? '' : existingProfile?.config.proxy ?? ''
  );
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

  const toggleSection = (key: string) => setOpenSections((prev) => ({ ...prev, [key]: !prev[key] }));

  const generation = useRef(0);
  const saves = useRequests();
  // Manual edits supersede an older generation, scene preset or proxy probe.
  useLayoutEffect(() => {
    generation.current++;
  }, [config.fingerprint, customProxyInput, selectedRouteId]);
  const handleProbeCustomProxy = async () => {
    const raw = customProxyInput.trim();
    if (!raw) {
      toast.warning('请先在输入框粘贴自定义代理地址');
      return;
    }
    setProbingCustomProxy(true);
    try {
      const token = ++generation.current;
      const res = await api.probeProxyAddress(raw);
      if (token !== generation.current) return;
      if (res?.ok) {
        setConfig((prev) => ({
          ...prev,
          fingerprint: {
            ...prev.fingerprint,
            timezoneMode: res.timezone ? 'custom' : prev.fingerprint.timezoneMode,
            timezone: res.timezone || prev.fingerprint.timezone,
            languageMode: res.languages?.length ? 'custom' : prev.fingerprint.languageMode,
            languages: res.languages?.length ? res.languages : prev.fingerprint.languages,
            ...(!prev.restricted && prev.fingerprint.geolocationMode !== 'block' &&
              res.latitude != null && res.longitude != null &&
              Math.abs(res.latitude) <= 90 && Math.abs(res.longitude) <= 180
              ? { geolocationMode: 'custom' as const, geoLatitude: res.latitude, geoLongitude: res.longitude }
              : {}),
          },
        }));
        toast.success(
          `代理连通 ${res.ms}ms · ${res.ip} (${res.country || res.countryCode})，已自动对齐时区 ${
            res.timezone
          }`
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
      const token = ++generation.current;
      const fp = await api.generateFingerprint(preset.os, config.fingerprint, 'all');
      if (token !== generation.current) return;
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

  useEffect(() => {
    const token = ++generation.current;
    if (!existingProfile)
      void api
        .generateFingerprint('windows')
        .then((fp) => {
          if (fp && token === generation.current) setConfig((prev) => ({ ...prev, fingerprint: fp }));
        })
        .catch(() => {});
    return () => {
      generation.current++;
    };
  }, [existingProfile?.id]);

  const updateFp = <K extends keyof FingerprintConfig>(key: K, val: FingerprintConfig[K]) => {
    setConfig((prev) => ({
      ...prev,
      fingerprint: { ...prev.fingerprint, [key]: val },
    }));
  };

  const handleRandomize = async (os?: FingerprintConfig['os'], scope = 'all') => {
    try {
      const targetOs = os ?? config.fingerprint.os;
      const token = ++generation.current;
      const fp = await api.generateFingerprint(targetOs, config.fingerprint, scope);
      if (token !== generation.current) return;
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
    if (saving) return;
    const current = saves.begin();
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
      if (current()) setPage('windows');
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
  const index = useMemo(() => routeIndex(routes), [routes]);
  const routeOptions = useMemo(
    () =>
      routes.map((r) => ({
        value: r.id,
        label: `${r.name} · ${r.addressDisplay}${r.countryCode ? ` [${r.countryCode}]` : ''}`,
      })),
    [routes]
  );
  const selectedRoute = useMemo(
    () =>
      index.byId.get(selectedRouteId) ??
      (existingProfile && !customProxyInput.trim() && existingProfile.proxyDisplay
        ? routes.find(
            (r) => !r.hasAuth && r.addressDisplay === existingProfile.proxyDisplay
          ) ?? null
        : null),
    [routes, index, selectedRouteId, existingProfile, customProxyInput]
  );
  const hasAnyProxyBound = Boolean(
    selectedRoute ||
      customProxyInput.trim() ||
      (existingProfile && config.proxy === KEEP_PROXY_SENTINEL) ||
      config.proxy.trim()
  );
  const chromiumEngine = bootstrap?.detectedEngines.find((e) => e.family === 'chromium');
  const camoucatEngine = bootstrap?.detectedEngines.find((e) => e.family === 'camoucat');
  const servoEngine = bootstrap?.detectedEngines.find((e) => e.family === 'servo');
  const kernelMeta = resolveActualKernelMeta(
    config.runtime,
    bootstrap?.detectedEngines,
    fp.browserVersion,
    fp.userAgentMode
  );
  const allTagOptions = Object.keys(bootstrap?.prefs.tags ?? {});

  const corrected = useFingerprintPreview(fp);
  const fpConflicts = useMemo(
    () =>
      auditFingerprintConsistency(config, selectedRoute, bootstrap?.detectedEngines, hasAnyProxyBound, corrected),
    [bootstrap?.detectedEngines, config.fingerprint, config.runtime, hasAnyProxyBound, selectedRoute, corrected]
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
      hasAnyProxyBound,
      corrected
    );
    setConfig(fixed);
    toast.success('已一键自动对齐全部指纹冲突项');
    return fixed;
  };

  const handleOpenExportPreset = () => {
    setPresetJsonText(serializeFingerprintPreset(fp));
    setPresetModalMode('export');
  };

  const handleOpenImportPreset = () => {
    setPresetJsonText('');
    setPresetModalMode('import');
  };

  const imports = useRequests(editingProfileId, fp, presetModalMode, presetJsonText);
  const handleConfirmImportPreset = async () => {
    if (!presetJsonText.trim()) {
      toast.warning('请粘贴指纹预设 JSON 内容');
      return;
    }
    const active = imports.begin();
    const token = ++generation.current;
    try {
      if (presetJsonText.length > 65536) throw new Error('指纹预设不能超过 64 KiB');
      const importedFp = await api.parseFingerprintPreset(presetJsonText, fp);
      if (!active() || token !== generation.current) return;
      setConfig((prev) => ({ ...prev, fingerprint: importedFp }));
      setPresetModalMode(null);
      setPresetJsonText('');
      toast.success(`已导入指纹预设（${importedFp.os.toUpperCase()} · v${importedFp.browserVersion}）`);
    } catch (e) {
      if (active() && token === generation.current) toast.error(String(e));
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

  return {
    bootstrap,
    editingProfileId,
    setPage,
    refreshState,
    existingProfile,
    config,
    setConfig,
    batchCount,
    setBatchCount,
    routeOptions,
    selectedRouteId,
    setSelectedRouteId,
    customProxyInput,
    setCustomProxyInput,
    syncGeo,
    setSyncGeo,
    saving,
    tplModalOpen,
    setTplModalOpen,
    tplName,
    setTplName,
    deleteTplName,
    setDeleteTplName,
    activeSceneId,
    probingCustomProxy,
    auditExpanded,
    setAuditExpanded,
    presetModalMode,
    setPresetModalMode,
    presetJsonText,
    setPresetJsonText,
    tagInputVal,
    setTagInputVal,
    openSections,
    toggleSection,
    handleProbeCustomProxy,
    applyScenePreset,
    handleRandomize,
    handleSave,
    handleSaveTemplate,
    fp,
    chromiumEngine,
    camoucatEngine,
    servoEngine,
    kernelMeta,
    allTagOptions,
    fpConflicts,
    noiseStrategy,
    handleApplyNoiseStrategy,
    handleAutoAlignConflicts,
    handleOpenExportPreset,
    handleOpenImportPreset,
    handleConfirmImportPreset,
    proxyPreviewLabel,
    addCustomTag,
    hasErrorConflict,
    updateFp,
  };
}
