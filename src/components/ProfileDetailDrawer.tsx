import React, { useCallback, useEffect, useMemo, useState } from 'react';
import {
  App as AntApp,
  Button,
  Descriptions,
  Drawer,
  Empty,
  Input,
  Modal,
  Popconfirm,
  Select,
  Space,
  Tabs,
  Tag,
  Tooltip,
} from 'antd';
import {
  ArrowDownUp,
  ArrowRightLeft,
  Bookmark,
  Copy,
  ExternalLink,
  Globe,
  KeyRound,
  Layers,
  Pencil,
  Play,
  Plus,
  RefreshCw,
  ShieldCheck,
  Square,
  Trash2,
  X,
} from 'lucide-react';
import { api, isTauriRuntime } from '../api/client';
import type {
  BookmarkItem,
  CdpTarget,
  CookieParsePreview,
  ProfileCookiesView,
  TotpPreview,
} from '../api/types';
import { useAppStore } from '../store/useAppStore';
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

export const ProfileDetailDrawer: React.FC = () => {
  const { message } = AntApp.useApp();
  const {
    bootstrap,
    inspectorProfileId,
    inspectorTab,
    setInspectorProfileId,
    setPage,
    openEditProfile,
    refreshState,
    setProfileTabs,
  } = useAppStore();
  const liveBridge = useTelemetryStore((s) =>
    inspectorProfileId ? s.trafficByProfileId[inspectorProfileId] : undefined
  );
  const liveTabsForProfile = useTelemetryStore((s) =>
    inspectorProfileId ? s.tabsByProfileId[inspectorProfileId] : undefined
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

  const [totpMap, setTotpMap] = useState<Record<string, TotpPreview>>({});
  const [bookmarks, setBookmarks] = useState<BookmarkItem[]>([]);
  const [bmLoading, setBmLoading] = useState(false);
  const [bmTitle, setBmTitle] = useState('');
  const [bmUrl, setBmUrl] = useState('');
  const [bmSaving, setBmSaving] = useState(false);

  useEffect(() => {
    if (!cookieModalOpen || !inspectorProfileId) {
      setCookiePreview(null);
      setCookiePreviewErr('');
      return;
    }
    if (!cookieRawText.trim()) {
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
    [bootstrap, inspectorProfileId]
  );

  const tabs: CdpTarget[] = liveTabsForProfile || [];

  const loadLiveTabs = useCallback(async () => {
    if (!inspectorProfileId || !runningSession) return;
    setTabsLoading(true);
    try {
      const list = await api.listProfileTabs(inspectorProfileId);
      setProfileTabs(inspectorProfileId, list || []);
    } catch (e) {
      message.error(`拉取实时标签页失败：${String(e)}`);
    } finally {
      setTabsLoading(false);
    }
  }, [inspectorProfileId, message, runningSession, setProfileTabs]);

  const loadCookies = useCallback(async () => {
    if (!inspectorProfileId) return;
    setCookiesLoading(true);
    try {
      const res = await api.listProfileCookies(inspectorProfileId);
      setCookies(res || null);
    } catch (e) {
      message.error(`读取 Cookie 失败：${String(e)}`);
    } finally {
      setCookiesLoading(false);
    }
  }, [inspectorProfileId, message]);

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

  const handleAddBookmark = async () => {
    if (!inspectorProfileId) return;
    const rawUrl = bmUrl.trim();
    if (!rawUrl) {
      message.warning('请输入书签网址（https:// 或 http:// 开头）');
      return;
    }
    const nextUrl = /^https?:\/\//i.test(rawUrl) ? rawUrl : `https://${rawUrl}`;
    const nextItems: BookmarkItem[] = [
      ...bookmarks.filter((b) => b.url !== nextUrl),
      { title: bmTitle.trim() || nextUrl, url: nextUrl },
    ];
    setBmSaving(true);
    try {
      const saved = await api.saveProfileBookmarks(inspectorProfileId, nextItems);
      setBookmarks(saved || nextItems);
      setBmTitle('');
      setBmUrl('');
      await refreshState();
      message.success('已保存书签（下次启动 Chromium 自动同步至书签栏）');
    } catch (e) {
      message.error(String(e));
    } finally {
      setBmSaving(false);
    }
  };

  const handleDeleteBookmark = async (urlToRemove: string) => {
    if (!inspectorProfileId) return;
    const nextItems = bookmarks.filter((b) => b.url !== urlToRemove);
    setBmSaving(true);
    try {
      const saved = await api.saveProfileBookmarks(inspectorProfileId, nextItems);
      setBookmarks(saved || nextItems);
      await refreshState();
      message.success('已移除书签');
    } catch (e) {
      message.error(String(e));
    } finally {
      setBmSaving(false);
    }
  };

  useEffect(() => {
    if (!inspectorProfileId || activeTab !== 'accounts') return;
    const totpAccounts = linkedAccounts.filter((a) => a.hasTotp);
    if (totpAccounts.length === 0) return;

    const refreshTotp = async () => {
      const entries: Record<string, TotpPreview> = {};
      for (const acc of totpAccounts) {
        try {
          const res = await api.previewAccountTotp(acc.id);
          if (res) entries[acc.id] = res;
        } catch {
          // ignore
        }
      }
      setTotpMap(entries);
    };

    void refreshTotp();
    const timer = window.setInterval(() => void refreshTotp(), 1000);
    return () => window.clearInterval(timer);
  }, [activeTab, inspectorProfileId, linkedAccounts]);

  if (!profile) {
    return (
      <Drawer
        open={false}
        onClose={() => setInspectorProfileId(null)}
        width={600}
        title="窗口详情"
      />
    );
  }

  const fp = profile.config.fingerprint;
  const countryCode = inferCountryCode(profile, matchedRoute);
  const kernelMeta = resolveActualKernelMeta(
    profile.config.runtime,
    bootstrap?.detectedEngines,
    fp.browserVersion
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
      const alignedFp = await api.generateFingerprint(
        fp.os,
        fp,
        'ua',
        activeEngineMajor
      );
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
      message.success(`已将窗口内核主版本与 UA 对齐至 v${activeEngineMajor}`);
    } catch (e) {
      message.error(String(e));
    }
  };

  const handleOpenOrFocus = async () => {
    try {
      if (runningSession) {
        await api.focusProfile(profile.id);
        message.success('已前置定位该浏览器窗口');
      } else {
        await api.openProfile(profile.id);
        message.success(`正在启动 ${profile.config.name}`);
      }
    } catch (e) {
      message.error(String(e));
    }
  };

  const handleCloseProfile = async () => {
    try {
      await api.closeProfile(profile.id);
      message.success(`已关闭 ${profile.config.name}`);
    } catch (e) {
      message.error(String(e));
    }
  };

  const handleApplyProxy = async (directMode = false) => {
    setSwapping(true);
    try {
      if (runningSession) {
        if (directMode) {
          await api.hotSwapProxy(profile.id, '', false);
          message.success('运行中已零重启切换为直连网络');
        } else if (selectedRouteId) {
          await api.hotSwapProxy(profile.id, selectedRouteId, true);
          message.success('运行中已零重启热切代理线路');
        } else if (customProxy.trim()) {
          await api.hotSwapProxy(profile.id, customProxy.trim(), false);
          setCustomProxy('');
          message.success('运行中已零重启切换自定义代理');
        } else {
          message.warning('请选择代理库线路或输入新代理地址');
          return;
        }
      } else {
        if (directMode) {
          await api.saveProfile(profile.id, { ...profile.config, proxy: '' }, 1);
          message.success('已切换为直连网络');
        } else if (selectedRouteId) {
          await api.assignProxiesToProfiles([profile.id], [selectedRouteId], false, false);
          message.success('已绑定所选代理线路');
        } else if (customProxy.trim()) {
          await api.saveProfile(profile.id, { ...profile.config, proxy: customProxy.trim() }, 1);
          setCustomProxy('');
          message.success('已更新自定义代理');
        } else {
          message.warning('请选择代理库线路或输入新代理地址');
          return;
        }
      }
      await refreshState();
    } catch (e) {
      message.error(String(e));
    } finally {
      setSwapping(false);
    }
  };

  const handleSyncGeo = async () => {
    try {
      await api.syncProfileGeoFromProxy(profile.id);
      await refreshState();
      message.success('已根据代理出口 IP 同步时区、语言与经纬度');
    } catch (e) {
      message.error(String(e));
    }
  };

  const handleCreateTab = async () => {
    const url = newTabUrl.trim() || 'https://browserleaks.com/ip';
    try {
      await api.createProfileTab(profile.id, url);
      setNewTabUrl('');
      await loadLiveTabs();
      message.success('已在新标签页打开链接');
    } catch (e) {
      message.error(String(e));
    }
  };

  const handleImportCookies = async () => {
    if (!cookieRawText.trim()) {
      message.warning('请粘贴 JSON、Netscape 或 Cookie Header 文本');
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
      message.success(
        runningSession
          ? `已向运行中的内核实时写入 ${count} 条 Cookie`
          : `已 DPAPI 加密暂存 ${count} 条 Cookie，下次启动窗口自动注入`
      );
    } catch (e) {
      message.error(String(e));
    }
  };

  const handleExportCookies = async (format: 'json' | 'netscape') => {
    try {
      if (!isTauriRuntime()) {
        message.info('桌面运行态下将弹出系统文件保存框导出 Cookie');
        return;
      }
      const { save } = await import('@tauri-apps/plugin-dialog');
      const dest = await save({
        title: `导出 Cookie (${format.toUpperCase()})`,
        defaultPath: `${profile.config.name}-cookies.${format === 'json' ? 'json' : 'txt'}`,
      });
      if (!dest) return;
      const n = await api.exportProfileCookies(profile.id, format, dest);
      message.success(`已导出 ${n} 条 Cookie`);
    } catch (e) {
      message.error(String(e));
    }
  };

  const handleClearCookies = async () => {
    try {
      await api.clearProfileCookies(profile.id);
      await loadCookies();
      message.success('已清理该窗口 Cookie');
    } catch (e) {
      message.error(String(e));
    }
  };

  return (
    <>
      <Drawer
        open={Boolean(inspectorProfileId)}
        onClose={() => setInspectorProfileId(null)}
        width={600}
        destroyOnHidden
        title={
          <div style={{ display: 'flex', alignItems: 'center', gap: 8, minWidth: 0, overflow: 'hidden' }}>
            <span style={{ display: 'inline-flex', flexShrink: 0 }}>
              <OsIcon os={fp.os} size={16} />
            </span>
            <Tooltip title={profile.config.name}>
              <span
                data-testid="drawer-profile-title"
                style={{
                  fontWeight: 650,
                  whiteSpace: 'nowrap',
                  overflow: 'hidden',
                  textOverflow: 'ellipsis',
                  minWidth: 0,
                }}
              >
                {profile.config.name}
              </span>
            </Tooltip>
            <Tag className="tabular-nums" style={{ margin: 0, flexShrink: 0, fontSize: 11.5 }}>
              {formatProfileCode(profile.id)}
            </Tag>
            {runningSession ? (
              <Tag
                color="green"
                className="tabular-nums"
                style={{
                  margin: 0,
                  flexShrink: 0,
                  fontSize: 11.5,
                  display: 'inline-flex',
                  alignItems: 'center',
                  gap: 4,
                }}
              >
                <span className="luma-live-dot" />
                PID {runningSession.pid}
              </Tag>
            ) : (
              <Tag style={{ margin: 0, flexShrink: 0, fontSize: 11.5 }}>未运行</Tag>
            )}
          </div>
        }
        extra={
          <Space size={5} style={{ flexShrink: 0 }}>
            <Button
              size="small"
              type={runningSession ? 'default' : 'primary'}
              icon={<Play size={12} />}
              onClick={() => void handleOpenOrFocus()}
            >
              {runningSession ? '定位' : '打开'}
            </Button>
            {runningSession && (
              <Button
                size="small"
                danger
                icon={<Square size={11} />}
                onClick={() => void handleCloseProfile()}
              >
                关闭
              </Button>
            )}
            <Button
              size="small"
              icon={<Pencil size={12} />}
              onClick={() => {
                setInspectorProfileId(null);
                openEditProfile(profile.id);
              }}
            >
              编辑
            </Button>
          </Space>
        }
        styles={{ header: { padding: '14px 18px' }, body: { padding: '8px 20px 20px' } }}
      >
        <Tabs
          activeKey={activeTab}
          onChange={setActiveTab}
          items={[
            {
              key: 'overview',
              label: '指纹与内核',
              children: (
                <div style={{ display: 'flex', flexDirection: 'column', gap: 14 }}>
                  <div
                    className="luma-subtle-box"
                    style={{
                      padding: '12px 14px',
                      display: 'flex',
                      alignItems: 'center',
                      justifyContent: 'space-between',
                      gap: 12,
                    }}
                  >
                    <div>
                      <div style={{ fontSize: 12, color: 'var(--luma-text-muted)' }}>
                        当前实际解析的独立内核
                      </div>
                      <div
                        data-testid="drawer-kernel-title"
                        style={{
                          fontSize: 14,
                          fontWeight: 650,
                          marginTop: 2,
                          display: 'flex',
                          alignItems: 'center',
                          gap: 6,
                          flexWrap: 'wrap',
                        }}
                      >
                        <span>{runningSession?.engineLabel || kernelMeta.title}</span>
                        <Tag
                          color={kernelMeta.isFingerprintPatched ? 'green' : 'blue'}
                          style={{ margin: 0, fontSize: 11 }}
                        >
                          {kernelMeta.modeTag}
                        </Tag>
                        {runningSession?.launchMs ? (
                          <Tag
                            color="cyan"
                            data-testid="drawer-launch-ms"
                            className="tabular-nums"
                            style={{ margin: 0, fontSize: 11, fontWeight: 600 }}
                          >
                            就绪耗时 {runningSession.launchMs} ms
                          </Tag>
                        ) : null}
                      </div>
                      {!kernelMeta.isFingerprintPatched && profile.config.runtime === 'chromium' && (
                        <div style={{ marginTop: 4 }}>
                          <Button
                            type="link"
                            size="small"
                            style={{ padding: 0, height: 'auto', fontSize: 12 }}
                            onClick={() => {
                              setInspectorProfileId(null);
                              setPage('kernels');
                            }}
                          >
                            去内核中心安装 Fingerprint-Chromium C++ 指纹核 →
                          </Button>
                        </div>
                      )}
                    </div>
                    <Space size={6} wrap>
                      <Button
                        size="small"
                        data-testid="drawer-copy-summary-btn"
                        icon={<Copy size={12} />}
                        onClick={async () => {
                          const proxyInfo = profile.proxyDisplay
                            ? `${profile.proxyDisplay}${matchedRoute?.lastIp ? ` (${matchedRoute.countryCode || ''} ${matchedRoute.lastIp})` : ''}`
                            : '直连网络';
                          const summary = `${formatProfileCode(profile.id)} | ${profile.config.name} | ${fp.os.toUpperCase()} Cr${fp.browserVersion} | ${proxyInfo}`;
                          try {
                            if (isTauriRuntime()) {
                              await api.copyToClipboard(summary);
                            } else if (navigator.clipboard) {
                              await navigator.clipboard.writeText(summary);
                            }
                            message.success('已复制脱敏窗口摘要');
                          } catch (e) {
                            message.error(String(e));
                          }
                        }}
                      >
                        复制摘要
                      </Button>
                      {runningSession?.cdpPort && (
                        <Button
                          size="small"
                          data-testid="drawer-copy-cdp-btn"
                          icon={<Copy size={12} />}
                          onClick={async () => {
                            const cdpUrl = `http://127.0.0.1:${runningSession.cdpPort}`;
                            try {
                              if (isTauriRuntime()) {
                                await api.copyToClipboard(cdpUrl);
                              } else if (navigator.clipboard) {
                                await navigator.clipboard.writeText(cdpUrl);
                              }
                              message.success(`已复制 CDP 地址 ${cdpUrl}`);
                            } catch (e) {
                              message.error(String(e));
                            }
                          }}
                        >
                          复制 CDP
                        </Button>
                      )}
                      <Button size="small" onClick={() => void handleSyncGeo()}>
                        同步代理地理
                      </Button>
                      <Popconfirm
                        title="清理缓存数据"
                        description="确认清理该窗口的本地缓存（保留账号配置）？"
                        onConfirm={async () => {
                          try {
                            await api.clearProfileData(profile.id, false);
                            message.success('已清理窗口缓存');
                          } catch (e) {
                            message.error(String(e));
                          }
                        }}
                      >
                        <Button size="small">清理缓存</Button>
                      </Popconfirm>
                    </Space>
                  </div>

                  {/* Anti-detect consistency audit block */}
                  <div
                    className="luma-surface-card"
                    data-testid="drawer-antidetect-audit"
                    style={{
                      padding: '10px 13px',
                      display: 'flex',
                      flexDirection: 'column',
                      gap: 8,
                    }}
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
                          fontSize: 12.5,
                          fontWeight: 650,
                          display: 'inline-flex',
                          alignItems: 'center',
                          gap: 6,
                        }}
                      >
                        <ShieldCheck
                          size={14}
                          color={hasVersionMismatch ? 'var(--luma-warning)' : 'var(--luma-success)'}
                        />
                        防关联一致性体检
                      </span>
                      {hasVersionMismatch && !runningSession && (
                        <Button
                          size="small"
                          type="primary"
                          ghost
                          onClick={() => void handleAlignKernelVersion()}
                        >
                          一键对齐 v{activeEngineMajor}
                        </Button>
                      )}
                    </div>
                    <div style={{ display: 'flex', flexWrap: 'wrap', gap: 6 }}>
                      <Tag
                        color={kernelMeta.isFingerprintPatched ? 'green' : 'blue'}
                        style={{ margin: 0, fontSize: 11.5 }}
                      >
                        {kernelMeta.isFingerprintPatched
                          ? '✓ C++ 底层指纹核（零 JS 谎言）'
                          : '○ CDP + Stealth 模式'}
                      </Tag>
                      <Tag
                        color={hasVersionMismatch ? 'orange' : 'green'}
                        style={{ margin: 0, fontSize: 11.5 }}
                      >
                        {hasVersionMismatch
                          ? `⚠ 版本撕裂：配置 v${fp.browserVersion} ≠ 实机 v${activeEngineMajor}`
                          : `✓ UA / Client Hints 对齐 v${fp.browserVersion}`}
                      </Tag>
                      <Tag
                        color={fp.webrtc !== 'real' ? 'green' : 'orange'}
                        style={{ margin: 0, fontSize: 11.5 }}
                      >
                        {fp.webrtc !== 'real' ? '✓ WebRTC 防泄漏已启用' : '⚠ WebRTC 真实直连'}
                      </Tag>
                      <Tag
                        color={fp.timezoneMode !== 'system' ? 'green' : 'default'}
                        style={{ margin: 0, fontSize: 11.5 }}
                      >
                        {fp.timezoneMode !== 'system' ? `✓ 时区隔离 ${fp.timezone}` : '○ 跟随本机时区'}
                      </Tag>
                      <Tag
                        color={fp.portScanProtection ? 'green' : 'default'}
                        style={{ margin: 0, fontSize: 11.5 }}
                      >
                        {fp.portScanProtection ? '✓ 端口扫描防护' : '○ 端口防护关闭'}
                      </Tag>
                    </div>
                  </div>

                  <Descriptions
                    size="small"
                    column={2}
                    bordered
                    styles={{ label: { width: 104, whiteSpace: 'nowrap' } }}
                    items={[
                      {
                        key: 'os',
                        label: '操作系统',
                        children: `${fp.os.toUpperCase()} ${fp.osVersion}`,
                      },
                      {
                        key: 'ver',
                        label: '内核主版本',
                        children: `v${fp.browserVersion}`,
                      },
                      {
                        key: 'tz',
                        label: '时区',
                        children: fp.timezone || fp.timezoneMode,
                      },
                      {
                        key: 'lang',
                        label: '语言',
                        children: fp.languages.join(', ') || fp.languageMode,
                      },
                      {
                        key: 'screen',
                        label: '屏幕分辨率',
                        children: (
                          <span className="tabular-nums">
                            {fp.screenWidth} × {fp.screenHeight} ({fp.devicePixelRatio}x)
                          </span>
                        ),
                      },
                      {
                        key: 'hw',
                        label: '硬件规格',
                        children: (
                          <span className="tabular-nums">
                            {fp.cpuCores} 核 / {fp.deviceMemory} GB
                          </span>
                        ),
                      },
                      {
                        key: 'webrtc',
                        label: 'WebRTC 策略',
                        children: fp.webrtc,
                      },
                      {
                        key: 'noise',
                        label: '抗检测噪点',
                        children: `Canvas:${fp.canvas} · Audio:${fp.audio} · Rects:${fp.clientRects}`,
                      },
                      {
                        key: 'webgl',
                        label: 'WebGL 显卡',
                        span: 2,
                        children: (
                          <span style={{ fontSize: 12, wordBreak: 'break-word' }}>
                            {kernelMeta.isFingerprintPatched
                              ? fp.webglImage === 'real' && fp.webglMetadata === 'real'
                                ? '宿主机真实 GPU 直通（C++ 未开启 WebGL 噪点）'
                                : `C++ 底层真实硬件 GPU + 确定性噪点（seed ${fp.seed}，杜绝假显卡字符串与扩展参数矛盾）`
                              : `${fp.webglVendor} / ${fp.webglRenderer}`}
                          </span>
                        ),
                      },
                      {
                        key: 'ua',
                        label: 'User-Agent',
                        span: 2,
                        children: (
                          <span
                            className="luma-selectable"
                            style={{ fontSize: 11.5, color: 'var(--luma-text-secondary)' }}
                          >
                            {fp.userAgent}
                          </span>
                        ),
                      },
                      {
                        key: 'device',
                        label: '设备名 / MAC',
                        span: 2,
                        children: (
                          <span className="tabular-nums" style={{ fontSize: 12 }}>
                            {fp.deviceName || '—'} · {fp.macAddress || '—'} · 端口扫描保护：
                            {fp.portScanProtection ? '开启' : '关闭'}
                          </span>
                        ),
                      },
                      {
                        key: 'meta',
                        label: '最后打开 / 创建',
                        span: 2,
                        children: (
                          <span className="tabular-nums" style={{ fontSize: 12 }}>
                            {formatTimestamp(profile.lastUsed)} / {formatTimestamp(profile.created)}
                          </span>
                        ),
                      },
                      ...(profile.config.note
                        ? [
                            {
                              key: 'note',
                              label: '运营交接备注',
                              span: 2,
                              children: (
                                <div
                                  data-testid="drawer-profile-note"
                                  className="luma-selectable"
                                  style={{
                                    fontSize: 12.5,
                                    whiteSpace: 'pre-wrap',
                                    lineHeight: 1.55,
                                    color: 'var(--luma-text-primary)',
                                  }}
                                >
                                  {profile.config.note}
                                </div>
                              ),
                            },
                          ]
                        : []),
                    ]}
                  />
                </div>
              ),
            },
            {
              key: 'proxy',
              label: '代理与流量',
              children: (
                <div style={{ display: 'flex', flexDirection: 'column', gap: 14 }}>
                  <div className="luma-subtle-box" style={{ padding: '12px 14px' }}>
                    <div
                      style={{
                        display: 'flex',
                        alignItems: 'center',
                        justifyContent: 'space-between',
                        marginBottom: 8,
                      }}
                    >
                      <span style={{ fontSize: 12, color: 'var(--luma-text-muted)' }}>
                        当前绑定出口线路
                      </span>
                      {profile.hasProxyAuth && (
                        <Tag icon={<ShieldCheck size={11} />} color="green" style={{ margin: 0 }}>
                          DPAPI 凭据保护
                        </Tag>
                      )}
                    </div>
                    <div style={{ display: 'flex', alignItems: 'center', gap: 8 }}>
                      {countryCode ? (
                        <CountryFlagCircle code={countryCode} size={18} />
                      ) : (
                        <Globe size={16} />
                      )}
                      <span style={{ fontWeight: 600 }}>
                        {profile.proxyDisplay || '直连网络（使用本机出口）'}
                      </span>
                      {countryCode && (
                        <Tag style={{ margin: 0 }}>{COUNTRY_NAMES[countryCode] || countryCode}</Tag>
                      )}
                    </div>
                  </div>

                  {runningSession?.bridge && (
                    <div className="luma-kpi-strip" style={{ marginBottom: 0 }}>
                      <div className="luma-kpi-item">
                        <span className="luma-kpi-label">本地桥接端口</span>
                        <span className="luma-kpi-value tabular-nums" style={{ fontSize: 16 }}>
                          127.0.0.1:{runningSession.bridge.port}
                        </span>
                      </div>
                      <div className="luma-kpi-item">
                        <span className="luma-kpi-label">实时上行 / 下行</span>
                        <span className="luma-kpi-value tabular-nums" style={{ fontSize: 15 }}>
                          ↑ {formatBytes(runningSession.bridge.bytesUp)} · ↓{' '}
                          {formatBytes(runningSession.bridge.bytesDown)}
                        </span>
                      </div>
                      <div className="luma-kpi-item">
                        <span className="luma-kpi-label">连接数 (活跃/累计)</span>
                        <span className="luma-kpi-value tabular-nums" style={{ fontSize: 16 }}>
                          {runningSession.bridge.active} / {runningSession.bridge.connections}
                        </span>
                      </div>
                    </div>
                  )}

                  <div className="luma-surface-card" style={{ padding: 14 }}>
                    <div
                      style={{
                        fontWeight: 600,
                        marginBottom: 10,
                        display: 'flex',
                        alignItems: 'center',
                        gap: 6,
                      }}
                    >
                      <ArrowDownUp size={14} color="var(--luma-accent)" />
                      <span>
                        {runningSession ? '运行中零重启热切代理' : '快速更换或绑定代理线路'}
                      </span>
                    </div>
                    <Space direction="vertical" style={{ width: '100%' }} size={10}>
                      <Select
                        allowClear
                        showSearch
                        style={{ width: '100%' }}
                        placeholder="从代理 IP 库选择线路（支持 DPAPI 加密凭据安全下发）"
                        value={selectedRouteId || undefined}
                        onChange={(v) => setSelectedRouteId(v || '')}
                        options={(bootstrap?.routes || []).map((r) => ({
                          value: r.id,
                          label: `${r.name} · ${r.addressDisplay}${r.lastLatencyMs ? ` (${r.lastLatencyMs}ms)` : ''}`,
                        }))}
                      />
                      <Input
                        placeholder="或直接粘贴临时代理（http/socks5://user:pass@host:port 或 ip:port:user:pass）"
                        value={customProxy}
                        onChange={(e) => setCustomProxy(e.target.value)}
                      />
                      <Space>
                        <Button
                          type="primary"
                          loading={swapping}
                          onClick={() => void handleApplyProxy(false)}
                        >
                          {runningSession ? '立即热切代理' : '保存代理'}
                        </Button>
                        <Button loading={swapping} onClick={() => void handleApplyProxy(true)}>
                          切换为直连
                        </Button>
                      </Space>
                    </Space>
                  </div>
                </div>
              ),
            },
            {
              key: 'tabs',
              label: (
                <span>
                  实时标签页{runningSession ? ` (${tabs.length || runningSession.tabsCount})` : ''}
                </span>
              ),
              children: !runningSession ? (
                <Empty
                  image={Empty.PRESENTED_IMAGE_SIMPLE}
                  description="窗口未运行，启动真实内核后可通过持久 CDP 管理全部标签页"
                >
                  <Button type="primary" icon={<Play size={13} />} onClick={() => void handleOpenOrFocus()}>
                    立即启动窗口
                  </Button>
                </Empty>
              ) : (
                <div style={{ display: 'flex', flexDirection: 'column', gap: 12 }}>
                  <div style={{ display: 'flex', gap: 8 }}>
                    <Input
                      data-testid="drawer-tab-input"
                      placeholder="输入网址打开新标签页，如 https://browserleaks.com/ip"
                      value={newTabUrl}
                      onChange={(e) => setNewTabUrl(e.target.value)}
                      onPressEnter={() => void handleCreateTab()}
                    />
                    <Button
                      type="primary"
                      data-testid="drawer-tab-create-btn"
                      icon={<Plus size={14} />}
                      onClick={() => void handleCreateTab()}
                    >
                      新建
                    </Button>
                    <Button
                      icon={<RefreshCw size={14} />}
                      loading={tabsLoading}
                      onClick={() => void loadLiveTabs()}
                    />
                  </div>
                  {tabs.length === 0 ? (
                    <Empty image={Empty.PRESENTED_IMAGE_SIMPLE} description="暂无可操控的 CDP 页面标签" />
                  ) : (
                    <div style={{ display: 'flex', flexDirection: 'column', gap: 8 }}>
                      {tabs.map((t) => (
                        <div
                          key={t.id}
                          data-testid="drawer-tab-item"
                          className="luma-subtle-box"
                          style={{
                            padding: '9px 12px',
                            display: 'flex',
                            alignItems: 'center',
                            justifyContent: 'space-between',
                            gap: 10,
                          }}
                        >
                          <div style={{ minWidth: 0 }}>
                            <div
                              style={{
                                fontWeight: 600,
                                fontSize: 13,
                                overflow: 'hidden',
                                textOverflow: 'ellipsis',
                                whiteSpace: 'nowrap',
                              }}
                            >
                              {t.title || '新标签页'}
                            </div>
                            <div
                              style={{
                                fontSize: 11.5,
                                color: 'var(--luma-text-muted)',
                                overflow: 'hidden',
                                textOverflow: 'ellipsis',
                                whiteSpace: 'nowrap',
                              }}
                            >
                              {t.url}
                            </div>
                          </div>
                          <Space size={4}>
                            <Tooltip title="切换到该标签页">
                              <Button
                                size="small"
                                data-testid={`drawer-tab-activate-${t.id}`}
                                icon={<ExternalLink size={13} />}
                                onClick={async () => {
                                  await api.activateProfileTab(profile.id, t.id);
                                  message.success('已激活标签页');
                                }}
                              />
                            </Tooltip>
                            <Tooltip title="关闭该标签页">
                              <Button
                                size="small"
                                danger
                                data-testid={`drawer-tab-close-${t.id}`}
                                icon={<X size={13} />}
                                onClick={async () => {
                                  await api.closeProfileTab(profile.id, t.id);
                                  await loadLiveTabs();
                                }}
                              />
                            </Tooltip>
                          </Space>
                        </div>
                      ))}
                    </div>
                  )}
                </div>
              ),
            },
            {
              key: 'accounts',
              label: '账号与 Cookie',
              children: (
                <div style={{ display: 'flex', flexDirection: 'column', gap: 16 }}>
                  <div>
                    <div
                      style={{
                        display: 'flex',
                        alignItems: 'center',
                        justifyContent: 'space-between',
                        marginBottom: 8,
                      }}
                    >
                      <span style={{ fontWeight: 600, display: 'inline-flex', alignItems: 'center', gap: 6 }}>
                        <KeyRound size={14} color="var(--luma-accent)" />
                        绑定平台账号 ({linkedAccounts.length})
                      </span>
                    </div>
                    {linkedAccounts.length === 0 ? (
                      <div className="luma-subtle-box" style={{ padding: 14, color: 'var(--luma-text-muted)', fontSize: 12.5 }}>
                        暂无关联平台账号，可在左侧「平台账号」页绑定该窗口并托管加密密码与 2FA。
                      </div>
                    ) : (
                      <div style={{ display: 'flex', flexDirection: 'column', gap: 8 }}>
                        {linkedAccounts.map((acc) => {
                          const totp = totpMap[acc.id];
                          return (
                            <div
                              key={acc.id}
                              className="luma-subtle-box"
                              style={{
                                padding: '10px 12px',
                                display: 'flex',
                                alignItems: 'center',
                                justifyContent: 'space-between',
                                gap: 10,
                              }}
                            >
                              <div style={{ minWidth: 0 }}>
                                <div style={{ fontWeight: 600, fontSize: 13 }}>
                                  {acc.platform} · {acc.username}
                                </div>
                                {totp && (
                                  <div
                                    className="tabular-nums"
                                    style={{
                                      fontSize: 13,
                                      fontWeight: 700,
                                      color: 'var(--luma-accent)',
                                      marginTop: 2,
                                    }}
                                  >
                                    2FA: {totp.code.slice(0, 3)} {totp.code.slice(3)} ({totp.remaining}s)
                                  </div>
                                )}
                              </div>
                              <Space size={4}>
                                {acc.hasPassword && (
                                  <Button
                                    size="small"
                                    icon={<Copy size={12} />}
                                    onClick={async () => {
                                      await api.copyAccountPassword(acc.id);
                                      message.success('密码已通过安全通道复制到剪贴板');
                                    }}
                                  >
                                    密码
                                  </Button>
                                )}
                                {acc.hasTotp && (
                                  <Button
                                    size="small"
                                    type="primary"
                                    ghost
                                    onClick={async () => {
                                      const res = await api.copyAccountTotp(acc.id);
                                      message.success(`2FA 验证码 ${res.code} 已复制`);
                                    }}
                                  >
                                    复制 2FA
                                  </Button>
                                )}
                              </Space>
                            </div>
                          );
                        })}
                      </div>
                    )}
                  </div>

                  <div>
                    <div
                      style={{
                        display: 'flex',
                        alignItems: 'center',
                        justifyContent: 'space-between',
                        marginBottom: 8,
                      }}
                    >
                      <span style={{ fontWeight: 600, display: 'inline-flex', alignItems: 'center', gap: 6 }}>
                        <Layers size={14} color="var(--luma-accent)" />
                        Cookie 管理 ({cookies?.count ?? 0})
                        {cookies && (
                          <Tag
                            color={cookies.live ? 'green' : cookies.count > 0 ? 'orange' : 'default'}
                            data-testid="drawer-cookie-mode-badge"
                            style={{ margin: 0, fontSize: 11 }}
                          >
                            {cookies.live
                              ? '● 实时 CDP 读取'
                              : cookies.count > 0
                                ? '○ 离线 DPAPI 暂存待注入'
                                : '离线空闲'}
                          </Tag>
                        )}
                      </span>
                      <Space size={6}>
                        <Button
                          size="small"
                          type="primary"
                          ghost
                          data-testid="drawer-cookie-import-btn"
                          onClick={() => setCookieModalOpen(true)}
                        >
                          导入 Cookie
                        </Button>
                        <Button
                          size="small"
                          icon={<ArrowRightLeft size={12} />}
                          data-testid="drawer-cookie-transfer-btn"
                          onClick={() => setCookieTransferOpen(true)}
                        >
                          跨窗同步
                        </Button>
                        <Button size="small" onClick={() => void handleExportCookies('json')}>
                          导出 JSON
                        </Button>
                        <Button
                          size="small"
                          aria-label="刷新 Cookie 列表"
                          icon={<RefreshCw size={12} />}
                          loading={cookiesLoading}
                          onClick={() => void loadCookies()}
                        />
                        <Popconfirm title="清空全部 Cookie？" onConfirm={() => void handleClearCookies()}>
                          <Button
                            size="small"
                            danger
                            aria-label="清空全部 Cookie"
                            icon={<Trash2 size={12} />}
                          />
                        </Popconfirm>
                      </Space>
                    </div>

                    {!cookies || cookies.count === 0 ? (
                      <div className="luma-subtle-box" style={{ padding: 14, color: 'var(--luma-text-muted)', fontSize: 12.5 }}>
                        当前无可读 Cookie（支持 JSON / Netscape / Cookie Header 一键导入，离线导入将 DPAPI 加密暂存并于下次启动自动经持久 CDP 注入）。
                      </div>
                    ) : (
                      <div style={{ display: 'flex', flexDirection: 'column', gap: 8 }}>
                        <div style={{ display: 'flex', flexWrap: 'wrap', gap: 6 }}>
                          <Tag
                            color={cookieDomainFilter === '' ? 'blue' : 'default'}
                            style={{ margin: 0, cursor: 'pointer' }}
                            onClick={() => setCookieDomainFilter('')}
                          >
                            全部域名 ({cookies.count})
                          </Tag>
                          {cookies.domains.slice(0, 10).map(([dom, cnt]) => (
                            <Tag
                              key={dom}
                              color={cookieDomainFilter === dom ? 'blue' : 'default'}
                              style={{ margin: 0, cursor: 'pointer' }}
                              onClick={() => setCookieDomainFilter(cookieDomainFilter === dom ? '' : dom)}
                            >
                              {dom} ({cnt})
                            </Tag>
                          ))}
                        </div>
                        <div style={{ maxHeight: 220, overflowY: 'auto', display: 'flex', flexDirection: 'column', gap: 6 }}>
                          {cookies.items
                            .filter((c) => !cookieDomainFilter || c.domain === cookieDomainFilter)
                            .slice(0, 50)
                            .map((c, idx) => (
                              <div
                                key={`${c.domain}-${c.name}-${idx}`}
                                data-testid="drawer-cookie-item"
                                className="luma-subtle-box"
                                style={{
                                  padding: '6px 10px',
                                  display: 'flex',
                                  justifyContent: 'space-between',
                                  alignItems: 'center',
                                  fontSize: 12,
                                  gap: 10,
                                }}
                              >
                                <div style={{ display: 'flex', alignItems: 'center', gap: 6, minWidth: 0 }}>
                                  <span style={{ fontWeight: 600 }}>{c.name}</span>
                                  {c.httpOnly && (
                                    <Tag style={{ margin: 0, fontSize: 10, lineHeight: '15px', paddingInline: 4 }}>
                                      HttpOnly
                                    </Tag>
                                  )}
                                  {c.secure && (
                                    <Tag color="green" style={{ margin: 0, fontSize: 10, lineHeight: '15px', paddingInline: 4 }}>
                                      Secure
                                    </Tag>
                                  )}
                                </div>
                                <span
                                  className="tabular-nums"
                                  style={{
                                    color: 'var(--luma-text-muted)',
                                    overflow: 'hidden',
                                    textOverflow: 'ellipsis',
                                    whiteSpace: 'nowrap',
                                  }}
                                >
                                  {c.domain} · {c.maskedValue}
                                </span>
                              </div>
                            ))}
                        </div>
                      </div>
                    )}
                  </div>
                </div>
              ),
            },
            {
              key: 'bookmarks',
              label: (
                <span data-testid="drawer-tab-bookmarks">
                  书签栏 ({profile.bookmarksCount})
                </span>
              ),
              children: (
                <div
                  data-testid="drawer-bookmarks-panel"
                  style={{ display: 'flex', flexDirection: 'column', gap: 12 }}
                >
                  <div
                    className="luma-subtle-box"
                    style={{
                      padding: '10px 12px',
                      fontSize: 12,
                      color: 'var(--luma-text-secondary)',
                      lineHeight: 1.55,
                    }}
                  >
                    此处配置的业务书签会在启动独立 Fingerprint-Chromium / Chrome 时无损合并写入原生书签栏（自动保留浏览器内自建书签不覆盖，并自动开启书签栏显示）。
                  </div>

                  <div style={{ display: 'flex', gap: 8, flexWrap: 'wrap' }}>
                    <Input
                      size="small"
                      data-testid="drawer-bm-title-input"
                      placeholder="书签名称（如：Amazon 后台）"
                      style={{ width: 170 }}
                      value={bmTitle}
                      onChange={(e) => setBmTitle(e.target.value)}
                    />
                    <Input
                      size="small"
                      data-testid="drawer-bm-url-input"
                      placeholder="https://sellercentral.amazon.com/"
                      style={{ flex: 1, minWidth: 200 }}
                      value={bmUrl}
                      onChange={(e) => setBmUrl(e.target.value)}
                      onPressEnter={() => void handleAddBookmark()}
                    />
                    <Button
                      size="small"
                      type="primary"
                      icon={<Plus size={13} />}
                      data-testid="drawer-bm-add-btn"
                      loading={bmSaving}
                      onClick={() => void handleAddBookmark()}
                    >
                      添加书签
                    </Button>
                  </div>

                  {bmLoading ? (
                    <div className="luma-subtle-box" style={{ padding: 16, textAlign: 'center', fontSize: 12.5 }}>
                      正在读取书签列表...
                    </div>
                  ) : bookmarks.length === 0 ? (
                    <Empty
                      image={Empty.PRESENTED_IMAGE_SIMPLE}
                      description="当前窗口尚未配置集中书签，可在上方添加或在窗口列表批量下发"
                    />
                  ) : (
                    <div style={{ display: 'flex', flexDirection: 'column', gap: 6 }}>
                      {bookmarks.map((bm, idx) => (
                        <div
                          key={bm.url}
                          data-testid="drawer-bm-item"
                          className="luma-subtle-box"
                          style={{
                            padding: '8px 10px',
                            display: 'flex',
                            alignItems: 'center',
                            justifyContent: 'space-between',
                            gap: 10,
                          }}
                        >
                          <div style={{ display: 'flex', alignItems: 'center', gap: 8, minWidth: 0 }}>
                            <Bookmark size={14} color="var(--luma-accent)" style={{ flexShrink: 0 }} />
                            <div style={{ minWidth: 0 }}>
                              <div style={{ fontWeight: 600, fontSize: 12.5 }}>{bm.title}</div>
                              <div
                                className="luma-selectable"
                                style={{
                                  fontSize: 11.5,
                                  color: 'var(--luma-text-muted)',
                                  overflow: 'hidden',
                                  textOverflow: 'ellipsis',
                                  whiteSpace: 'nowrap',
                                }}
                              >
                                {bm.url}
                              </div>
                            </div>
                          </div>
                          <Space size={4}>
                            {runningSession && (
                              <Tooltip title="在当前运行窗口打开此书签">
                                <Button
                                  size="small"
                                  type="text"
                                  aria-label={`打开书签 ${bm.title}`}
                                  icon={<ExternalLink size={13} />}
                                  onClick={async () => {
                                    await api.createProfileTab(profile.id, bm.url);
                                    message.success(`已在窗口中打开「${bm.title}」`);
                                  }}
                                />
                              </Tooltip>
                            )}
                            <Button
                              size="small"
                              type="text"
                              danger
                              aria-label={`删除书签 ${bm.title}`}
                              data-testid={`drawer-bm-del-${idx}`}
                              icon={<Trash2 size={13} />}
                              loading={bmSaving}
                              onClick={() => void handleDeleteBookmark(bm.url)}
                            />
                          </Space>
                        </div>
                      ))}
                    </div>
                  )}
                </div>
              ),
            },
          ]}
        />
      </Drawer>

      <Modal
        title="导入 Cookie（支持 JSON / Netscape / Header）"
        open={cookieModalOpen}
        onCancel={() => setCookieModalOpen(false)}
        onOk={() => void handleImportCookies()}
        okText={cookiePreview ? `确认导入 (${cookiePreview.count} 条)` : '确认导入'}
      >
        <Space direction="vertical" style={{ width: '100%' }} size={10} data-testid="cookie-import-modal">
          <Input
            data-testid="cookie-import-domain-input"
            placeholder="默认域名（仅导入 Cookie Header 如 a=1; b=2 时需要，例如 .amazon.com）"
            value={cookieDomain}
            onChange={(e) => setCookieDomain(e.target.value)}
          />
          <Input.TextArea
            rows={7}
            data-testid="cookie-import-textarea"
            placeholder="粘贴 JSON 数组、Netscape cookies.txt 或 Cookie Header 字符串..."
            value={cookieRawText}
            onChange={(e) => setCookieRawText(e.target.value)}
          />
          {cookiePreview && (
            <div
              className="luma-subtle-box"
              data-testid="cookie-import-preview"
              style={{ padding: '8px 12px', display: 'flex', flexDirection: 'column', gap: 6, fontSize: 12 }}
            >
              <div style={{ display: 'flex', alignItems: 'center', gap: 6, flexWrap: 'wrap' }}>
                <Tag color="green" style={{ margin: 0 }}>
                  自动识别：{cookiePreview.format.toUpperCase()}
                </Tag>
                <Tag color="blue" style={{ margin: 0 }} className="tabular-nums">
                  共 {cookiePreview.count} 条有效 Cookie
                </Tag>
                <Tag style={{ margin: 0 }}>
                  {runningSession ? '实时 CDP 立即写入' : 'DPAPI 加密暂存 · 下次启动注入'}
                </Tag>
              </div>
              <div style={{ color: 'var(--luma-text-muted)' }}>
                涵盖域名：{cookiePreview.domains.map(([d, n]) => `${d}(${n})`).join(' · ')}
              </div>
            </div>
          )}
          {cookiePreviewErr && (
            <div style={{ fontSize: 12, color: 'var(--luma-danger)' }}>
              格式提示：{cookiePreviewErr}
            </div>
          )}
        </Space>
      </Modal>

      {cookieTransferOpen && (
        <CookieTransferModal
          sourceProfile={profile}
          allProfiles={bootstrap?.profiles ?? []}
          runningMap={
            new Map((bootstrap?.running ?? []).map((r) => [r.profileId, r]))
          }
          initialDomainFilter={cookieDomainFilter}
          onClose={() => setCookieTransferOpen(false)}
          onTransferred={() => void refreshState()}
        />
      )}
    </>
  );
};
