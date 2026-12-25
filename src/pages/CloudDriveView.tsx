import React, { useEffect, useMemo, useState } from 'react';
import {
  ArrowLeft,
  Bookmark,
  BookmarkPlus,
  CheckCircle2,
  Cloud,
  Copy,
  Download,
  ExternalLink,
  FolderOpen,
  Link2,
  Loader2,
  Search,
  ShieldCheck,
  Sparkles,
  Trash2,
} from 'lucide-react';
import { api, isTauriRuntime } from '../api/client';
import type { DirectLinkProbe, ParsedCloudLink } from '../api/types';
import { cn } from '../lib/cn';
import { useAppStore } from '../store/useAppStore';
import { useWorkbenchStore } from '../store/useWorkbenchStore';
import { formatProfileCode } from '../theme/tokens';
import { formatBytes, formatDisplayPath } from '../utils/pathDisplay';
import { TransferQueuePanel } from '../components/workbench/TransferQueuePanel';
import {
  Badge,
  Button,
  Input,
  SegmentedTabs,
  Select,
  Textarea,
  Tooltip,
  toast,
} from '../components/ui';

export const CloudDriveView: React.FC = () => {
  const overview = useWorkbenchStore((s) => s.overview);
  const loadOverview = useWorkbenchStore((s) => s.loadOverview);
  const setDownloadDir = useWorkbenchStore((s) => s.setDownloadDir);
  const startDirectDownload = useWorkbenchStore((s) => s.startDirectDownload);
  const saveCloudBookmark = useWorkbenchStore((s) => s.saveCloudBookmark);
  const deleteCloudBookmark = useWorkbenchStore((s) => s.deleteCloudBookmark);
  const setCloudDriveProfile = useWorkbenchStore((s) => s.setCloudDriveProfile);

  const profiles = useAppStore((s) => s.bootstrap?.profiles ?? []);
  const setWorkbenchView = useAppStore((s) => s.setWorkbenchView);

  const [rawText, setRawText] = useState('');
  const [parsedLinks, setParsedLinks] = useState<ParsedCloudLink[]>([]);
  const [parsing, setParsing] = useState(false);

  const [mode, setMode] = useState<'direct' | 'isolated'>('direct');

  // Direct download state
  const [directUrl, setDirectUrl] = useState('');
  const [directProfileId, setDirectProfileId] = useState('0');
  const [customFileName, setCustomFileName] = useState('');
  const [referer, setReferer] = useState('');
  const [probing, setProbing] = useState(false);
  const [probeResult, setProbeResult] = useState<DirectLinkProbe | null>(null);
  const [startingDownload, setStartingDownload] = useState(false);

  // Bookmarks filter
  const [bmSearch, setBmSearch] = useState('');
  const [bmProviderFilter, setBmProviderFilter] = useState('all');

  useEffect(() => {
    if (!overview) {
      void loadOverview();
    }
  }, [loadOverview, overview]);

  // Live smart share-text recognition
  useEffect(() => {
    const clean = rawText.trim();
    if (!clean) {
      setParsedLinks([]);
      return;
    }
    const timer = window.setTimeout(() => {
      setParsing(true);
      void api
        .parseCloudLinks(clean)
        .then((res) => setParsedLinks(res || []))
        .catch(() => setParsedLinks([]))
        .finally(() => setParsing(false));
    }, 160);
    return () => window.clearTimeout(timer);
  }, [rawText]);

  const activeProfiles = useMemo(
    () => profiles.filter((p) => p.trashed === 0 && !p.archived),
    [profiles]
  );

  const profileOptions = useMemo(
    () => [
      { value: '0', label: '本机网络（自动跟随系统代理）' },
      ...activeProfiles.map((p) => ({
        value: String(p.id),
        label: `${formatProfileCode(p.id)} · ${p.config.name}${p.proxyDisplay ? ` · ${p.proxyDisplay}` : ''}`,
      })),
    ],
    [activeProfiles]
  );

  const isolateProfileOptions = useMemo(
    () => [
      { value: '0', label: '默认首个活动窗口' },
      ...activeProfiles.map((p) => ({
        value: String(p.id),
        label: `${formatProfileCode(p.id)} · ${p.config.name}`,
      })),
    ],
    [activeProfiles]
  );

  const workspaces = overview?.cloudWorkspaces ?? [];
  const driveProfiles = overview?.cloudDriveProfiles ?? {};
  const bookmarks = overview?.cloudBookmarks ?? [];

  const filteredBookmarks = useMemo(() => {
    const q = bmSearch.trim().toLowerCase();
    return bookmarks.filter((b) => {
      if (bmProviderFilter !== 'all' && b.providerId !== bmProviderFilter) return false;
      if (q) {
        return [b.title, b.providerName, b.cleanUrl, b.extractCode, b.note]
          .join(' ')
          .toLowerCase()
          .includes(q);
      }
      return true;
    });
  }, [bmProviderFilter, bmSearch, bookmarks]);

  const handleChooseDownloadDir = async () => {
    if (!isTauriRuntime()) return;
    try {
      const { open } = await import('@tauri-apps/plugin-dialog');
      const selected = await open({
        directory: true,
        title: '选择默认下载保存目录',
      });
      if (typeof selected === 'string' && selected) {
        await setDownloadDir(selected);
        toast.success('已更新下载保存目录');
      }
    } catch (e) {
      toast.error(String(e));
    }
  };

  const handleProbeDirect = async () => {
    const clean = directUrl.trim();
    if (!clean) {
      toast.warning('请先填写 HTTP / HTTPS 直链地址');
      return;
    }
    setProbing(true);
    try {
      const res = await api.probeCloudDirectLink(clean, Number(directProfileId) || 0);
      setProbeResult(res);
      if (res.ok && res.fileName && !customFileName.trim()) {
        setCustomFileName(res.fileName);
      }
      if (res.ok) {
        toast.success(`直链探测成功：${res.fileName}`);
      } else {
        toast.warning(res.error || `服务器返回 HTTP ${res.status}`);
      }
    } catch (e) {
      toast.error(String(e));
    } finally {
      setProbing(false);
    }
  };

  const handleStartDirectDownload = async () => {
    const clean = directUrl.trim();
    if (!clean) {
      toast.warning('请先填写 HTTP / HTTPS 直链地址');
      return;
    }
    setStartingDownload(true);
    try {
      await startDirectDownload({
        url: clean,
        fileName: customFileName.trim() || undefined,
        profileId: Number(directProfileId) || 0,
        referer: referer.trim() || undefined,
      });
      toast.success('已加入统一传输队列开始下载');
    } catch (e) {
      toast.error(String(e));
    } finally {
      setStartingDownload(false);
    }
  };

  const handleOpenInIsolatedProfile = async (
    url: string,
    providerId: string,
    providerName: string,
    extractCode?: string,
    explicitProfileId?: number
  ) => {
    try {
      const targetId = explicitProfileId ?? driveProfiles[providerId] ?? 0;
      await api.openWorkbenchPluginUrl(url, targetId, extractCode || undefined);
      toast.success(
        extractCode
          ? `已自动复制提取码「${extractCode}」，并在隔离窗口打开 ${providerName}`
          : `已在隔离窗口打开 ${providerName}`
      );
    } catch (e) {
      toast.error(String(e));
    }
  };

  const handleBookmarkParsed = async (item: ParsedCloudLink) => {
    try {
      const boundId = driveProfiles[item.providerId] ?? 0;
      await saveCloudBookmark({
        id: '',
        title: item.rawSnippet.slice(0, 42) || `${item.providerName} 分享资源`,
        providerId: item.providerId,
        providerName: item.providerName,
        cleanUrl: item.cleanUrl,
        extractCode: item.extractCode,
        note: '',
        tags: [],
        profileId: boundId,
        createdAt: Math.floor(Date.now() / 1000),
      });
      toast.success(`已收藏到「我的网盘书签」：${item.providerName}`);
    } catch (e) {
      toast.error(String(e));
    }
  };

  return (
    <div
      data-testid="cloud-drive-page"
      className="flex flex-1 min-h-0 flex-col overflow-y-auto px-5 py-4"
    >
      <div className="mx-auto flex w-full max-w-[1160px] flex-col gap-3.5 pb-6">
        {/* Top Breadcrumb & Neutral Compliance Notice */}
        <div className="flex flex-wrap items-center justify-between gap-2">
          <div className="flex items-center gap-2.5">
            <Button
              size="xs"
              variant="outline"
              data-testid="cloud-back-canvas-btn"
              onClick={() => setWorkbenchView('canvas')}
            >
              <ArrowLeft className="h-3.5 w-3.5" />
              <span>返回桌面画布</span>
            </Button>
            <div className="flex items-center gap-2">
              <span className="inline-flex h-7 w-7 items-center justify-center rounded-[8px] bg-success-soft text-success border border-success/25">
                <Cloud className="h-4 w-4" />
              </span>
              <div>
                <h1 className="m-0 text-[15px] font-semibold text-ink leading-tight">网盘下载</h1>
                <div className="text-[11.5px] text-ink-muted">
                  17 家主流网盘口令提取码识别 · 原生 Rust 断点续传直链下载 · 多网盘隔离环境免串号
                </div>
              </div>
            </div>
          </div>

          <div className="flex items-center gap-2">
            <span className="hidden lg:inline-flex items-center gap-1 rounded-[7px] bg-subtle border border-hairline px-2.5 py-1 text-[11px] text-ink-muted">
              <ShieldCheck className="h-3.5 w-3.5 text-success shrink-0" />
              <span>遵守各网盘官方账号权益与速率策略，不做破解限速</span>
            </span>
            <Button size="xs" variant="outline" onClick={() => void handleChooseDownloadDir()}>
              <FolderOpen className="h-3.5 w-3.5" />
              <span>{formatDisplayPath(overview?.downloadDir)}</span>
            </Button>
          </div>
        </div>

        {/* Smart Multi-Line Share Text & Link Parser */}
        <section className="rounded-[12px] border border-hairline bg-canvas p-4 flex flex-col gap-3">
          <div className="flex items-center justify-between gap-2 flex-wrap">
            <div className="flex items-center gap-1.5">
              <Sparkles className="h-4 w-4 text-accent" />
              <span className="text-[13px] font-semibold text-ink">
                智能识别分享口令 / 提取码 / 直链
              </span>
            </div>
            <span className="text-[11.5px] text-ink-muted">
              支持百度、夸克、UC、阿里、123、115、蓝奏、移动、天翼、PikPak、TeraBox、OneDrive、Google Drive、MEGA、迅雷、微云、城通与 HTTP 直链
            </span>
          </div>

          <Textarea
            rows={3}
            data-testid="cloud-smart-input"
            placeholder="直接粘贴整段网盘分享文本（支持同时粘贴多行）或 HTTP/HTTPS 直链地址，系统将自动提取规范链接与提取码..."
            value={rawText}
            onChange={(e) => setRawText(e.target.value)}
            className="min-h-[78px]"
          />

          {parsing && (
            <div className="flex items-center gap-1.5 text-[12px] text-ink-muted">
              <Loader2 className="h-3.5 w-3.5 animate-spin text-accent" />
              <span>正在识别网盘平台与提取码...</span>
            </div>
          )}

          {parsedLinks.length > 0 && (
            <div
              data-testid="cloud-parsed-results"
              className="flex flex-col gap-2 pt-1"
            >
              <div className="text-[11.5px] font-semibold text-ink-secondary">
                已识别 {parsedLinks.length} 条链接
              </div>
              <div className="flex flex-col gap-1.5">
                {parsedLinks.map((item) => (
                  <div
                    key={item.id}
                    data-testid={`cloud-parsed-item-${item.providerId}`}
                    className="flex flex-wrap items-center justify-between gap-2.5 rounded-[9px] border border-hairline bg-subtle/60 px-3 py-2"
                  >
                    <div className="flex items-center gap-2 min-w-0 flex-1">
                      <Badge variant={item.supportsDirectDownload ? 'accent' : 'success'}>
                        {item.providerName}
                      </Badge>
                      <span className="truncate text-[12px] font-mono text-ink max-w-[440px]">
                        {item.cleanUrl}
                      </span>
                      {item.extractCode && (
                        <button
                          type="button"
                          data-testid={`cloud-copy-code-${item.providerId}`}
                          onClick={() => {
                            void api.copyToClipboard(item.extractCode);
                            toast.success(`已复制提取码 ${item.extractCode}`);
                          }}
                          className="inline-flex items-center gap-1 rounded-[6px] bg-canvas border border-strong/50 px-2 py-0.5 font-mono text-[11.5px] font-semibold text-ink hover:border-accent cursor-pointer shrink-0"
                        >
                          <span>提取码 {item.extractCode}</span>
                          <Copy className="h-3 w-3 text-ink-muted" />
                        </button>
                      )}
                    </div>

                    <div className="flex items-center gap-1.5 shrink-0">
                      {item.supportsDirectDownload && (
                        <Button
                          size="xs"
                          variant="primary"
                          onClick={() => {
                            setDirectUrl(item.cleanUrl);
                            setMode('direct');
                            toast.info('已填入直链高速下载面板');
                          }}
                        >
                          <Download className="h-3 w-3" />
                          <span>填至直链下载</span>
                        </Button>
                      )}
                      {item.linkKind !== 'magnet' && (
                        <Button
                          size="xs"
                          variant={item.supportsDirectDownload ? 'outline' : 'primary'}
                          onClick={() =>
                            void handleOpenInIsolatedProfile(
                              item.cleanUrl,
                              item.providerId,
                              item.providerName,
                              item.extractCode
                            )
                          }
                        >
                          <ExternalLink className="h-3 w-3" />
                          <span>隔离窗打开</span>
                        </Button>
                      )}
                      <Tooltip content="收藏到我的网盘书签">
                        <Button
                          size="xs"
                          variant="outline"
                          onClick={() => void handleBookmarkParsed(item)}
                        >
                          <BookmarkPlus className="h-3.5 w-3.5" />
                          <span>收藏</span>
                        </Button>
                      </Tooltip>
                    </div>
                  </div>
                ))}
              </div>
            </div>
          )}
        </section>

        {/* Two Clean Action Modes: Direct High-Speed Download vs Isolated Launch & Bookmarks */}
        <section className="rounded-[12px] border border-hairline bg-canvas p-4 flex flex-col gap-3.5">
          <div className="flex flex-wrap items-center justify-between gap-2">
            <SegmentedTabs
              aria-label="网盘下载操作模式"
              value={mode}
              onValueChange={(v) => setMode(v as 'direct' | 'isolated')}
              items={[
                {
                  value: 'direct',
                  label: '直链高速下载',
                  icon: <Download className="h-3.5 w-3.5" />,
                  'data-testid': 'cloud-tab-direct',
                },
                {
                  value: 'isolated',
                  label: '隔离环境打开与收藏',
                  badge: bookmarks.length > 0 ? bookmarks.length : undefined,
                  icon: <Bookmark className="h-3.5 w-3.5" />,
                  'data-testid': 'cloud-tab-isolated',
                },
              ]}
            />
            <span className="text-[11.5px] text-ink-muted">
              {mode === 'direct'
                ? '纯 Rust 流式下载 · 支持 HTTP Range 断点续传与所选环境 Cookie/代理隔离'
                : '为每个网盘绑定独立隔离窗口，多账号登录彻底不串号'}
            </span>
          </div>

          {mode === 'direct' ? (
            <div data-testid="cloud-mode-direct" className="flex flex-col gap-3">
              <div className="flex items-center gap-2">
                <Input
                  size="md"
                  clearable
                  containerClassName="flex-1"
                  data-testid="cloud-direct-url-input"
                  placeholder="输入或带入 HTTP / HTTPS 文件直链地址..."
                  value={directUrl}
                  onChange={(e) => setDirectUrl(e.target.value)}
                />
                <Button
                  size="md"
                  variant="outline"
                  loading={probing}
                  data-testid="cloud-direct-probe-btn"
                  onClick={() => void handleProbeDirect()}
                >
                  <Link2 className="h-3.5 w-3.5" />
                  <span>探测文件信息</span>
                </Button>
              </div>

              {probeResult && (
                <div
                  data-testid="cloud-probe-result"
                  className={cn(
                    'rounded-[9px] border px-3 py-2 text-[12px] flex flex-wrap items-center justify-between gap-2',
                    probeResult.ok
                      ? 'border-success/30 bg-success-soft/50 text-ink'
                      : 'border-warning/35 bg-warning-soft/50 text-ink'
                  )}
                >
                  <div className="flex items-center gap-2 flex-wrap">
                    <CheckCircle2
                      className={cn(
                        'h-4 w-4 shrink-0',
                        probeResult.ok ? 'text-success' : 'text-warning'
                      )}
                    />
                    <span className="font-medium">{probeResult.fileName}</span>
                    {probeResult.contentLength ? (
                      <Badge variant="default" className="tabular-nums">
                        {formatBytes(probeResult.contentLength)}
                      </Badge>
                    ) : null}
                    {probeResult.supportsRange && <Badge variant="success">支持断点续传</Badge>}
                    {probeResult.error && (
                      <span className="text-danger">{probeResult.error}</span>
                    )}
                  </div>
                  <span className="text-[11px] font-mono text-ink-muted">
                    HTTP {probeResult.status || 'ERR'}
                  </span>
                </div>
              )}

              <div className="grid grid-cols-1 md:grid-cols-3 gap-2.5">
                <div className="flex flex-col gap-1">
                  <label className="text-[11.5px] font-medium text-ink-secondary">
                    隔离环境（自动注入 Cookie 与独立代理）
                  </label>
                  <Select
                    size="sm"
                    aria-label="直链下载隔离环境"
                    data-testid="cloud-direct-profile-select"
                    value={directProfileId}
                    onValueChange={(v) => setDirectProfileId(v || '0')}
                    options={profileOptions}
                  />
                </div>
                <div className="flex flex-col gap-1">
                  <label className="text-[11.5px] font-medium text-ink-secondary">
                    自定义文件名（可选，自动防路径穿越）
                  </label>
                  <Input
                    size="sm"
                    data-testid="cloud-direct-filename-input"
                    placeholder="留空则自动从响应头或网址提取"
                    value={customFileName}
                    onChange={(e) => setCustomFileName(e.target.value)}
                  />
                </div>
                <div className="flex flex-col gap-1">
                  <label className="text-[11.5px] font-medium text-ink-secondary">
                    Referer 请求头（可选）
                  </label>
                  <Input
                    size="sm"
                    placeholder="https://example.com/"
                    value={referer}
                    onChange={(e) => setReferer(e.target.value)}
                  />
                </div>
              </div>

              <div className="flex items-center justify-between gap-3 border-t border-hairline pt-3">
                <div className="text-[11.5px] text-ink-muted">
                  文件将保存至{' '}
                  <span className="font-mono text-ink-secondary">
                    {formatDisplayPath(overview?.downloadDir)}
                  </span>
                  （Cookie 仅对匹配域名生效，跳转异域不泄漏）
                </div>
                <Button
                  variant="primary"
                  loading={startingDownload}
                  data-testid="cloud-direct-download-btn"
                  onClick={() => void handleStartDirectDownload()}
                >
                  <Download className="h-4 w-4" />
                  <span>加入传输队列下载</span>
                </Button>
              </div>
            </div>
          ) : (
            <div data-testid="cloud-mode-isolated" className="flex flex-col gap-4">
              {/* Per-Drive Bound Isolated Profile Grid */}
              <div className="grid grid-cols-1 sm:grid-cols-2 lg:grid-cols-3 gap-2">
                {workspaces.map((ws) => {
                  const boundId = String(driveProfiles[ws.providerId] ?? 0);
                  return (
                    <div
                      key={ws.providerId}
                      className="rounded-[10px] border border-hairline bg-subtle/45 p-2.5 flex flex-col gap-2"
                    >
                      <div className="flex items-center justify-between gap-2">
                        <div className="flex items-center gap-2 min-w-0">
                          <span
                            className="h-2.5 w-2.5 rounded-full shrink-0"
                            style={{ backgroundColor: ws.accent }}
                          />
                          <span className="truncate text-[13px] font-semibold text-ink">
                            {ws.name}
                          </span>
                        </div>
                        <Button
                          size="xs"
                          variant="soft"
                          onClick={() =>
                            void handleOpenInIsolatedProfile(
                              ws.homeUrl,
                              ws.providerId,
                              ws.name
                            )
                          }
                        >
                          <ExternalLink className="h-3 w-3" />
                          <span>打开</span>
                        </Button>
                      </div>
                      <Select
                        size="sm"
                        aria-label={`${ws.name}绑定环境`}
                        value={boundId}
                        onValueChange={(v) => {
                          void setCloudDriveProfile(ws.providerId, Number(v) || 0).then(() =>
                            toast.success(`已更新「${ws.name}」专属隔离环境`)
                          );
                        }}
                        options={isolateProfileOptions}
                      />
                    </div>
                  );
                })}
              </div>

              {/* Saved Cloud Bookmarks Directory */}
              <div className="flex flex-col gap-2.5 border-t border-hairline pt-3">
                <div className="flex flex-wrap items-center justify-between gap-2">
                  <span className="text-[13px] font-semibold text-ink">
                    我的网盘书签 / 账号目录 ({bookmarks.length})
                  </span>
                  <div className="flex items-center gap-2">
                    <Input
                      size="sm"
                      clearable
                      leading={<Search className="h-3.5 w-3.5" />}
                      containerClassName="w-[200px]"
                      placeholder="搜索书签或提取码..."
                      value={bmSearch}
                      onChange={(e) => setBmSearch(e.target.value)}
                    />
                    <Select
                      size="sm"
                      aria-label="按网盘筛选"
                      className="w-[140px]"
                      value={bmProviderFilter}
                      onValueChange={(v) => setBmProviderFilter(v || 'all')}
                      options={[
                        { value: 'all', label: '全部网盘' },
                        ...workspaces.map((w) => ({ value: w.providerId, label: w.name })),
                      ]}
                    />
                  </div>
                </div>

                {filteredBookmarks.length === 0 ? (
                  <div className="rounded-[9px] border border-dashed border-hairline bg-subtle/40 px-4 py-5 text-center text-[12px] text-ink-muted">
                    暂无收藏的网盘资源 — 在上方识别分享链接后点击「收藏」，即可归档并关联专属隔离窗口。
                  </div>
                ) : (
                  <div className="flex flex-col gap-1.5">
                    {filteredBookmarks.map((bm) => (
                      <div
                        key={bm.id}
                        className="flex flex-wrap items-center justify-between gap-2 rounded-[9px] border border-hairline bg-subtle/45 px-3 py-2"
                      >
                        <div className="min-w-0 flex-1">
                          <div className="flex items-center gap-1.5 flex-wrap">
                            <Badge variant="success">{bm.providerName}</Badge>
                            <span className="truncate text-[12.5px] font-medium text-ink">
                              {bm.title}
                            </span>
                            {bm.extractCode && (
                              <span className="rounded bg-canvas border border-hairline px-1.5 py-0.5 font-mono text-[11px] text-ink-secondary">
                                码: {bm.extractCode}
                              </span>
                            )}
                          </div>
                          <div className="mt-0.5 truncate text-[11px] font-mono text-ink-muted">
                            {bm.cleanUrl}
                          </div>
                        </div>
                        <div className="flex items-center gap-1 shrink-0">
                          <Button
                            size="xs"
                            variant="soft"
                            onClick={() =>
                              void handleOpenInIsolatedProfile(
                                bm.cleanUrl,
                                bm.providerId,
                                bm.providerName,
                                bm.extractCode,
                                bm.profileId || undefined
                              )
                            }
                          >
                            <ExternalLink className="h-3 w-3" />
                            <span>复制码并打开</span>
                          </Button>
                          <Button
                            size="icon-xs"
                            variant="ghost"
                            aria-label="删除书签"
                            onClick={() =>
                              void deleteCloudBookmark(bm.id).then(() =>
                                toast.info('已删除网盘书签')
                              )
                            }
                          >
                            <Trash2 className="h-3.5 w-3.5" />
                          </Button>
                        </div>
                      </div>
                    ))}
                  </div>
                )}
              </div>
            </div>
          )}
        </section>

        {/* Embedded Unified Transfer Queue */}
        <TransferQueuePanel defaultFilter="cloud" />
      </div>
    </div>
  );
};
