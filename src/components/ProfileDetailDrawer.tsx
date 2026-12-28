import React, { useCallback, useEffect, useMemo, useState } from 'react';
import {
  Activity,
  ArrowDownUp,
  ArrowRightLeft,
  Bookmark,
  Copy,
  ExternalLink,
  Eye,
  EyeOff,
  Ghost,
  Globe,
  KeyRound,
  Layers,
  Link2,
  LocateFixed,
  Monitor,
  Pencil,
  Play,
  Plus,
  RefreshCw,
  Send,
  ShieldCheck,
  Smartphone,
  Square,
  Trash2,
  X,
} from 'lucide-react';
import { api, isTauriRuntime } from '../api/client';
import { flagshipApi, type ProfileSnapshotMeta } from '../api/flagshipClient';
import type {
  BookmarkItem,
  CdpTarget,
  CookieParsePreview,
  ProfileCookiesView,
  TrustedPeer,
} from '../api/types';
import { cn } from '../lib/cn';
import { useAppStore } from '../store/useAppStore';
import { useSyncUpdaterStore } from '../store/useSyncUpdaterStore';
import { useTotp } from '../runtime/totp';
import { useTelemetryStore } from '../store/useTelemetryStore';
import {
  COUNTRY_NAMES,
  findRouteForProfile,
  formatBytes,
  formatProfileCode,
  formatTimestamp,
  inferCountryCode,
  resolveActualKernelMeta,
} from '../theme/tokens';
import { CountryFlagCircle, OsIcon } from './BrandLogo';
import { CookieTransferModal } from './CookieTransferModal';
import { LumaEmptyState } from './LumaEmptyState';
import {
  Badge,
  Button,
  Dialog,
  Input,
  Popover,
  SegmentedTabs,
  Select,
  Sheet,
  Switch,
  Textarea,
  Tooltip,
  toast,
} from './ui';

const EMPTY_PEERS: TrustedPeer[] = [];

export const ProfileDetailDrawer: React.FC = () => {
  const bootstrap = useAppStore((s) => s.bootstrap);
  const inspectorProfileId = useAppStore((s) => s.inspectorProfileId);
  const inspectorTab = useAppStore((s) => s.inspectorTab);
  const setInspectorProfileId = useAppStore((s) => s.setInspectorProfileId);
  const setObserverProfileId = useAppStore((s) => s.setObserverProfileId);
  const setPage = useAppStore((s) => s.setPage);
  const openEditProfile = useAppStore((s) => s.openEditProfile);
  const refreshState = useAppStore((s) => s.refreshState);
  const setProfileTabs = useAppStore((s) => s.setProfileTabs);

  const liveBridge = useTelemetryStore((s) =>
    inspectorProfileId ? s.trafficByProfileId[inspectorProfileId] : undefined
  );
  const liveTabsForProfile = useTelemetryStore((s) =>
    inspectorProfileId ? s.tabsByProfileId[inspectorProfileId] : undefined
  );
  const liveMemory = useTelemetryStore((s) =>
    inspectorProfileId ? s.memoryByProfileId[inspectorProfileId] : undefined
  );

  const [activeTab, setActiveTab] = useState('overview');
  useEffect(() => {
    if (inspectorProfileId) {
      setActiveTab(inspectorTab || 'overview');
    }
  }, [inspectorProfileId, inspectorTab]);

  const [selectedRouteId, setSelectedRouteId] = useState<string>('');
  const [customProxy, setCustomProxy] = useState('');
  const [swapping, setSwapping] = useState(false);

  const [tabsLoading, setTabsLoading] = useState(false);
  const [newTabUrl, setNewTabUrl] = useState('');

  const [cookies, setCookies] = useState<ProfileCookiesView | null>(null);
  const [cookiesLoading, setCookiesLoading] = useState(false);
  const [cookieDomainFilter, setCookieDomainFilter] = useState<string>('');
  const [cookieModalOpen, setCookieModalOpen] = useState(false);
  const [cookieTransferOpen, setCookieTransferOpen] = useState(false);
  const [cookieRawText, setCookieRawText] = useState('');
  const [cookieDomain, setCookieDomain] = useState('');
  const [cookiePreview, setCookiePreview] = useState<CookieParsePreview | null>(null);
  const [cookiePreviewErr, setCookiePreviewErr] = useState<string>('');
  const [clearCacheConfirmOpen, setClearCacheConfirmOpen] = useState(false);
  const [clearCookiesConfirmOpen, setClearCookiesConfirmOpen] = useState(false);

  const [bookmarks, setBookmarks] = useState<BookmarkItem[]>([]);
  const [bmLoading, setBmLoading] = useState(false);
  const [bmTitle, setBmTitle] = useState('');
  const [bmUrl, setBmUrl] = useState('');
  const [bmSaving, setBmSaving] = useState(false);
  const [syncBusy, setSyncBusy] = useState(false);
  const [snapshots, setSnapshots] = useState<ProfileSnapshotMeta[]>([]);
  const [snapLabel, setSnapLabel] = useState('');
  const [snapBusy, setSnapBusy] = useState(false);

  useEffect(() => {
    if (!inspectorProfileId) return;
    void flagshipApi
      .listSnapshots(inspectorProfileId)
      .then((list) => setSnapshots(list || []))
      .catch(() => setSnapshots([]));
  }, [inspectorProfileId]);
  const [sendLinkOpen, setSendLinkOpen] = useState(false);
  const [sendLinkText, setSendLinkText] = useState('');
  const [sendingLink, setSendingLink] = useState(false);
  const trustedPeers = useSyncUpdaterStore((s) => s.syncStatus?.trustedPeers ?? EMPTY_PEERS);

  useEffect(() => {
    if (!cookieModalOpen || !inspectorProfileId || !cookieRawText.trim()) {
      setCookiePreview(null);
      setCookiePreviewErr('');
      return;
    }
    const t = window.setTimeout(() => {
      void api
        .previewImportCookies(inspectorProfileId, cookieRawText.trim(), cookieDomain.trim())
        .then((res) => {
          setCookiePreview(res || null);
          setCookiePreviewErr('');
        })
        .catch((err) => {
          setCookiePreview(null);
          setCookiePreviewErr(String(err));
        });
    }, 180);
    return () => window.clearTimeout(t);
  }, [cookieDomain, cookieModalOpen, cookieRawText, inspectorProfileId]);

  const profile = useMemo(
    () => bootstrap?.profiles.find((p) => p.id === inspectorProfileId) ?? null,
    [bootstrap, inspectorProfileId]
  );

  const runningSession = useMemo(() => {
    const base = bootstrap?.running.find((r) => r.profileId === inspectorProfileId) ?? null;
    if (!base) return null;
    return liveBridge ? { ...base, bridge: liveBridge } : base;
  }, [bootstrap, inspectorProfileId, liveBridge]);

  const matchedRoute = useMemo(
    () => (profile && bootstrap ? findRouteForProfile(profile, bootstrap.routes) : null),
    [bootstrap, profile]
  );

  const linkedAccounts = useMemo(
    () => (bootstrap?.accounts || []).filter((a) => a.profileId === inspectorProfileId),
    [bootstrap?.accounts, inspectorProfileId]
  );

  const tabs: CdpTarget[] = liveTabsForProfile || [];

  const loadLiveTabs = useCallback(async () => {
    if (!inspectorProfileId || !runningSession) return;
    setTabsLoading(true);
    try {
      const list = await api.listProfileTabs(inspectorProfileId);
      setProfileTabs(inspectorProfileId, list || []);
    } catch (e) {
      toast.error(`拉取实时标签页失败：${String(e)}`);
    } finally {
      setTabsLoading(false);
    }
  }, [inspectorProfileId, runningSession, setProfileTabs]);

  const loadCookies = useCallback(async () => {
    if (!inspectorProfileId) return;
    setCookiesLoading(true);
    try {
      const res = await api.listProfileCookies(inspectorProfileId);
      setCookies(res || null);
    } catch (e) {
      toast.error(`读取 Cookie 失败：${String(e)}`);
    } finally {
      setCookiesLoading(false);
    }
  }, [inspectorProfileId]);

  const loadBookmarks = useCallback(async () => {
    if (!inspectorProfileId) return;
    setBmLoading(true);
    try {
      const list = await api.listProfileBookmarks(inspectorProfileId);
      setBookmarks(list || []);
    } catch {
      setBookmarks([]);
    } finally {
      setBmLoading(false);
    }
  }, [inspectorProfileId]);

  useEffect(() => {
    if (!inspectorProfileId) return;
    if (activeTab === 'tabs' && runningSession) {
      void loadLiveTabs();
    } else if (activeTab === 'accounts') {
      void loadCookies();
    } else if (activeTab === 'bookmarks') {
      void loadBookmarks();
    }
  }, [activeTab, inspectorProfileId, loadBookmarks, loadCookies, loadLiveTabs, runningSession]);

  const totpMap = useTotp(activeTab === 'accounts' ? linkedAccounts : null);

  if (!profile) {
    return null;
  }

  const fp = profile.config.fingerprint;
  const countryCode = inferCountryCode(profile, matchedRoute);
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

  const handleAddBookmark = async () => {
    const rawUrl = bmUrl.trim();
    if (!rawUrl) {
      toast.warning('请输入书签网址（https:// 或 http:// 开头）');
      return;
    }
    const nextUrl = /^https?:\/\//i.test(rawUrl) ? rawUrl : `https://${rawUrl}`;
    const nextItems: BookmarkItem[] = [
      ...bookmarks.filter((b) => b.url !== nextUrl),
      { title: bmTitle.trim() || nextUrl, url: nextUrl },
    ];
    setBmSaving(true);
    try {
      const saved = await api.saveProfileBookmarks(profile.id, nextItems);
      setBookmarks(saved || nextItems);
      setBmTitle('');
      setBmUrl('');
      await refreshState();
      toast.success('已保存书签（下次启动 Chromium 自动同步至书签栏）');
    } catch (e) {
      toast.error(String(e));
    } finally {
      setBmSaving(false);
    }
  };

  const handleDeleteBookmark = async (urlToRemove: string) => {
    const nextItems = bookmarks.filter((b) => b.url !== urlToRemove);
    setBmSaving(true);
    try {
      const saved = await api.saveProfileBookmarks(profile.id, nextItems);
      setBookmarks(saved || nextItems);
      await refreshState();
      toast.success('已移除书签');
    } catch (e) {
      toast.error(String(e));
    } finally {
      setBmSaving(false);
    }
  };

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

  const handleOpenOrFocus = async () => {
    try {
      if (runningSession) {
        await api.focusProfile(profile.id);
        toast.success('已前置定位该浏览器窗口');
      } else {
        await api.openProfile(profile.id);
        toast.success(`正在启动 ${profile.config.name}`);
      }
    } catch (e) {
      toast.error(String(e));
    }
  };

  const handleCloseProfile = async () => {
    try {
      await api.closeProfile(profile.id);
      toast.success(`已关闭 ${profile.config.name}`);
    } catch (e) {
      toast.error(String(e));
    }
  };

  const handleTogglePhoneSync = async (enabled: boolean) => {
    setSyncBusy(true);
    try {
      await api.syncSetProfileEnabled(profile.id, enabled);
      await Promise.all([refreshState(), useSyncUpdaterStore.getState().refreshSyncStatus()]);
      toast.success(enabled ? '已开启同步到手机「电脑互通」' : '已关闭手机互通同步');
    } catch (e) {
      toast.error(String(e));
    } finally {
      setSyncBusy(false);
    }
  };

  const handleHandoffToPhone = async () => {
    const peer = useSyncUpdaterStore.getState().syncStatus?.trustedPeers[0];
    if (!peer) {
      setInspectorProfileId(null);
      setPage('phone-sync');
      toast.info('请先在「手机互联」扫码配对手机端 PocketChat');
      return;
    }
    setSyncBusy(true);
    try {
      await api.syncPushProfileToPeer(profile.id, peer.nodeId, true);
      await Promise.all([refreshState(), useSyncUpdaterStore.getState().refreshSyncStatus()]);
      toast.success(`已将「${profile.config.name}」安全接力至手机「${peer.name}」`);
    } catch (e) {
      toast.error(`接力到手机失败：${String(e)}`);
    } finally {
      setSyncBusy(false);
    }
  };

  const handleSendScopedLinkToPhone = async () => {
    const peer = trustedPeers[0];
    const clean = sendLinkText.trim();
    if (!peer || !clean) return;
    const kind = /^https?:\/\//i.test(clean) ? 'url' : 'text';
    setSendingLink(true);
    try {
      await useSyncUpdaterStore
        .getState()
        .sendInboxToPeer(
          peer.nodeId,
          profile.syncUuid,
          kind,
          clean,
          `来自「${profile.config.name}」的定向投送`
        );
      setSendLinkText('');
      setSendLinkOpen(false);
      toast.success(`已定向发送至手机「${profile.config.name}」隔离收件箱`);
    } catch (e) {
      toast.error(`发送失败：${String(e)}`);
    } finally {
      setSendingLink(false);
    }
  };

  const handlePullHandoffAndOpen = async () => {
    const peer = useSyncUpdaterStore.getState().syncStatus?.trustedPeers[0];
    setSyncBusy(true);
    try {
      if (peer) {
        await api.syncPullProfileFromPeer(profile.id, peer.nodeId);
        toast.success('已拉取手机最新 Cookie 与标签');
      } else {
        await api.syncDismissHandoffNotice(profile.id);
        toast.warning('当前无在线已配对手机，已清除提醒并准备打开窗口');
      }
      await Promise.all([refreshState(), useSyncUpdaterStore.getState().refreshSyncStatus()]);
      await handleOpenOrFocus();
    } catch (e) {
      toast.error(String(e));
    } finally {
      setSyncBusy(false);
    }
  };

  const handleDismissHandoff = async () => {
    setSyncBusy(true);
    try {
      await api.syncDismissHandoffNotice(profile.id);
      await Promise.all([refreshState(), useSyncUpdaterStore.getState().refreshSyncStatus()]);
      toast.info('已忽略手机接力提醒');
    } catch (e) {
      toast.error(String(e));
    } finally {
      setSyncBusy(false);
    }
  };

  const handleApplyProxy = async (directMode = false) => {
    setSwapping(true);
    try {
      if (runningSession) {
        if (directMode) {
          await api.hotSwapProxy(profile.id, '', false);
          toast.success('运行中已零重启切换为直连网络');
        } else if (selectedRouteId) {
          await api.hotSwapProxy(profile.id, selectedRouteId, true);
          toast.success('运行中已零重启热切代理线路');
        } else if (customProxy.trim()) {
          await api.hotSwapProxy(profile.id, customProxy.trim(), false);
          setCustomProxy('');
          toast.success('运行中已零重启切换自定义代理');
        } else {
          toast.warning('请选择代理库线路或输入新代理地址');
          return;
        }
      } else {
        if (directMode) {
          await api.saveProfile(profile.id, { ...profile.config, proxy: '' }, 1);
          toast.success('已切换为直连网络');
        } else if (selectedRouteId) {
          await api.assignProxiesToProfiles([profile.id], [selectedRouteId], false, false);
          toast.success('已绑定所选代理线路');
        } else if (customProxy.trim()) {
          await api.saveProfile(profile.id, { ...profile.config, proxy: customProxy.trim() }, 1);
          setCustomProxy('');
          toast.success('已更新自定义代理');
        } else {
          toast.warning('请选择代理库线路或输入新代理地址');
          return;
        }
      }
      await refreshState();
    } catch (e) {
      toast.error(String(e));
    } finally {
      setSwapping(false);
    }
  };

  const handleSyncGeo = async () => {
    try {
      await api.syncProfileGeoFromProxy(profile.id);
      await refreshState();
      toast.success('已根据代理出口 IP 同步时区、语言与经纬度');
    } catch (e) {
      toast.error(String(e));
    }
  };

  const handleCreateTab = async () => {
    const url = newTabUrl.trim() || 'https://browserleaks.com/ip';
    try {
      await api.createProfileTab(profile.id, url);
      setNewTabUrl('');
      await loadLiveTabs();
      toast.success('已在新标签页打开链接');
    } catch (e) {
      toast.error(String(e));
    }
  };

  const handleImportCookies = async () => {
    if (!cookieRawText.trim()) {
      toast.warning('请粘贴 JSON、Netscape 或 Cookie Header 文本');
      return;
    }
    try {
      const count = await api.importProfileCookies(
        profile.id,
        cookieRawText.trim(),
        cookieDomain.trim()
      );
      setCookieModalOpen(false);
      setCookieRawText('');
      setCookieDomain('');
      await loadCookies();
      toast.success(
        runningSession
          ? `已向运行中的内核实时写入 ${count} 条 Cookie`
          : `已 DPAPI 加密暂存 ${count} 条 Cookie，下次启动窗口自动注入`
      );
    } catch (e) {
      toast.error(String(e));
    }
  };

  const handleExportCookies = async (format: 'json' | 'netscape') => {
    try {
      if (!isTauriRuntime()) {
        toast.info('桌面运行态下将弹出系统文件保存框导出 Cookie');
        return;
      }
      const { save } = await import('@tauri-apps/plugin-dialog');
      const dest = await save({
        title: `导出 Cookie (${format.toUpperCase()})`,
        defaultPath: `${profile.config.name}-cookies.${format === 'json' ? 'json' : 'txt'}`,
      });
      if (!dest) return;
      const n = await api.exportProfileCookies(profile.id, format, dest);
      toast.success(`已导出 ${n} 条 Cookie`);
    } catch (e) {
      toast.error(String(e));
    }
  };

  const handleClearCookies = async () => {
    try {
      await api.clearProfileCookies(profile.id);
      setClearCookiesConfirmOpen(false);
      await loadCookies();
      toast.success('已清理该窗口 Cookie');
    } catch (e) {
      toast.error(String(e));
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

  return (
    <>
      <Sheet
        open={Boolean(inspectorProfileId)}
        onOpenChange={(open) => {
          if (!open) setInspectorProfileId(null);
        }}
        width={604}
        data-testid="profile-detail-drawer"
        title={
          <div className="flex items-center gap-2 min-w-0">
            <span className="inline-flex shrink-0">
              <OsIcon os={fp.os} size={16} />
            </span>
            <Tooltip content={profile.config.name}>
              <span
                data-testid="drawer-profile-title"
                className="truncate font-semibold text-ink min-w-0"
              >
                {profile.config.name}
              </span>
            </Tooltip>
            <Badge className="tabular-nums shrink-0">{formatProfileCode(profile.id)}</Badge>
            {runningSession ? (
              <Badge variant="success" className="tabular-nums shrink-0">
                <span className="h-1.5 w-1.5 rounded-full bg-success" />
                <span>PID {runningSession.pid}</span>
              </Badge>
            ) : (
              <Badge className="shrink-0">未运行</Badge>
            )}
          </div>
        }
        headerExtra={
          <div className="flex items-center gap-1">
            <Button
              size="xs"
              variant={runningSession ? 'outline' : 'primary'}
              onClick={() => void handleOpenOrFocus()}
            >
              {runningSession ? (
                <LocateFixed className="h-3 w-3 text-accent" />
              ) : (
                <Play className="h-3 w-3" />
              )}
              <span>{runningSession ? '定位' : '打开'}</span>
            </Button>
            {runningSession && (
              <Button size="xs" variant="danger-outline" onClick={() => void handleCloseProfile()}>
                <Square className="h-2.5 w-2.5" />
                <span>关闭</span>
              </Button>
            )}
            <Button
              size="xs"
              variant="outline"
              onClick={() => {
                setInspectorProfileId(null);
                openEditProfile(profile.id);
              }}
            >
              <Pencil className="h-3 w-3" />
              <span>编辑</span>
            </Button>
          </div>
        }
        bodyClassName="flex flex-col gap-3.5 pt-3"
      >
        {/* Live Runtime Mode & Process-Tree Memory Control Strip */}
        <div
          data-testid="drawer-runtime-strip"
          className="rounded-[10px] border border-hairline bg-subtle/50 px-3 py-2.5 flex flex-wrap items-center justify-between gap-2 text-[12px] shrink-0"
        >
          <div className="flex flex-wrap items-center gap-2 min-w-0">
            <Activity className="h-3.5 w-3.5 text-accent shrink-0" />
            {runningSession ? (
              <>
                <Badge
                  variant={
                    runningSession.launchMode === 'headless'
                      ? 'accent'
                      : runningSession.launchMode === 'stealth'
                        ? 'warning'
                        : 'success'
                  }
                >
                  {runningSession.launchMode === 'headless'
                    ? 'AI 无头后台'
                    : runningSession.launchMode === 'stealth'
                      ? '隐形后台'
                      : '可见桌面'}
                </Badge>
                <span className="tabular-nums text-ink-secondary">
                  {liveMemory && liveMemory.privateBytes > 0
                    ? `内存 ${formatBytes(liveMemory.privateBytes)} · 物理 ${formatBytes(
                        liveMemory.workingSetBytes
                      )} · ${liveMemory.processCount} 进程`
                    : `PID ${runningSession.pid} · 采样中...`}
                </span>
              </>
            ) : (
              <span className="text-ink-muted">支持普通可见、AI 无头后台与 0ms 隐形后台启动</span>
            )}
          </div>
          <div className="flex flex-wrap items-center gap-1 shrink-0">
            {runningSession ? (
              <>
                {(runningSession.cdpPort || runningSession.webdriverPort) && (
                  <Button
                    size="xs"
                    variant="soft"
                    data-testid="drawer-observe-ai-btn"
                    onClick={() => {
                      setInspectorProfileId(null);
                      setObserverProfileId(profile.id);
                    }}
                  >
                    <Eye className="h-3 w-3" />
                    <span>实时观察 AI</span>
                  </Button>
                )}
                {runningSession.launchMode !== 'visible' ? (
                  <Button
                    size="xs"
                    variant="outline"
                    data-testid="drawer-switch-visible-btn"
                    onClick={async () => {
                      try {
                        await api.switchProfileMode(profile.id, 'visible');
                        toast.success('已切换为可见桌面窗口');
                      } catch (e) {
                        toast.error(String(e));
                      }
                    }}
                  >
                    <Monitor className="h-3 w-3" />
                    <span>切为可见</span>
                  </Button>
                ) : (
                  <>
                    <Button
                      size="xs"
                      variant="outline"
                      data-testid="drawer-switch-stealth-btn"
                      onClick={async () => {
                        try {
                          await api.switchProfileMode(profile.id, 'stealth');
                          toast.success('已 0ms 收起至隐形后台');
                        } catch (e) {
                          toast.error(String(e));
                        }
                      }}
                    >
                      <EyeOff className="h-3 w-3" />
                      <span>隐形后台</span>
                    </Button>
                    <Button
                      size="xs"
                      variant="outline"
                      data-testid="drawer-switch-headless-btn"
                      onClick={async () => {
                        try {
                          await api.switchProfileMode(profile.id, 'headless');
                          toast.success('已切回 AI 无头后台');
                        } catch (e) {
                          toast.error(String(e));
                        }
                      }}
                    >
                      <Ghost className="h-3 w-3" />
                      <span>切回无头</span>
                    </Button>
                  </>
                )}
              </>
            ) : (
              <>
                <Button
                  size="xs"
                  variant="outline"
                  data-testid="drawer-desktop-shortcut-btn"
                  onClick={async () => {
                    try {
                      const res = await flagshipApi.createDesktopShortcut(profile.id);
                      toast.success(`已创建桌面快捷方式：${res.shortcutPath}`);
                    } catch (e) {
                      toast.error(String(e));
                    }
                  }}
                >
                  <Monitor className="h-3 w-3" />
                  <span>桌面快捷方式</span>
                </Button>
                <Button
                  size="xs"
                  variant="outline"
                  data-testid="drawer-open-headless-btn"
                  onClick={async () => {
                    try {
                      await api.openProfile(profile.id, 'headless');
                      toast.success(`已以 AI 无头后台启动「${profile.config.name}」`);
                    } catch (e) {
                      toast.error(String(e));
                    }
                  }}
                >
                  <Ghost className="h-3 w-3" />
                  <span>AI 无头启动</span>
                </Button>
                <Button
                  size="xs"
                  variant="outline"
                  data-testid="drawer-open-stealth-btn"
                  onClick={async () => {
                    try {
                      await api.openProfile(profile.id, 'stealth');
                      toast.success(`已以隐形后台启动「${profile.config.name}」`);
                    } catch (e) {
                      toast.error(String(e));
                    }
                  }}
                >
                  <EyeOff className="h-3 w-3" />
                  <span>隐形后台启动</span>
                </Button>
              </>
            )}
          </div>
        </div>

        {/* Anti-Collision Phone Handoff Banner inside Drawer */}
        {profile.phoneHandoffPending && (
          <div
            data-testid="drawer-phone-handoff-banner"
            className="rounded-[10px] border border-warning/35 bg-warning-soft/75 px-3 py-2.5 flex flex-wrap items-center justify-between gap-2 text-[12px] shrink-0"
          >
            <div className="flex items-center gap-2 min-w-0 flex-1">
              <Smartphone className="h-4 w-4 text-warning shrink-0" />
              <span className="text-ink leading-snug">
                该环境刚在手机端使用，建议先拉取最新 Cookie 与标签后再打开，避免同 Cookie 撞号
              </span>
            </div>
            <div className="flex items-center gap-1.5 shrink-0">
              <Button
                size="xs"
                variant="soft"
                loading={syncBusy}
                onClick={() => void handlePullHandoffAndOpen()}
              >
                立即拉取并打开
              </Button>
              <Button
                size="xs"
                variant="outline"
                disabled={syncBusy}
                onClick={() => void handleDismissHandoff()}
              >
                忽略提醒
              </Button>
            </div>
          </div>
        )}

        {/* Time-Machine Snapshots Quick Strip */}
        <div
          data-testid="drawer-snapshots-strip"
          className="rounded-[10px] border border-hairline bg-subtle/60 px-3 py-2 flex flex-col gap-2 shrink-0"
        >
          <div className="flex flex-wrap items-center justify-between gap-2">
            <span className="text-[12px] font-semibold text-ink">
              时间机器快照 ({snapshots.length}) · SHA-256 校验防篡改
            </span>
            <div className="flex items-center gap-1.5">
              <Input
                size="sm"
                style={{ width: 148 }}
                data-testid="drawer-snapshot-label-input"
                placeholder="快照备注（如：养号完成）"
                value={snapLabel}
                onChange={(e) => setSnapLabel(e.target.value)}
              />
              <Button
                size="xs"
                variant="outline"
                data-testid="drawer-create-snapshot-btn"
                loading={snapBusy}
                onClick={async () => {
                  setSnapBusy(true);
                  try {
                    const meta = await flagshipApi.createSnapshot(
                      profile.id,
                      snapLabel.trim() || '环境基线快照'
                    );
                    setSnapLabel('');
                    setSnapshots((prev) => [meta, ...prev]);
                    toast.success(`已创建快照「${meta.label}」`);
                  } catch (e) {
                    toast.error(String(e));
                  } finally {
                    setSnapBusy(false);
                  }
                }}
              >
                <span>打快照</span>
              </Button>
            </div>
          </div>
          {snapshots.length > 0 && (
            <div className="flex flex-wrap gap-1.5">
              {snapshots.slice(0, 4).map((sn) => (
                <div
                  key={sn.id}
                  data-testid={`snapshot-chip-${sn.id}`}
                  className="inline-flex items-center gap-1.5 rounded-[8px] border border-hairline bg-canvas px-2 py-1 text-[11px]"
                >
                  <span className="font-medium text-ink">{sn.label}</span>
                  <span className="text-ink-muted tabular-nums">
                    {sn.cookieCount}C/{sn.tabCount}T
                  </span>
                  <button
                    type="button"
                    className="text-accent hover:underline cursor-pointer"
                    onClick={async () => {
                      try {
                        await flagshipApi.restoreSnapshot(profile.id, sn.id);
                        await refreshState();
                        toast.success(`已回滚至快照「${sn.label}」`);
                      } catch (e) {
                        toast.error(String(e));
                      }
                    }}
                  >
                    回滚
                  </button>
                  <button
                    type="button"
                    aria-label="删除快照"
                    className="text-danger hover:underline cursor-pointer"
                    onClick={async () => {
                      await flagshipApi.deleteSnapshot(profile.id, sn.id);
                      setSnapshots((prev) => prev.filter((x) => x.id !== sn.id));
                    }}
                  >
                    ×
                  </button>
                </div>
              ))}
            </div>
          )}
        </div>

        {/* Sliding Base UI Tabs */}
        <div className="shrink-0">
          <SegmentedTabs
            value={activeTab}
            onValueChange={setActiveTab}
            className="w-full"
            items={[
              { value: 'overview', label: '指纹与内核' },
              { value: 'proxy', label: '代理与流量' },
              {
                value: 'tabs',
                label: '实时标签页',
                badge: runningSession ? tabs.length || runningSession.tabsCount : undefined,
              },
              { value: 'accounts', label: '账号与 Cookie' },
              {
                value: 'bookmarks',
                label: '书签栏',
                badge: profile.bookmarksCount,
                'data-testid': 'drawer-tab-bookmarks',
              },
            ]}
          />
        </div>

        {/* TAB 1: Overview */}
        {activeTab === 'overview' && (
          <div className="flex flex-col gap-3">
            <div className="rounded-[10px] bg-subtle border border-hairline p-3 flex flex-col gap-2.5">
              <div className="flex items-start justify-between gap-2 flex-wrap">
                <div>
                  <div className="text-[11px] text-ink-muted">当前实际解析的独立内核</div>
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
                  <Button size="xs" variant="outline" onClick={() => void handleSyncGeo()}>
                    同步代理地理
                  </Button>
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
                      <div className="w-[220px] flex flex-col gap-2">
                        <div className="text-[12.5px] font-semibold text-ink">清理本地缓存？</div>
                        <div className="text-[11.5px] text-ink-secondary">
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

            {/* Anti-detect Consistency Audit */}
            <div
              data-testid="drawer-antidetect-audit"
              className="rounded-[10px] bg-canvas border border-hairline p-3 flex flex-col gap-2"
            >
              <div className="flex items-center justify-between gap-2">
                <span className="inline-flex items-center gap-1.5 text-[12.5px] font-semibold text-ink">
                  <ShieldCheck
                    className={cn('h-3.5 w-3.5', hasVersionMismatch ? 'text-warning' : 'text-success')}
                  />
                  <span>防关联一致性体检</span>
                </span>
                {hasVersionMismatch && !runningSession && (
                  <Button size="xs" variant="accent" onClick={() => void handleAlignKernelVersion()}>
                    一键对齐 v{activeEngineMajor}
                  </Button>
                )}
              </div>
              <div className="flex flex-wrap gap-1.5">
                <Badge variant={kernelMeta.isFingerprintPatched ? 'success' : 'accent'}>
                  {kernelMeta.isFingerprintPatched ? '✓ C++ 底层指纹核' : '○ CDP + Stealth 模式'}
                </Badge>
                <Badge variant={hasVersionMismatch ? 'warning' : 'success'}>
                  {hasVersionMismatch
                    ? `⚠ 版本撕裂：配置 v${fp.browserVersion} ≠ 实机 v${activeEngineMajor}`
                    : `✓ UA / Client Hints 对齐 v${fp.browserVersion}`}
                </Badge>
                <Badge variant={fp.webrtc !== 'real' ? 'success' : 'warning'}>
                  {fp.webrtc !== 'real' ? '✓ WebRTC 防泄漏已启用' : '⚠ WebRTC 真实直连'}
                </Badge>
                <Badge variant={fp.timezoneMode !== 'system' ? 'success' : 'default'}>
                  {fp.timezoneMode !== 'system' ? `✓ 时区隔离 ${fp.timezone}` : '○ 跟随本机时区'}
                </Badge>
                <Badge variant={fp.portScanProtection ? 'success' : 'default'}>
                  {fp.portScanProtection ? '✓ 端口扫描防护' : '○ 端口防护关闭'}
                </Badge>
              </div>
            </div>

            {/* Phone Sync & Handoff Compact Strip */}
            <div
              data-testid="drawer-phone-sync-bar"
              className="rounded-[10px] bg-canvas border border-hairline px-3 py-2.5 flex flex-wrap items-center justify-between gap-2"
            >
              <div className="flex items-center gap-2 min-w-0">
                <Smartphone
                  className={cn(
                    'h-4 w-4 shrink-0',
                    profile.syncToPhone ? 'text-accent' : 'text-ink-muted'
                  )}
                />
                <div className="min-w-0">
                  <div className="flex items-center gap-1.5 text-[12.5px] font-medium text-ink">
                    <span>同步到手机「电脑互通」</span>
                    {profile.syncToPhone && (
                      <Badge variant="accent" className="text-[10px] py-0 tabular-nums">
                        Rev {profile.syncRevision || 1}
                      </Badge>
                    )}
                  </div>
                  <div className="text-[11px] text-ink-muted">
                    桌面 46 项指纹保持原样，仅双向同步 Cookie、2FA 与代理隧道
                  </div>
                </div>
              </div>
              <div className="flex items-center gap-2 shrink-0 flex-wrap">
                {profile.syncToPhone && trustedPeers.length > 0 && (
                  <Popover
                    open={sendLinkOpen}
                    onOpenChange={setSendLinkOpen}
                    align="end"
                    trigger={
                      <Button size="xs" variant="soft" data-testid="drawer-send-link-to-phone-btn">
                        <Link2 className="h-3 w-3" />
                        <span>发链接到手机该环境</span>
                      </Button>
                    }
                    content={
                      <div className="w-[292px] flex flex-col gap-2">
                        <div className="text-[12.5px] font-semibold text-ink">
                          定向发送至手机「{profile.config.name}」
                        </div>
                        <div className="text-[11px] text-ink-muted leading-snug">
                          直达手机端该环境的独立收件箱，不写入手机系统剪贴板。
                        </div>
                        <Input
                          size="sm"
                          data-testid="drawer-send-link-input"
                          placeholder="粘贴 https:// 链接或短文本..."
                          value={sendLinkText}
                          onChange={(e) => setSendLinkText(e.target.value)}
                          onKeyDown={(e) => {
                            if (e.key === 'Enter') void handleSendScopedLinkToPhone();
                          }}
                        />
                        <div className="flex justify-end gap-1.5 pt-0.5">
                          <Button size="xs" variant="outline" onClick={() => setSendLinkOpen(false)}>
                            取消
                          </Button>
                          <Button
                            size="xs"
                            variant="soft"
                            loading={sendingLink}
                            disabled={!sendLinkText.trim()}
                            data-testid="drawer-send-link-submit"
                            onClick={() => void handleSendScopedLinkToPhone()}
                          >
                            发送
                          </Button>
                        </div>
                      </div>
                    }
                  />
                )}
                <Button
                  size="xs"
                  variant="outline"
                  loading={syncBusy}
                  onClick={() => void handleHandoffToPhone()}
                >
                  <Send className="h-3 w-3" />
                  <span>接力到手机</span>
                </Button>
                <Switch
                  size="sm"
                  aria-label="同步到手机电脑互通"
                  checked={Boolean(profile.syncToPhone)}
                  disabled={syncBusy}
                  onCheckedChange={(v) => void handleTogglePhoneSync(v)}
                />
              </div>
            </div>

            {/* Clean Hairline Spec Matrix */}
            <div className="grid grid-cols-2 rounded-[10px] border border-hairline overflow-hidden bg-canvas text-[12px]">
              {specRows.map((item) => (
                <div
                  key={item.label}
                  className={cn(
                    'flex flex-col gap-0.5 border-b border-r border-hairline px-3 py-2',
                    item.full && 'col-span-2 border-r-0'
                  )}
                >
                  <span className="text-[11px] font-medium text-ink-muted">{item.label}</span>
                  <div className="text-ink leading-snug">{item.value}</div>
                </div>
              ))}
              {profile.config.note && (
                <div className="col-span-2 flex flex-col gap-1 px-3 py-2.5 bg-subtle/40">
                  <span className="text-[11px] font-medium text-ink-muted">运营交接备注</span>
                  <div
                    data-testid="drawer-profile-note"
                    className="luma-selectable whitespace-pre-wrap text-[12.5px] leading-relaxed text-ink"
                  >
                    {profile.config.note}
                  </div>
                </div>
              )}
            </div>
          </div>
        )}

        {/* TAB 2: Proxy & Traffic */}
        {activeTab === 'proxy' && (
          <div className="flex flex-col gap-3">
            <div className="rounded-[10px] bg-subtle border border-hairline p-3">
              <div className="flex items-center justify-between gap-2 mb-1.5">
                <span className="text-[11.5px] text-ink-muted">当前绑定出口线路</span>
                {profile.hasProxyAuth && (
                  <Badge variant="success">
                    <ShieldCheck className="h-3 w-3" />
                    <span>DPAPI 凭据保护</span>
                  </Badge>
                )}
              </div>
              <div className="flex items-center gap-2">
                {countryCode ? (
                  <CountryFlagCircle code={countryCode} size={18} />
                ) : (
                  <Globe className="h-4 w-4 text-ink-secondary" />
                )}
                <span className="text-[13px] font-semibold text-ink">
                  {profile.proxyDisplay || '本机网络（自动跟随 Windows 系统代理）'}
                </span>
                {countryCode && <Badge>{COUNTRY_NAMES[countryCode] || countryCode}</Badge>}
              </div>
            </div>

            {runningSession?.bridge && (
              <div className="grid grid-cols-3 gap-2">
                <div className="rounded-[9px] bg-subtle border border-hairline px-3 py-2">
                  <div className="text-[11px] text-ink-muted">本地桥接端口</div>
                  <div className="mt-0.5 text-[13.5px] font-semibold tabular-nums text-ink">
                    127.0.0.1:{runningSession.bridge.port}
                  </div>
                </div>
                <div className="rounded-[9px] bg-subtle border border-hairline px-3 py-2">
                  <div className="text-[11px] text-ink-muted">实时上行 / 下行</div>
                  <div className="mt-0.5 text-[13px] font-semibold tabular-nums text-ink">
                    ↑ {formatBytes(runningSession.bridge.bytesUp)} · ↓{' '}
                    {formatBytes(runningSession.bridge.bytesDown)}
                  </div>
                </div>
                <div className="rounded-[9px] bg-subtle border border-hairline px-3 py-2">
                  <div className="text-[11px] text-ink-muted">活跃 / 累计连接</div>
                  <div className="mt-0.5 text-[13.5px] font-semibold tabular-nums text-ink">
                    {runningSession.bridge.active} / {runningSession.bridge.connections}
                  </div>
                </div>
              </div>
            )}

            <div className="rounded-[10px] bg-canvas border border-hairline p-3.5 flex flex-col gap-2.5">
              <div className="flex items-center gap-1.5 text-[13px] font-semibold text-ink">
                <ArrowDownUp className="h-3.5 w-3.5 text-accent" />
                <span>{runningSession ? '运行中零重启热切代理' : '快速更换或绑定代理线路'}</span>
              </div>
              <Select
                allowClear
                className="w-full"
                placeholder="从代理 IP 库选择线路（支持 DPAPI 加密凭据安全下发）"
                value={selectedRouteId || null}
                onValueChange={(v) => setSelectedRouteId(v || '')}
                options={(bootstrap?.routes || []).map((r) => ({
                  value: r.id,
                  label: `${r.name} · ${r.addressDisplay}${
                    r.lastLatencyMs ? ` (${r.lastLatencyMs}ms)` : ''
                  }`,
                }))}
              />
              <Input
                placeholder="或直接粘贴临时代理（http/socks5://user:pass@host:port 或 ip:port:user:pass）"
                value={customProxy}
                onChange={(e) => setCustomProxy(e.target.value)}
              />
              <div className="flex items-center gap-2 pt-0.5">
                <Button
                  variant="primary"
                  loading={swapping}
                  onClick={() => void handleApplyProxy(false)}
                >
                  {runningSession ? '立即热切代理' : '保存代理'}
                </Button>
                <Button
                  variant="outline"
                  loading={swapping}
                  onClick={() => void handleApplyProxy(true)}
                >
                  切换为直连
                </Button>
              </div>
            </div>
          </div>
        )}

        {/* TAB 3: Live CDP Tabs */}
        {activeTab === 'tabs' &&
          (!runningSession ? (
            <LumaEmptyState
              compact
              icon={<Globe className="h-5 w-5" />}
              title="窗口尚未运行"
              description="启动真实独立内核后，可通过持久 CDP 实时查看、切换或关闭该窗口内所有网页标签。"
              ctaLabel="立即启动窗口"
              ctaIcon={<Play className="h-3.5 w-3.5" />}
              onCta={() => void handleOpenOrFocus()}
            />
          ) : (
            <div className="flex flex-col gap-3">
              <div className="flex items-center gap-1.5">
                <Input
                  containerClassName="flex-1"
                  data-testid="drawer-tab-input"
                  placeholder="输入网址打开新标签页，如 https://browserleaks.com/ip"
                  value={newTabUrl}
                  onChange={(e) => setNewTabUrl(e.target.value)}
                  onKeyDown={(e) => {
                    if (e.key === 'Enter') void handleCreateTab();
                  }}
                />
                <Button
                  variant="primary"
                  data-testid="drawer-tab-create-btn"
                  onClick={() => void handleCreateTab()}
                >
                  <Plus className="h-3.5 w-3.5" />
                  <span>新建</span>
                </Button>
                <Button
                  variant="outline"
                  size="icon"
                  aria-label="刷新标签页"
                  loading={tabsLoading}
                  onClick={() => void loadLiveTabs()}
                >
                  {!tabsLoading && <RefreshCw className="h-3.5 w-3.5" />}
                </Button>
              </div>

              {tabs.length === 0 ? (
                <LumaEmptyState
                  compact
                  icon={<Layers className="h-5 w-5" />}
                  title="暂无可操控的 CDP 页面标签"
                  description="新建标签页或点击刷新重新拉取当前窗口打开的页面。"
                />
              ) : (
                <div className="flex flex-col gap-1.5">
                  {tabs.map((t) => (
                    <div
                      key={t.id}
                      data-testid="drawer-tab-item"
                      className="flex items-center justify-between gap-2.5 rounded-[9px] bg-subtle border border-hairline px-3 py-2"
                    >
                      <div className="min-w-0 flex-1">
                        <div className="truncate text-[12.5px] font-semibold text-ink">
                          {t.title || '新标签页'}
                        </div>
                        <div className="truncate text-[11.5px] text-ink-muted">{t.url}</div>
                      </div>
                      <div className="flex items-center gap-1 shrink-0">
                        <Tooltip content="切换到该标签页">
                          <Button
                            size="icon-xs"
                            variant="outline"
                            aria-label="切换到该标签页"
                            data-testid={`drawer-tab-activate-${t.id}`}
                            onClick={async () => {
                              await api.activateProfileTab(profile.id, t.id);
                              toast.success('已激活标签页');
                            }}
                          >
                            <ExternalLink className="h-3 w-3" />
                          </Button>
                        </Tooltip>
                        <Tooltip content="关闭该标签页">
                          <Button
                            size="icon-xs"
                            variant="danger-outline"
                            aria-label="关闭该标签页"
                            data-testid={`drawer-tab-close-${t.id}`}
                            onClick={async () => {
                              await api.closeProfileTab(profile.id, t.id);
                              await loadLiveTabs();
                            }}
                          >
                            <X className="h-3 w-3" />
                          </Button>
                        </Tooltip>
                      </div>
                    </div>
                  ))}
                </div>
              )}
            </div>
          ))}

        {/* TAB 4: Accounts & Cookies */}
        {activeTab === 'accounts' && (
          <div className="flex flex-col gap-4">
            <div className="flex flex-col gap-2">
              <div className="flex items-center gap-1.5 text-[13px] font-semibold text-ink">
                <KeyRound className="h-3.5 w-3.5 text-accent" />
                <span>绑定平台账号 ({linkedAccounts.length})</span>
              </div>
              {linkedAccounts.length === 0 ? (
                <div className="rounded-[9px] bg-subtle border border-hairline p-3 text-[12px] text-ink-muted">
                  暂无关联平台账号，可在左侧「平台账号」页绑定该窗口并托管加密密码与 2FA。
                </div>
              ) : (
                <div className="flex flex-col gap-2.5">
                  {linkedAccounts.map((acc) => {
                    const totp = totpMap[acc.id];
                    const rem = totp?.remaining ?? 0;
                    const pct = Math.max(0, Math.min(100, (rem / 30) * 100));
                    return (
                      <div
                        key={acc.id}
                        data-testid={`drawer-account-card-${acc.id}`}
                        className="rounded-[11px] bg-subtle border border-strong/70 p-3 flex flex-col gap-2.5"
                      >
                        <div className="flex items-start justify-between gap-2">
                          <div className="min-w-0">
                            <div className="flex items-center gap-1.5">
                              <Badge variant="accent" className="py-0 text-[10.5px]">
                                {acc.platform}
                              </Badge>
                              <span className="truncate text-[13px] font-semibold text-ink">
                                {acc.username}
                              </span>
                            </div>
                            {acc.url && (
                              <div className="mt-0.5 truncate text-[11px] text-ink-muted">
                                {acc.url}
                              </div>
                            )}
                          </div>
                          {acc.url && (
                            <Button
                              size="xs"
                              variant="outline"
                              data-testid={`drawer-acc-open-url-${acc.id}`}
                              onClick={async () => {
                                try {
                                  if (runningSession) {
                                    await api.createProfileTab(profile.id, acc.url);
                                    toast.success(`已在当前运行窗口打开 ${acc.platform} 登录页`);
                                  } else {
                                    await api.openProfile(profile.id);
                                    toast.success(`正在启动窗口以打开 ${acc.platform}`);
                                  }
                                } catch (e) {
                                  toast.error(String(e));
                                }
                              }}
                            >
                              <ExternalLink className="h-3 w-3" />
                              <span>直开登录页</span>
                            </Button>
                          )}
                        </div>

                        {acc.hasTotp && (
                          <div className="rounded-[9px] bg-canvas border border-hairline px-3 py-2 flex items-center justify-between gap-3">
                            <div className="flex flex-col gap-1 min-w-0 flex-1">
                              <div className="flex items-center justify-between text-[11px] text-ink-muted">
                                <span>动态 2FA 验证码</span>
                                <span
                                  className={cn(
                                    'tabular-nums font-semibold',
                                    rem <= 5 ? 'text-warning' : 'text-ink-secondary'
                                  )}
                                >
                                  {totp ? `${rem}s 后刷新` : '计算中...'}
                                </span>
                              </div>
                              <div
                                data-testid={`drawer-totp-code-${acc.id}`}
                                className="tabular-nums font-mono text-[22px] font-bold tracking-[0.14em] text-accent leading-tight"
                              >
                                {totp ? `${totp.code.slice(0, 3)} ${totp.code.slice(3)}` : '••• •••'}
                              </div>
                              <div className="h-1 w-full overflow-hidden rounded-full bg-subtle mt-0.5">
                                <div
                                  style={{ width: `${pct}%` }}
                                  className={cn(
                                    'h-full rounded-full transition-[width] duration-700 ease-linear',
                                    rem <= 5 ? 'bg-warning' : 'bg-accent'
                                  )}
                                />
                              </div>
                            </div>
                            <Button
                              size="sm"
                              variant="primary"
                              data-testid={`drawer-copy-2fa-${acc.id}`}
                              onClick={async () => {
                                const res = await api.copyAccountTotp(acc.id);
                                toast.success(`2FA 验证码 ${res.code} 已复制`);
                              }}
                            >
                              <Copy className="h-3.5 w-3.5" />
                              <span>复制 2FA</span>
                            </Button>
                          </div>
                        )}

                        <div className="flex flex-wrap items-center gap-1.5">
                          <Button
                            size="xs"
                            variant="outline"
                            onClick={async () => {
                              try {
                                if (isTauriRuntime()) await api.copyToClipboard(acc.username);
                                else if (navigator.clipboard)
                                  await navigator.clipboard.writeText(acc.username);
                                toast.success('已复制账号用户名');
                              } catch (e) {
                                toast.error(String(e));
                              }
                            }}
                          >
                            <Copy className="h-3 w-3" />
                            <span>复制账号</span>
                          </Button>
                          {acc.hasPassword && (
                            <Button
                              size="xs"
                              variant="outline"
                              onClick={async () => {
                                await api.copyAccountPassword(acc.id);
                                toast.success('密码已通过安全通道复制到剪贴板');
                              }}
                            >
                              <Copy className="h-3 w-3" />
                              <span>复制密码</span>
                            </Button>
                          )}
                        </div>
                      </div>
                    );
                  })}
                </div>
              )}
            </div>

            <div className="flex flex-col gap-2">
              <div className="flex flex-wrap items-center justify-between gap-2">
                <div className="inline-flex items-center gap-1.5 text-[13px] font-semibold text-ink">
                  <Layers className="h-3.5 w-3.5 text-accent" />
                  <span>Cookie 管理 ({cookies?.count ?? 0})</span>
                  {cookies && (
                    <Badge
                      variant={cookies.live ? 'success' : cookies.count > 0 ? 'warning' : 'default'}
                      data-testid="drawer-cookie-mode-badge"
                    >
                      {cookies.live
                        ? '● 实时 CDP 读取'
                        : cookies.count > 0
                          ? '○ 离线 DPAPI 暂存待注入'
                          : '离线空闲'}
                    </Badge>
                  )}
                </div>
                <div className="flex flex-wrap items-center gap-1">
                  <Button
                    size="xs"
                    variant="accent"
                    data-testid="drawer-cookie-import-btn"
                    onClick={() => setCookieModalOpen(true)}
                  >
                    导入 Cookie
                  </Button>
                  <Button
                    size="xs"
                    variant="outline"
                    data-testid="drawer-cookie-transfer-btn"
                    onClick={() => setCookieTransferOpen(true)}
                  >
                    <ArrowRightLeft className="h-3 w-3" />
                    <span>跨窗同步</span>
                  </Button>
                  <Button size="xs" variant="outline" onClick={() => void handleExportCookies('json')}>
                    导出 JSON
                  </Button>
                  <Button
                    size="icon-xs"
                    variant="outline"
                    aria-label="刷新 Cookie 列表"
                    loading={cookiesLoading}
                    onClick={() => void loadCookies()}
                  >
                    {!cookiesLoading && <RefreshCw className="h-3 w-3" />}
                  </Button>
                  <Popover
                    open={clearCookiesConfirmOpen}
                    onOpenChange={setClearCookiesConfirmOpen}
                    align="end"
                    trigger={
                      <Button size="icon-xs" variant="danger-outline" aria-label="清空全部 Cookie">
                        <Trash2 className="h-3 w-3" />
                      </Button>
                    }
                    content={
                      <div className="w-[200px] flex flex-col gap-2">
                        <div className="text-[12.5px] font-semibold text-ink">清空全部 Cookie？</div>
                        <div className="flex justify-end gap-1.5">
                          <Button
                            size="xs"
                            variant="outline"
                            onClick={() => setClearCookiesConfirmOpen(false)}
                          >
                            取消
                          </Button>
                          <Button size="xs" variant="danger" onClick={() => void handleClearCookies()}>
                            确认清空
                          </Button>
                        </div>
                      </div>
                    }
                  />
                </div>
              </div>

              {!cookies || cookies.count === 0 ? (
                <div className="rounded-[9px] bg-subtle border border-hairline p-3 text-[12px] text-ink-muted leading-relaxed">
                  当前无可读 Cookie（支持 JSON / Netscape / Cookie Header 一键导入，离线导入将 DPAPI
                  加密暂存并于下次启动自动经持久 CDP 注入）。
                </div>
              ) : (
                <div className="flex flex-col gap-2">
                  <div className="flex flex-wrap gap-1">
                    <button
                      type="button"
                      onClick={() => setCookieDomainFilter('')}
                      className={cn(
                        'rounded-[6px] px-2 py-0.5 text-[11px] font-medium border cursor-pointer tabular-nums',
                        cookieDomainFilter === ''
                          ? 'bg-accent-soft border-accent/30 text-accent'
                          : 'bg-subtle border-hairline text-ink-secondary hover:bg-hover'
                      )}
                    >
                      全部域名 ({cookies.count})
                    </button>
                    {cookies.domains.slice(0, 10).map(([dom, cnt]) => (
                      <button
                        key={dom}
                        type="button"
                        onClick={() => setCookieDomainFilter(cookieDomainFilter === dom ? '' : dom)}
                        className={cn(
                          'rounded-[6px] px-2 py-0.5 text-[11px] font-medium border cursor-pointer tabular-nums',
                          cookieDomainFilter === dom
                            ? 'bg-accent-soft border-accent/30 text-accent'
                            : 'bg-subtle border-hairline text-ink-secondary hover:bg-hover'
                        )}
                      >
                        {dom} ({cnt})
                      </button>
                    ))}
                  </div>
                  <div className="max-h-[220px] overflow-y-auto flex flex-col gap-1">
                    {cookies.items
                      .filter((c) => !cookieDomainFilter || c.domain === cookieDomainFilter)
                      .slice(0, 50)
                      .map((c, idx) => (
                        <div
                          key={`${c.domain}-${c.name}-${idx}`}
                          data-testid="drawer-cookie-item"
                          className="flex items-center justify-between gap-2 rounded-[7px] bg-subtle border border-hairline px-2.5 py-1.5 text-[12px]"
                        >
                          <div className="flex items-center gap-1.5 min-w-0">
                            <span className="font-semibold text-ink truncate">{c.name}</span>
                            {c.httpOnly && <Badge className="text-[10px] py-0">HttpOnly</Badge>}
                            {c.secure && (
                              <Badge variant="success" className="text-[10px] py-0">
                                Secure
                              </Badge>
                            )}
                          </div>
                          <span className="tabular-nums truncate text-[11.5px] text-ink-muted">
                            {c.domain} · {c.maskedValue}
                          </span>
                        </div>
                      ))}
                  </div>
                </div>
              )}
            </div>
          </div>
        )}

        {/* TAB 5: Bookmarks */}
        {activeTab === 'bookmarks' && (
          <div data-testid="drawer-bookmarks-panel" className="flex flex-col gap-3">
            <div className="rounded-[9px] bg-subtle border border-hairline px-3 py-2.5 text-[12px] leading-relaxed text-ink-secondary">
              此处配置的业务书签会在启动独立 Fingerprint-Chromium / Chrome
              时无损合并写入原生书签栏（自动保留浏览器内自建书签不覆盖，并自动开启书签栏显示）。
            </div>

            <div className="flex flex-wrap items-center gap-1.5">
              <Input
                size="sm"
                data-testid="drawer-bm-title-input"
                placeholder="书签名称（如：Amazon 后台）"
                className="w-[155px]"
                value={bmTitle}
                onChange={(e) => setBmTitle(e.target.value)}
              />
              <Input
                size="sm"
                data-testid="drawer-bm-url-input"
                placeholder="https://sellercentral.amazon.com/"
                containerClassName="flex-1 min-w-[180px]"
                value={bmUrl}
                onChange={(e) => setBmUrl(e.target.value)}
                onKeyDown={(e) => {
                  if (e.key === 'Enter') void handleAddBookmark();
                }}
              />
              <Button
                size="sm"
                variant="primary"
                data-testid="drawer-bm-add-btn"
                loading={bmSaving}
                onClick={() => void handleAddBookmark()}
              >
                <Plus className="h-3.5 w-3.5" />
                <span>添加书签</span>
              </Button>
            </div>

            {bmLoading ? (
              <div className="rounded-[9px] bg-subtle border border-hairline py-6 text-center text-[12px] text-ink-muted">
                正在读取书签列表...
              </div>
            ) : bookmarks.length === 0 ? (
              <LumaEmptyState
                compact
                icon={<Bookmark className="h-5 w-5" />}
                title="尚未配置集中书签"
                description="在上方添加常用店铺后台链接，或在窗口列表批量下发至多个窗口。"
              />
            ) : (
              <div className="flex flex-col gap-1.5">
                {bookmarks.map((bm, idx) => (
                  <div
                    key={bm.url}
                    data-testid="drawer-bm-item"
                    className="flex items-center justify-between gap-2 rounded-[9px] bg-subtle border border-hairline px-3 py-2"
                  >
                    <div className="flex items-center gap-2 min-w-0">
                      <Bookmark className="h-3.5 w-3.5 text-accent shrink-0" />
                      <div className="min-w-0">
                        <div className="truncate text-[12.5px] font-semibold text-ink">{bm.title}</div>
                        <div className="luma-selectable truncate text-[11.5px] text-ink-muted">
                          {bm.url}
                        </div>
                      </div>
                    </div>
                    <div className="flex items-center gap-1 shrink-0">
                      {runningSession && (
                        <Tooltip content="在当前运行窗口打开此书签">
                          <Button
                            size="icon-xs"
                            variant="ghost"
                            aria-label={`打开书签 ${bm.title}`}
                            onClick={async () => {
                              await api.createProfileTab(profile.id, bm.url);
                              toast.success(`已在窗口中打开「${bm.title}」`);
                            }}
                          >
                            <ExternalLink className="h-3.5 w-3.5" />
                          </Button>
                        </Tooltip>
                      )}
                      <Button
                        size="icon-xs"
                        variant="ghost"
                        className="text-danger hover:bg-danger-soft hover:text-danger"
                        aria-label={`删除书签 ${bm.title}`}
                        data-testid={`drawer-bm-del-${idx}`}
                        loading={bmSaving}
                        onClick={() => void handleDeleteBookmark(bm.url)}
                      >
                        <Trash2 className="h-3.5 w-3.5" />
                      </Button>
                    </div>
                  </div>
                ))}
              </div>
            )}
          </div>
        )}
      </Sheet>

      {/* Cookie Import Dialog */}
      <Dialog
        open={cookieModalOpen}
        onOpenChange={setCookieModalOpen}
        width={540}
        data-testid="cookie-import-modal"
        title="导入 Cookie（支持 JSON / Netscape / Header）"
        footer={
          <>
            <Button variant="outline" onClick={() => setCookieModalOpen(false)}>
              取消
            </Button>
            <Button variant="primary" onClick={() => void handleImportCookies()}>
              {cookiePreview ? `确认导入 (${cookiePreview.count} 条)` : '确认导入'}
            </Button>
          </>
        }
      >
        <div className="flex flex-col gap-3">
          <Input
            data-testid="cookie-import-domain-input"
            placeholder="默认域名（仅导入 Cookie Header 如 a=1; b=2 时需要，例如 .amazon.com）"
            value={cookieDomain}
            onChange={(e) => setCookieDomain(e.target.value)}
          />
          <Textarea
            rows={7}
            data-testid="cookie-import-textarea"
            placeholder="粘贴 JSON 数组、Netscape cookies.txt 或 Cookie Header 字符串..."
            value={cookieRawText}
            onChange={(e) => setCookieRawText(e.target.value)}
          />
          {cookiePreview && (
            <div
              data-testid="cookie-import-preview"
              className="rounded-[9px] bg-subtle border border-hairline p-2.5 flex flex-col gap-1.5 text-[12px]"
            >
              <div className="flex flex-wrap items-center gap-1.5">
                <Badge variant="success">自动识别：{cookiePreview.format.toUpperCase()}</Badge>
                <Badge variant="accent" className="tabular-nums">
                  共 {cookiePreview.count} 条有效 Cookie
                </Badge>
                <Badge>{runningSession ? '实时 CDP 立即写入' : 'DPAPI 加密暂存 · 下次启动注入'}</Badge>
              </div>
              <div className="text-ink-muted">
                涵盖域名：{cookiePreview.domains.map(([d, n]) => `${d}(${n})`).join(' · ')}
              </div>
            </div>
          )}
          {cookiePreviewErr && (
            <div className="text-[12px] text-danger">格式提示：{cookiePreviewErr}</div>
          )}
        </div>
      </Dialog>

      {cookieTransferOpen && (
        <CookieTransferModal
          sourceProfile={profile}
          allProfiles={bootstrap?.profiles ?? []}
          runningMap={new Map((bootstrap?.running ?? []).map((r) => [r.profileId, r]))}
          initialDomainFilter={cookieDomainFilter}
          onClose={() => setCookieTransferOpen(false)}
          onTransferred={() => void refreshState()}
        />
      )}
    </>
  );
};
