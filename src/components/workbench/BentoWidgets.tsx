import React, { useEffect, useMemo, useState } from 'react';
import {
  ArrowUpRight,
  Blocks,
  Cloud,
  Copy,
  Download,
  ExternalLink,
  Film,
  FolderOpen,
  Globe,
  HardDrive,
  PackagePlus,
  Play,
  RefreshCw,
  Search,
  Sparkles,
  StickyNote,
  Terminal,
  Wrench,
  X,
} from 'lucide-react';
import { api } from '../../api/client';
import type { ParsedCloudLink, ParsedMediaInfo } from '../../api/types';
import { cn } from '../../lib/cn';
import { useAppStore } from '../../store/useAppStore';
import { useWorkbenchStore } from '../../store/useWorkbenchStore';
import { useWorkbenchCanvasStore } from '../../store/useWorkbenchCanvasStore';
import { formatProfileCode } from '../../theme/tokens';
import type { CanvasWidgetItem } from '../../types/workbenchCanvas';
import { formatBytes, formatDisplayPath, formatDuration } from '../../utils/pathDisplay';
import { Badge, Button, Input, Select, Textarea, toast } from '../ui';

export interface WidgetRendererProps {
  widget: CanvasWidgetItem;
  onOpenImportModal: () => void;
}

function renderToolIcon(name: string | undefined) {
  switch (name) {
    case 'globe':
      return <Globe className="h-4 w-4" />;
    case 'wrench':
      return <Wrench className="h-4 w-4" />;
    case 'terminal':
      return <Terminal className="h-4 w-4" />;
    case 'blocks':
      return <Blocks className="h-4 w-4" />;
    case 'video':
      return <Film className="h-4 w-4" />;
    case 'cloud':
      return <Cloud className="h-4 w-4" />;
    default:
      return <Sparkles className="h-4 w-4" />;
  }
}

/* ============================================================================
   1. Video Downloader Desktop Widget (Quick Parse + Quick Download + Expand)
   ============================================================================ */
export const VideoDownloaderWidget: React.FC<{ widget: CanvasWidgetItem }> = () => {
  const overview = useWorkbenchStore((s) => s.overview);
  const toolProgress = useWorkbenchStore((s) => s.toolProgress);
  const startMediaDownload = useWorkbenchStore((s) => s.startMediaDownload);
  const refreshMediaEngine = useWorkbenchStore((s) => s.refreshMediaEngine);
  const profiles = useAppStore((s) => s.bootstrap?.profiles ?? []);
  const setWorkbenchView = useAppStore((s) => s.setWorkbenchView);

  const [url, setUrl] = useState('');
  const [profileId, setProfileId] = useState('0');
  const [parsing, setParsing] = useState(false);
  const [parsed, setParsed] = useState<ParsedMediaInfo | null>(null);
  const [selectedFormat, setSelectedFormat] = useState('best');
  const [installing, setInstalling] = useState(false);

  const engine = overview?.mediaEngine;
  const activeProfiles = useMemo(
    () => profiles.filter((p) => p.trashed === 0 && !p.archived),
    [profiles]
  );

  const profileOptions = useMemo(
    () => [
      { value: '0', label: '本机网络（系统代理）' },
      ...activeProfiles.map((p) => ({
        value: String(p.id),
        label: `${formatProfileCode(p.id)} · ${p.config.name}`,
      })),
    ],
    [activeProfiles]
  );

  const handleParse = async () => {
    const clean = url.trim();
    if (!clean) {
      toast.warning('请先粘贴视频或音频链接');
      return;
    }
    setParsing(true);
    try {
      const info = await api.parseMediaUrl(clean, Number(profileId) || 0);
      setParsed(info);
      setSelectedFormat(info.formatOptions[0]?.id ?? 'best');
      toast.success(`解析成功：${info.title}`);
    } catch (e) {
      toast.error(String(e));
    } finally {
      setParsing(false);
    }
  };

  const handleQuickDownload = async () => {
    const clean = (parsed?.url || url).trim();
    if (!clean) {
      toast.warning('请先粘贴媒体链接');
      return;
    }
    try {
      await startMediaDownload({
        url: clean,
        title: parsed?.title,
        profileId: Number(profileId) || 0,
        formatId: selectedFormat,
        qualityLabel: parsed?.formatOptions.find((f) => f.id === selectedFormat)?.label,
        subtitles: selectedFormat === 'best_sub',
      });
      toast.success('已加入统一传输队列');
    } catch (e) {
      toast.error(String(e));
    }
  };

  const handleInstallYtDlp = async () => {
    setInstalling(true);
    try {
      await api.installOrUpdateYtDlp();
      await refreshMediaEngine();
      toast.success('yt-dlp 解析引擎已就绪');
    } catch (e) {
      toast.error(String(e));
    } finally {
      setInstalling(false);
    }
  };

  return (
    <div className="flex flex-1 min-h-0 flex-col gap-3">
      {/* Compact Engine Status Pills */}
      <div className="flex items-center justify-between gap-2 flex-wrap">
        <div className="flex items-center gap-1.5 flex-wrap">
          <span className="inline-flex items-center gap-1 rounded-[6px] bg-subtle border border-hairline px-2 py-0.5 text-[11px] text-ink-secondary">
            <span
              className={cn(
                'h-1.5 w-1.5 rounded-full',
                engine?.ytDlp.installed ? 'bg-success' : 'bg-warning'
              )}
            />
            <span>yt-dlp {engine?.ytDlp.installed ? engine.ytDlp.version || '已就绪' : '未安装'}</span>
          </span>
          <span className="inline-flex items-center gap-1 rounded-[6px] bg-subtle border border-hairline px-2 py-0.5 text-[11px] text-ink-secondary">
            <span
              className={cn(
                'h-1.5 w-1.5 rounded-full',
                engine?.ffmpeg.installed ? 'bg-success' : 'bg-ink-muted/50'
              )}
            />
            <span>FFmpeg {engine?.ffmpeg.installed ? '已就绪' : '可选'}</span>
          </span>
          <span className="inline-flex items-center gap-1 rounded-[6px] bg-subtle border border-hairline px-2 py-0.5 text-[11px] text-ink-secondary">
            <span
              className={cn(
                'h-1.5 w-1.5 rounded-full',
                engine?.node.installed ? 'bg-success' : 'bg-ink-muted/50'
              )}
            />
            <span>Node {engine?.node.installed ? engine.node.version : '未检测'}</span>
          </span>
        </div>
        {!engine?.ytDlp.installed && (
          <Button
            size="xs"
            variant="soft"
            loading={installing || Boolean(toolProgress)}
            onClick={() => void handleInstallYtDlp()}
          >
            <Download className="h-3 w-3" />
            <span>{toolProgress ? `${toolProgress.percent.toFixed(0)}%` : '安装 yt-dlp'}</span>
          </Button>
        )}
      </div>

      {/* URL Input + Profile Binding */}
      <div className="flex flex-col gap-2">
        <div className="flex items-center gap-1.5">
          <Input
            size="sm"
            clearable
            containerClassName="flex-1"
            data-testid="widget-video-url-input"
            placeholder="粘贴 YouTube / Bilibili / X / 抖音等视频链接..."
            value={url}
            onChange={(e) => setUrl(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === 'Enter') void handleParse();
            }}
          />
          <Button
            size="sm"
            variant="primary"
            loading={parsing}
            data-testid="widget-video-parse-btn"
            onClick={() => void handleParse()}
          >
            解析
          </Button>
        </div>

        <div className="flex items-center gap-2">
          <Select
            size="sm"
            aria-label="复用隔离环境"
            className="flex-1 min-w-0"
            value={profileId}
            onValueChange={(v) => setProfileId(v || '0')}
            options={profileOptions}
          />
          <Button
            size="sm"
            variant="outline"
            data-testid="widget-video-expand-btn"
            onClick={() => setWorkbenchView('video-downloader')}
          >
            <span>完整面板</span>
            <ArrowUpRight className="h-3.5 w-3.5" />
          </Button>
        </div>
      </div>

      {/* Quick Format Presets or Parsed Preview */}
      {parsed ? (
        <div className="mt-auto rounded-[9px] border border-hairline bg-subtle/60 p-2.5 flex flex-col gap-2">
          <div className="flex items-center justify-between gap-2">
            <span className="truncate text-[12.5px] font-semibold text-ink">{parsed.title}</span>
            <Badge variant="accent">{parsed.extractor}</Badge>
          </div>
          <div className="flex items-center justify-between gap-2">
            <div className="flex items-center gap-1 flex-wrap">
              {parsed.formatOptions.slice(0, 4).map((opt) => (
                <button
                  key={opt.id}
                  type="button"
                  onClick={() => setSelectedFormat(opt.id)}
                  className={cn(
                    'rounded-[6px] border px-2 py-0.5 text-[11px] cursor-pointer transition-colors',
                    selectedFormat === opt.id
                      ? 'border-accent bg-accent-soft text-accent font-medium'
                      : 'border-hairline bg-canvas text-ink-secondary hover:border-strong'
                  )}
                >
                  {opt.resolution}
                </button>
              ))}
              {parsed.durationSecs ? (
                <span className="text-[11px] text-ink-muted tabular-nums ml-1">
                  {formatDuration(parsed.durationSecs)}
                </span>
              ) : null}
            </div>
            <Button size="xs" variant="primary" onClick={() => void handleQuickDownload()}>
              <Download className="h-3 w-3" />
              <span>下载</span>
            </Button>
          </div>
        </div>
      ) : (
        <div className="mt-auto flex flex-col gap-2 rounded-[9px] border border-hairline bg-subtle/40 p-2.5">
          <div className="flex items-center justify-between gap-2">
            <span className="text-[11px] font-medium text-ink-secondary">快速画质规格</span>
            <button
              type="button"
              onClick={() => setWorkbenchView('video-downloader')}
              className="text-[11px] text-accent hover:underline cursor-pointer"
            >
              全部规格 →
            </button>
          </div>
          <div className="grid grid-cols-4 gap-1.5">
            {[
              { id: 'best', label: '最佳画质' },
              { id: '1080p', label: '1080P' },
              { id: 'audio_mp3', label: '音频 MP3' },
              { id: 'best_sub', label: '含字幕' },
            ].map((p) => (
              <button
                key={p.id}
                type="button"
                onClick={() => setSelectedFormat(p.id)}
                className={cn(
                  'rounded-[7px] border py-1.5 text-[11px] font-medium transition-colors cursor-pointer',
                  selectedFormat === p.id
                    ? 'border-accent bg-accent-soft text-accent'
                    : 'border-hairline bg-canvas text-ink-secondary hover:border-strong hover:text-ink'
                )}
              >
                {p.label}
              </button>
            ))}
          </div>
          <div className="flex items-center justify-between gap-2 text-[11px] text-ink-muted">
            <span className="truncate">自动复用所选隔离环境 Cookie 与代理，结束后覆零销毁</span>
            <Button size="xs" variant="soft" onClick={() => void handleQuickDownload()}>
              <Download className="h-3 w-3" />
              <span>直接下载</span>
            </Button>
          </div>
        </div>
      )}
    </div>
  );
};

/* ============================================================================
   2. Cloud Drive Downloader Desktop Widget (17-Drive Parser + Quick Action)
   ============================================================================ */
export const CloudDriveWidget: React.FC<{ widget: CanvasWidgetItem }> = () => {
  const startDirectDownload = useWorkbenchStore((s) => s.startDirectDownload);
  const overview = useWorkbenchStore((s) => s.overview);
  const setWorkbenchView = useAppStore((s) => s.setWorkbenchView);

  const [rawText, setRawText] = useState('');
  const [parsedLinks, setParsedLinks] = useState<ParsedCloudLink[]>([]);
  const [parsing, setParsing] = useState(false);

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
    }, 180);
    return () => window.clearTimeout(timer);
  }, [rawText]);

  const firstLink = parsedLinks[0] ?? null;

  const handleOpenIsolated = async (item: ParsedCloudLink) => {
    try {
      const boundProfile = overview?.cloudDriveProfiles[item.providerId] ?? 0;
      await api.openWorkbenchPluginUrl(
        item.cleanUrl,
        boundProfile,
        item.extractCode || undefined
      );
      toast.success(
        item.extractCode
          ? `已复制提取码「${item.extractCode}」并在隔离窗口打开 ${item.providerName}`
          : `已在隔离窗口打开 ${item.providerName}`
      );
    } catch (e) {
      toast.error(String(e));
    }
  };

  const handleDirectDownload = async (item: ParsedCloudLink) => {
    try {
      await startDirectDownload({
        url: item.cleanUrl,
        profileId: 0,
      });
      toast.success('已加入统一传输队列开始原生直链下载');
    } catch (e) {
      toast.error(String(e));
    }
  };

  const quickWorkspaces = (overview?.cloudWorkspaces ?? []).slice(0, 6);

  return (
    <div className="flex flex-1 min-h-0 flex-col gap-3">
      <div className="flex items-center justify-between gap-2">
        <div className="flex items-center gap-1.5 flex-wrap">
          <Badge variant="success">17 家主流网盘</Badge>
          <Badge variant="default">口令提取码</Badge>
          <Badge variant="default">HTTP 断点续传</Badge>
        </div>
        <Button
          size="xs"
          variant="outline"
          data-testid="widget-cloud-expand-btn"
          onClick={() => setWorkbenchView('cloud-drive')}
        >
          <span>完整面板</span>
          <ArrowUpRight className="h-3 w-3" />
        </Button>
      </div>

      <Textarea
        rows={3}
        data-testid="widget-cloud-input"
        placeholder="粘贴任意网盘分享文本（自动提取链接与提取码）或 HTTP/HTTPS 直链..."
        value={rawText}
        onChange={(e) => setRawText(e.target.value)}
        className="min-h-[82px] text-[12px] resize-none"
      />

      {firstLink ? (
        <div
          data-testid="widget-cloud-result"
          className="mt-auto rounded-[9px] border border-hairline bg-subtle/60 px-2.5 py-2 flex items-center justify-between gap-2"
        >
          <div className="min-w-0 flex-1">
            <div className="flex items-center gap-1.5">
              <Badge variant={firstLink.supportsDirectDownload ? 'accent' : 'success'}>
                {firstLink.providerName}
              </Badge>
              {firstLink.extractCode && (
                <button
                  type="button"
                  onClick={() => {
                    void api.copyToClipboard(firstLink.extractCode);
                    toast.success(`已复制提取码 ${firstLink.extractCode}`);
                  }}
                  className="inline-flex items-center gap-1 rounded-[5px] bg-canvas border border-hairline px-1.5 py-0.5 font-mono text-[11px] text-ink hover:border-accent cursor-pointer"
                >
                  <span>码: {firstLink.extractCode}</span>
                  <Copy className="h-2.5 w-2.5 text-ink-muted" />
                </button>
              )}
              {parsedLinks.length > 1 && (
                <span className="text-[11px] text-ink-muted">共 {parsedLinks.length} 条</span>
              )}
            </div>
            <div className="mt-0.5 truncate text-[11px] text-ink-muted">{firstLink.cleanUrl}</div>
          </div>

          <div className="flex items-center gap-1 shrink-0">
            {firstLink.supportsDirectDownload ? (
              <Button
                size="xs"
                variant="primary"
                onClick={() => void handleDirectDownload(firstLink)}
              >
                <Download className="h-3 w-3" />
                <span>直链下载</span>
              </Button>
            ) : (
              <Button
                size="xs"
                variant="primary"
                onClick={() => void handleOpenIsolated(firstLink)}
              >
                <ExternalLink className="h-3 w-3" />
                <span>隔离窗打开</span>
              </Button>
            )}
          </div>
        </div>
      ) : (
        <div className="mt-auto flex flex-col gap-2 rounded-[9px] border border-hairline bg-subtle/40 p-2.5">
          <div className="flex items-center justify-between gap-2 text-[11px]">
            <span className="font-medium text-ink-secondary">常用网盘隔离直达</span>
            <span className="text-ink-muted">
              {parsing ? '正在智能识别...' : '多账号按环境独立隔离'}
            </span>
          </div>
          <div className="grid grid-cols-3 gap-1.5">
            {quickWorkspaces.map((ws) => (
              <button
                key={ws.providerId}
                type="button"
                onClick={() =>
                  void api
                    .openWorkbenchPluginUrl(
                      ws.homeUrl,
                      overview?.cloudDriveProfiles[ws.providerId] ?? 0
                    )
                    .then(() => toast.success(`已在隔离窗口打开 ${ws.name}`))
                    .catch((e) => toast.error(String(e)))
                }
                className="flex items-center gap-1.5 rounded-[7px] border border-hairline bg-canvas px-2 py-1 text-[11px] font-medium text-ink-secondary hover:border-strong hover:text-ink transition-colors cursor-pointer"
              >
                <span
                  className="h-2 w-2 rounded-full shrink-0"
                  style={{ backgroundColor: ws.accent }}
                />
                <span className="truncate">{ws.name}</span>
              </button>
            ))}
          </div>
        </div>
      )}
    </div>
  );
};

/* ============================================================================
   3. Unified Transfer Queue Desktop Widget
   ============================================================================ */
export const TransferQueueWidget: React.FC<{ widget: CanvasWidgetItem }> = ({ widget }) => {
  const overview = useWorkbenchStore((s) => s.overview);
  const cancelTransfer = useWorkbenchStore((s) => s.cancelTransfer);
  const retryTransfer = useWorkbenchStore((s) => s.retryTransfer);
  const openTransferLocation = useWorkbenchStore((s) => s.openTransferLocation);
  const setWorkbenchView = useAppStore((s) => s.setWorkbenchView);

  const transfers = overview?.transfers ?? [];
  const limit = widget.size === 'XL' || widget.size === 'L' ? 5 : 2;
  const visible = transfers.slice(0, limit);
  const activeCount = transfers.filter(
    (t) => t.status === 'running' || t.status === 'queued'
  ).length;

  return (
    <div className="flex flex-1 min-h-0 flex-col justify-between gap-2">
      {visible.length === 0 ? (
        <div className="flex flex-1 items-center justify-between gap-3 rounded-[9px] border border-dashed border-hairline bg-subtle/35 px-3 py-3">
          <div className="min-w-0">
            <div className="text-[12.5px] font-medium text-ink">传输队列空闲</div>
            <div className="text-[11px] text-ink-muted mt-0.5 truncate">
              保存目录：{formatDisplayPath(overview?.downloadDir)}
            </div>
          </div>
          <Button
            size="xs"
            variant="outline"
            onClick={() => setWorkbenchView('transfers')}
          >
            打开全部队列
          </Button>
        </div>
      ) : (
        <div className="flex flex-col gap-1.5 overflow-y-auto">
          {visible.map((rec) => {
            const isRunning = rec.status === 'running' || rec.status === 'queued';
            const isDone = rec.status === 'completed';
            const pct = isDone ? 100 : Math.max(0, Math.min(100, rec.percent || 0));
            return (
              <div
                key={rec.id}
                className="rounded-[8px] border border-hairline bg-subtle/45 px-2.5 py-1.5 flex flex-col gap-1"
              >
                <div className="flex items-center justify-between gap-2">
                  <div className="flex items-center gap-1.5 min-w-0 flex-1">
                    {rec.source === 'cloud' ? (
                      <Cloud className="h-3.5 w-3.5 text-success shrink-0" />
                    ) : (
                      <Film className="h-3.5 w-3.5 text-accent shrink-0" />
                    )}
                    <span className="truncate text-[12px] font-medium text-ink">
                      {rec.title || rec.fileName}
                    </span>
                  </div>
                  <div className="flex items-center gap-1 shrink-0 tabular-nums text-[11px] text-ink-muted">
                    <span>
                      {isRunning
                        ? rec.speedText || `${pct.toFixed(0)}%`
                        : isDone
                          ? formatBytes(rec.downloadedBytes)
                          : rec.status === 'failed'
                            ? '失败'
                            : '已取消'}
                    </span>
                    {isRunning && (
                      <button
                        type="button"
                        aria-label="取消下载"
                        onClick={() => void cancelTransfer(rec.id)}
                        className="inline-flex h-5 w-5 items-center justify-center rounded text-ink-muted hover:bg-danger-soft hover:text-danger cursor-pointer"
                      >
                        <X className="h-3 w-3" />
                      </button>
                    )}
                    {isDone && (
                      <button
                        type="button"
                        aria-label="打开所在文件夹"
                        onClick={() => void openTransferLocation(rec.id)}
                        className="inline-flex h-5 w-5 items-center justify-center rounded text-ink-muted hover:bg-hover hover:text-ink cursor-pointer"
                      >
                        <FolderOpen className="h-3 w-3" />
                      </button>
                    )}
                    {(rec.status === 'failed' || rec.status === 'cancelled') && (
                      <button
                        type="button"
                        aria-label="重试下载"
                        onClick={() => void retryTransfer(rec.id)}
                        className="inline-flex h-5 w-5 items-center justify-center rounded text-ink-muted hover:bg-hover hover:text-ink cursor-pointer"
                      >
                        <RefreshCw className="h-3 w-3" />
                      </button>
                    )}
                  </div>
                </div>
                <div className="h-1 w-full overflow-hidden rounded-full bg-canvas">
                  <div
                    className={cn(
                      'h-full rounded-full transition-[width] duration-200',
                      isDone ? 'bg-success' : rec.status === 'failed' ? 'bg-danger' : 'bg-accent'
                    )}
                    style={{ width: `${Math.max(pct, isRunning ? 4 : 0)}%` }}
                  />
                </div>
              </div>
            );
          })}
        </div>
      )}

      <div className="flex items-center justify-between text-[11px] text-ink-muted pt-0.5">
        <span className="tabular-nums">
          共 {transfers.length} 条{activeCount > 0 ? ` · ${activeCount} 进行中` : ''}
        </span>
        <button
          type="button"
          onClick={() => setWorkbenchView('transfers')}
          className="text-accent hover:underline cursor-pointer font-medium"
        >
          查看完整队列 →
        </button>
      </div>
    </div>
  );
};

/* ============================================================================
   4. Sticky Note Desktop Widget (Editable multi-instance memo)
   ============================================================================ */
export const StickyNoteWidget: React.FC<{ widget: CanvasWidgetItem }> = ({ widget }) => {
  const updateWidget = useWorkbenchCanvasStore((s) => s.updateWidget);

  return (
    <textarea
      data-testid={`sticky-note-body-${widget.id}`}
      value={widget.noteContent ?? ''}
      onChange={(e) => updateWidget(widget.id, { noteContent: e.target.value })}
      placeholder="在此自由写下便签、待办清单、灵感或提取码..."
      className={cn(
        'flex-1 min-h-[96px] w-full resize-none rounded-[8px] border border-hairline/70 bg-canvas/65 px-2.5 py-2',
        'text-[12px] leading-relaxed text-ink placeholder:text-ink-muted outline-none',
        'focus:border-accent/50 focus:bg-canvas transition-colors'
      )}
    />
  );
};

/* ============================================================================
   5. Custom Web Tool & Local Plugin Desktop Tile
   ============================================================================ */
export const ToolOrPluginWidget: React.FC<{ widget: CanvasWidgetItem }> = ({ widget }) => {
  const overview = useWorkbenchStore((s) => s.overview);
  const profiles = useAppStore((s) => s.bootstrap?.profiles ?? []);
  const [opening, setOpening] = useState(false);

  const plugin = useMemo(
    () => (widget.pluginId ? overview?.plugins.find((p) => p.id === widget.pluginId) : undefined),
    [overview?.plugins, widget.pluginId]
  );

  const url = plugin?.entryUrl || widget.toolUrl || '';
  const desc = plugin?.description || widget.toolDesc || '模块化效率卡片，支持隔离窗口直开';
  const targetProfileId = plugin?.defaultProfileId ?? widget.profileId ?? 0;
  const boundProfile = profiles.find((p) => p.id === targetProfileId);

  const handleOpen = async () => {
    if (!url) {
      toast.info('该本地插件未声明外部网页入口');
      return;
    }
    setOpening(true);
    try {
      await api.openWorkbenchPluginUrl(url, targetProfileId);
      toast.success(`已在隔离环境中打开「${widget.title}」`);
    } catch (e) {
      toast.error(String(e));
    } finally {
      setOpening(false);
    }
  };

  return (
    <div className="flex flex-1 min-h-0 flex-col justify-between gap-2">
      <div className="flex flex-col gap-1.5">
        <div className="flex items-center gap-2">
          <span className="inline-flex h-8 w-8 shrink-0 items-center justify-center rounded-[8px] bg-accent-soft text-accent border border-accent/20">
            {renderToolIcon(plugin?.icon || widget.toolIcon)}
          </span>
          <div className="min-w-0 flex-1">
            <div className="truncate text-[12px] font-medium text-ink">
              {plugin ? `v${plugin.version}` : '自定义卡片'}
            </div>
            <div className="truncate text-[11px] text-ink-muted">
              {boundProfile
                ? `${formatProfileCode(boundProfile.id)} · ${boundProfile.config.name}`
                : '默认活动隔离窗'}
            </div>
          </div>
        </div>
        <p className="m-0 text-[11.5px] text-ink-secondary line-clamp-2 leading-snug">{desc}</p>
      </div>

      <Button
        size="xs"
        variant="soft"
        loading={opening}
        disabled={!url}
        onClick={() => void handleOpen()}
        className="w-full justify-center"
      >
        <ExternalLink className="h-3 w-3" />
        <span>{url ? '在隔离窗打开' : '本地清单模块'}</span>
      </Button>
    </div>
  );
};

/* ============================================================================
   6. Optional Isolated Profile Quick Launcher Widget
   ============================================================================ */
export const ProfileLauncherWidget: React.FC<{ widget: CanvasWidgetItem }> = () => {
  const profiles = useAppStore((s) => s.bootstrap?.profiles ?? []);
  const running = useAppStore((s) => s.bootstrap?.running ?? []);
  const setSpace = useAppStore((s) => s.setSpace);

  const runningSet = useMemo(() => new Set(running.map((r) => r.profileId)), [running]);
  const topProfiles = useMemo(
    () =>
      profiles
        .filter((p) => p.trashed === 0 && !p.archived)
        .sort((a, b) => Number(b.favorite) - Number(a.favorite) || b.lastUsed - a.lastUsed)
        .slice(0, 4),
    [profiles]
  );

  const handleLaunch = async (id: number, name: string) => {
    try {
      if (runningSet.has(id)) {
        await api.focusProfile(id);
        toast.success(`已定位运行窗口「${name}」`);
      } else {
        await api.openProfile(id);
        toast.success(`正在启动隔离环境「${name}」`);
      }
    } catch (e) {
      toast.error(String(e));
    }
  };

  return (
    <div className="flex flex-1 min-h-0 flex-col justify-between gap-2">
      <div className="grid grid-cols-2 gap-1.5">
        {topProfiles.map((p) => {
          const isRunning = runningSet.has(p.id);
          return (
            <button
              key={p.id}
              type="button"
              onClick={() => void handleLaunch(p.id, p.config.name)}
              className="flex items-center justify-between gap-2 rounded-[8px] border border-hairline bg-subtle/55 px-2.5 py-2 text-left hover:border-strong hover:bg-subtle transition-colors cursor-pointer"
            >
              <div className="min-w-0">
                <div className="truncate text-[12px] font-medium text-ink">{p.config.name}</div>
                <div className="text-[10.5px] text-ink-muted tabular-nums">
                  {formatProfileCode(p.id)} · {isRunning ? '运行中' : '就绪'}
                </div>
              </div>
              <Play
                className={cn(
                  'h-3.5 w-3.5 shrink-0',
                  isRunning ? 'text-success fill-success' : 'text-accent'
                )}
              />
            </button>
          );
        })}
      </div>
      <div className="flex items-center justify-between text-[11px] text-ink-muted">
        <span>可选桥接 · 不用时可在编辑态移除</span>
        <button
          type="button"
          onClick={() => setSpace('browser')}
          className="text-accent hover:underline cursor-pointer font-medium"
        >
          进入浏览器空间 →
        </button>
      </div>
    </div>
  );
};

/* ============================================================================
   7. Desktop Clock & Quick Commands Widget
   ============================================================================ */
export const ClockActionsWidget: React.FC<{ onOpenImportModal: () => void }> = ({
  onOpenImportModal,
}) => {
  const [nowDate, setNowDate] = useState(() => new Date());
  const setCommandPaletteOpen = useAppStore((s) => s.setCommandPaletteOpen);
  const addWidget = useWorkbenchCanvasStore((s) => s.addWidget);
  const setWorkbenchView = useAppStore((s) => s.setWorkbenchView);

  useEffect(() => {
    const id = window.setInterval(() => setNowDate(new Date()), 15000);
    return () => window.clearInterval(id);
  }, []);

  const hh = String(nowDate.getHours()).padStart(2, '0');
  const mm = String(nowDate.getMinutes()).padStart(2, '0');
  const weekdays = ['周日', '周一', '周二', '周三', '周四', '周五', '周六'];
  const dateStr = `${nowDate.getMonth() + 1}月${nowDate.getDate()}日 · ${weekdays[nowDate.getDay()]}`;

  return (
    <div className="flex flex-1 min-h-0 flex-col justify-between gap-2">
      <div className="flex items-baseline justify-between gap-2">
        <span className="text-[26px] font-bold tracking-tight text-ink tabular-nums leading-none">
          {hh}:{mm}
        </span>
        <span className="text-[11px] text-ink-muted tabular-nums">{dateStr}</span>
      </div>

      <div className="grid grid-cols-2 gap-1.5">
        <button
          type="button"
          onClick={() => setCommandPaletteOpen(true)}
          className="flex items-center gap-1.5 rounded-[7px] border border-hairline bg-subtle/60 px-2 py-1.5 text-[11px] font-medium text-ink-secondary hover:border-strong hover:text-ink cursor-pointer transition-colors"
        >
          <Search className="h-3 w-3 text-accent shrink-0" />
          <span className="truncate">命令面板</span>
        </button>
        <button
          type="button"
          onClick={() => {
            addWidget({
              type: 'sticky-note',
              title: '新建便签',
              size: 'S',
              tone: 'amber',
              noteContent: '',
            });
            toast.success('已添加一张新桌面便签');
          }}
          className="flex items-center gap-1.5 rounded-[7px] border border-hairline bg-subtle/60 px-2 py-1.5 text-[11px] font-medium text-ink-secondary hover:border-strong hover:text-ink cursor-pointer transition-colors"
        >
          <StickyNote className="h-3 w-3 text-warning shrink-0" />
          <span className="truncate">新建便签</span>
        </button>
        <button
          type="button"
          onClick={onOpenImportModal}
          className="flex items-center gap-1.5 rounded-[7px] border border-hairline bg-subtle/60 px-2 py-1.5 text-[11px] font-medium text-ink-secondary hover:border-strong hover:text-ink cursor-pointer transition-colors"
        >
          <PackagePlus className="h-3 w-3 text-accent shrink-0" />
          <span className="truncate">导入插件</span>
        </button>
        <button
          type="button"
          onClick={() => setWorkbenchView('transfers')}
          className="flex items-center gap-1.5 rounded-[7px] border border-hairline bg-subtle/60 px-2 py-1.5 text-[11px] font-medium text-ink-secondary hover:border-strong hover:text-ink cursor-pointer transition-colors"
        >
          <HardDrive className="h-3 w-3 text-success shrink-0" />
          <span className="truncate">传输队列</span>
        </button>
      </div>
    </div>
  );
};

/* ============================================================================
   Dispatcher
   ============================================================================ */
export const BentoWidgetBody: React.FC<WidgetRendererProps> = ({
  widget,
  onOpenImportModal,
}) => {
  switch (widget.type) {
    case 'video-downloader':
      return <VideoDownloaderWidget widget={widget} />;
    case 'cloud-drive':
      return <CloudDriveWidget widget={widget} />;
    case 'transfer-queue':
      return <TransferQueueWidget widget={widget} />;
    case 'sticky-note':
      return <StickyNoteWidget widget={widget} />;
    case 'web-tool':
    case 'local-plugin':
      return <ToolOrPluginWidget widget={widget} />;
    case 'profile-launcher':
      return <ProfileLauncherWidget widget={widget} />;
    case 'clock-actions':
      return <ClockActionsWidget onOpenImportModal={onOpenImportModal} />;
  }
};
