import { visibleInterval } from '../../runtime/visibleInterval';
import React, { useEffect, useMemo, useState } from 'react';
import {
  Blocks,
  Cloud,
  Copy,
  Download,
  ExternalLink,
  FileText,
  Film,
  FolderOpen,
  Globe,
  HardDrive,
  Link2,
  PackagePlus,
  Play,
  RefreshCw,
  Search,
  ShieldCheck,
  Smartphone,
  Sparkles,
  StickyNote,
  Terminal,
  Upload,
  Wrench,
  X,
} from 'lucide-react';
import { api, isTauriRuntime } from '../../api/client';
import type { InboxItem, ParsedCloudLink, ParsedMediaInfo, ProfileView, TransferRecord } from '../../api/types';
import { cn } from '../../lib/cn';
import { useAppStore } from '../../store/useAppStore';
import { useSyncUpdaterStore } from '../../store/useSyncUpdaterStore';
import { useWorkbenchStore } from '../../store/useWorkbenchStore';
import { useWorkbenchCanvasStore } from '../../store/useWorkbenchCanvasStore';
import { formatProfileCode } from '../../theme/tokens';
import type { CanvasWidgetItem } from '../../types/workbenchCanvas';
import { formatBytes, formatDisplayPath, formatDuration } from '../../utils/pathDisplay';
import { Badge, Button, Input, Select, Textarea, toast } from '../ui';
import { getTransferCategory } from './TransferQueuePanel';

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
    <div className="flex flex-1 min-h-0 flex-col gap-2.5">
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
            variant="outline"
            className="border-warning/35 bg-warning-soft/70 text-warning hover:bg-warning-soft"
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
            variant="soft"
            loading={parsing}
            data-testid="widget-video-parse-btn"
            onClick={() => void handleParse()}
          >
            解析
          </Button>
        </div>

        <Select
          size="sm"
          aria-label="复用隔离环境"
          className="w-full"
          value={profileId}
          onValueChange={(v) => setProfileId(v || '0')}
          options={profileOptions}
        />
      </div>

      {/* Quick Format Presets or Parsed Preview */}
      {parsed ? (
        <div className="flex flex-1 flex-col justify-between gap-2 rounded-[9px] border border-hairline bg-subtle/60 p-2.5">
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
            <Button size="xs" variant="soft" onClick={() => void handleQuickDownload()}>
              <Download className="h-3 w-3" />
              <span>下载</span>
            </Button>
          </div>
        </div>
      ) : (
        <div className="flex flex-1 flex-col justify-between gap-2 rounded-[9px] border border-hairline bg-subtle/40 p-2.5">
          <div className="flex items-center justify-between gap-2">
            <span className="text-[11px] font-medium text-ink-secondary">画质与输出规格</span>
            <span className="text-[11px] text-ink-muted">支持 4K / 音频 / 字幕</span>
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
    <div className="flex flex-1 min-h-0 flex-col gap-2.5">
      <div className="flex items-center justify-between gap-2 flex-wrap">
        <div className="flex items-center gap-1.5 flex-wrap">
          <Badge variant="success">17 家主流网盘</Badge>
          <Badge variant="default">口令提取码</Badge>
          <Badge variant="default">HTTP 断点续传</Badge>
        </div>
        {rawText.trim().length > 0 && (
          <button
            type="button"
            onClick={() => setRawText('')}
            className="text-[11px] text-ink-muted hover:text-ink cursor-pointer"
          >
            清空
          </button>
        )}
      </div>

      <Textarea
        rows={3}
        data-testid="widget-cloud-input"
        placeholder="粘贴任意网盘分享文本（自动提取链接与提取码）或 HTTP/HTTPS 直链..."
        value={rawText}
        onChange={(e) => setRawText(e.target.value)}
        className="flex-1 min-h-[82px] text-[12px] resize-none"
      />

      {firstLink ? (
        <div
          data-testid="widget-cloud-result"
          className="rounded-[9px] border border-hairline bg-subtle/60 px-2.5 py-2 flex items-center justify-between gap-2 shrink-0"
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
                variant="soft"
                onClick={() => void handleDirectDownload(firstLink)}
              >
                <Download className="h-3 w-3" />
                <span>直链下载</span>
              </Button>
            ) : (
              <Button
                size="xs"
                variant="soft"
                onClick={() => void handleOpenIsolated(firstLink)}
              >
                <ExternalLink className="h-3 w-3" />
                <span>隔离窗打开</span>
              </Button>
            )}
          </div>
        </div>
      ) : (
        <div className="flex flex-col gap-2 rounded-[9px] border border-hairline bg-subtle/40 p-2.5 shrink-0">
          <div className="flex items-center justify-between gap-2 text-[11px]">
            <span className="font-medium text-ink-secondary">常用网盘隔离直达</span>
            <span className="text-ink-muted">
              {parsing ? '正在智能识别...' : '粘贴口令即自动提取密码'}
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

  const transfers = overview?.transfers ?? [];
  const limit = widget.size === 'XL' || widget.size === 'L' ? 5 : 2;
  const visible = transfers.slice(0, limit);
  const activeCount = transfers.filter(
    (t) => t.status === 'running' || t.status === 'queued'
  ).length;

  return (
    <div className="flex flex-1 min-h-0 flex-col justify-between gap-2">
      {visible.length === 0 ? (
        <div className="flex flex-1 items-center justify-between gap-3 rounded-[9px] border border-dashed border-hairline bg-subtle/35 px-3 py-2.5">
          <div className="min-w-0">
            <div className="text-[12.5px] font-medium text-ink">传输队列空闲</div>
            <div className="text-[11px] text-ink-muted mt-0.5 truncate">
              在上方视频或网盘模块发起下载，进度与历史将实时汇总于此
            </div>
          </div>
          <Badge variant="default" className="shrink-0 font-mono">
            {formatDisplayPath(overview?.downloadDir)}
          </Badge>
        </div>
      ) : (
        <div className="flex flex-col gap-1.5 overflow-y-auto">
          {visible.map((rec) => {
            const category = getTransferCategory(rec);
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
                    {category === 'airdrop' ? (
                      <Smartphone className="h-3.5 w-3.5 text-accent shrink-0" />
                    ) : category === 'cloud' ? (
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

      <div className="flex items-center justify-between text-[11px] text-ink-muted pt-0.5 tabular-nums">
        <span>
          共 {transfers.length} 条任务{activeCount > 0 ? ` · ${activeCount} 进行中` : ' · 已同步'}
        </span>
        <span className="font-mono truncate max-w-[180px]">
          {formatDisplayPath(overview?.downloadDir)}
        </span>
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
    const id = visibleInterval(() => setNowDate(new Date()), 15000);
    return () => id();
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
   8. Optional Phone Link & AirDrop Desktop Widget (LumaPocket Sync v2.0 Phase 2)
   ============================================================================ */
function formatShortPeerLabel(name: string): string {
  const cleaned = (name || '')
    .replace(/^(PocketChat|LumaBrowse)\s*[·•-]\s*/i, '')
    .trim();
  return cleaned || name || '已配对手机';
}

import {QuotaWidget} from '../../pages/AiQuotaPage';
const EMPTY_PROFILES: ProfileView[] = [];
const EMPTY_TRANSFERS: TransferRecord[] = [];

export const PhoneLinkWidget: React.FC<{ widget: CanvasWidgetItem }> = ({ widget }) => {
  const profiles = useAppStore((s) => s.bootstrap?.profiles ?? EMPTY_PROFILES);
  const setSpace = useAppStore((s) => s.setSpace);
  const setPage = useAppStore((s) => s.setPage);
  const setWorkbenchView = useAppStore((s) => s.setWorkbenchView);

  const syncStatus = useSyncUpdaterStore((s) => s.syncStatus);
  const inboxItems = useSyncUpdaterStore((s) => s.inboxItems);
  const syncingWorkbench = useSyncUpdaterStore((s) => s.syncingWorkbench);
  const sendingFile = useSyncUpdaterStore((s) => s.sendingFile);
  const syncWorkbenchWithPeer = useSyncUpdaterStore((s) => s.syncWorkbenchWithPeer);
  const sendFileToPeer = useSyncUpdaterStore((s) => s.sendFileToPeer);
  const dismissInboxItem = useSyncUpdaterStore((s) => s.dismissInboxItem);
  const refreshInbox = useSyncUpdaterStore((s) => s.refreshInbox);

  const transfers = useWorkbenchStore((s) => s.overview?.transfers ?? EMPTY_TRANSFERS);

  const [targetScope, setTargetScope] = useState('workbench');
  const [dragActive, setDragActive] = useState(false);

  useEffect(() => {
    void refreshInbox();
  }, [refreshInbox]);

  const trustedPeers = syncStatus?.trustedPeers ?? [];
  const primaryPeer = trustedPeers[0] ?? null;

  const syncedProfiles = useMemo(
    () => profiles.filter((p) => !p.archived && p.trashed === 0 && p.syncToPhone),
    [profiles]
  );

  const scopeOptions = useMemo(
    () => [
      { value: 'workbench', label: '范围：工作台' },
      ...syncedProfiles.map((p) => ({
        value: p.syncUuid,
        label: `环境：${p.config.name}`,
      })),
    ],
    [syncedProfiles]
  );

  const goPhoneSync = () => {
    setSpace('browser');
    setPage('phone-sync');
  };

  const handleSyncWorkbench = async () => {
    if (!primaryPeer) {
      toast.info('尚未配对手机，正在前往「手机互联」扫码连接');
      goPhoneSync();
      return;
    }
    try {
      const res = await syncWorkbenchWithPeer(primaryPeer.nodeId);
      toast.success(
        `已完成工作台同步（便签 ${res.stats.memosMerged} · 网盘收藏 ${res.stats.bookmarksMerged} · 工具卡 ${res.stats.toolsMerged}）`
      );
    } catch (e) {
      toast.error(`同步工作台失败：${String(e)}`);
    }
  };

  const triggerSendPath = async (filePath: string) => {
    if (!primaryPeer) {
      toast.info('尚未配对手机，正在前往「手机互联」扫码连接');
      goPhoneSync();
      return;
    }
    try {
      const res = await sendFileToPeer(filePath, primaryPeer.nodeId, targetScope);
      toast.success(`已向「${formatShortPeerLabel(primaryPeer.name)}」发送隔空快传：${res.fileName}`);
    } catch (e) {
      toast.error(`隔空快传失败：${String(e)}`);
    }
  };

  const handlePickAndSendFile = async () => {
    if (!primaryPeer) {
      toast.info('请先在「手机互联」配对手机设备后再使用隔空快传');
      goPhoneSync();
      return;
    }
    if (!isTauriRuntime()) {
      toast.info('桌面运行态下将弹出系统文件选择器并经 Iroh 隔空发往手机');
      return;
    }
    try {
      const { open } = await import('@tauri-apps/plugin-dialog');
      const selected = await open({
        title: '选择要隔空发送到手机的文件',
        multiple: false,
      });
      if (!selected || Array.isArray(selected)) return;
      await triggerSendPath(selected);
    } catch (e) {
      toast.error(String(e));
    }
  };

  const handleDropFile = async (e: React.DragEvent<HTMLDivElement>) => {
    e.preventDefault();
    setDragActive(false);
    const file = e.dataTransfer?.files?.[0] as (File & { path?: string }) | undefined;
    const nativePath = file?.path?.trim();
    if (nativePath) {
      await triggerSendPath(nativePath);
    } else {
      await handlePickAndSendFile();
    }
  };

  const handleOpenInboxUrl = async (item: InboxItem) => {
    const matchedProfile =
      item.profileId ??
      profiles.find((p) => !p.archived && p.trashed === 0 && p.syncUuid === item.scope)?.id ??
      0;
    try {
      await api.openWorkbenchPluginUrl(item.content, matchedProfile);
      toast.success(
        item.profileName
          ? `已在隔离环境「${item.profileName}」中打开链接（未触碰系统剪贴板）`
          : '已在桌面隔离环境中打开链接'
      );
    } catch (e) {
      toast.error(String(e));
    }
  };

  const handleCopyClipboardItem = async (item: InboxItem) => {
    if (item.scope !== 'clipboard') return;
    try {
      await api.copyToClipboard(item.content);
      toast.success('已复制到系统剪贴板');
    } catch (e) {
      toast.error(String(e));
    }
  };

  const jump = (id:string) => {
    useSyncUpdaterStore.getState().setPhoneSection(id);
    goPhoneSync();
  };
  const maxVisibleItems = widget.size === 'L' || widget.size === 'XL' ? 3 : 2;
  const visibleInbox = inboxItems.slice(0, maxVisibleItems);
  const recentRemoteTransfers = useMemo(
    () =>
      transfers
        .filter((t) => getTransferCategory(t) === 'airdrop' || Boolean(t.syncUuid))
        .slice(0, 2),
    [transfers]
  );

  return (
    <div data-testid="widget-phone-link" className="flex flex-1 min-h-0 flex-col justify-between gap-1">
      {/* Compact Top Bar */}
      <div className="flex items-center justify-between gap-2 flex-wrap">
        {primaryPeer ? (
          <button
            type="button"
            data-testid="widget-phone-peer-pill"
            onClick={goPhoneSync}
            className="inline-flex items-center gap-1.5 rounded-[7px] border border-success/25 bg-success-soft/80 px-2 py-0.5 text-[11px] font-medium text-success hover:brightness-95 transition-all cursor-pointer max-w-[195px]"
          >
            <span className="h-1.5 w-1.5 rounded-full bg-success shrink-0" />
            <span className="truncate">{formatShortPeerLabel(primaryPeer.name)}</span>
            {trustedPeers.length > 1 && (
              <span className="tabular-nums opacity-75 shrink-0">+{trustedPeers.length - 1}</span>
            )}
          </button>
        ) : (
          <button
            type="button"
            data-testid="widget-phone-unpaired-btn"
            onClick={goPhoneSync}
            className="inline-flex items-center gap-1.5 rounded-[7px] border border-hairline bg-subtle px-2 py-0.5 text-[11px] font-medium text-ink-secondary hover:border-strong hover:text-ink transition-colors cursor-pointer"
          >
            <Smartphone className="h-3 w-3 text-ink-muted shrink-0" />
            <span>未配对 · 前往手机互联</span>
          </button>
        )}

        <Button
          size="xs"
          variant="soft"
          loading={syncingWorkbench}
          data-testid="widget-phone-sync-wb-btn"
          onClick={() => void handleSyncWorkbench()}
        >
          {!syncingWorkbench && <RefreshCw className="h-3 w-3" />}
          <span>同步便签与收藏</span>
        </Button>
      </div>

      {/* Sleek AirDrop Dropzone */}
      <div
        data-testid="widget-phone-dropzone"
        onDragOver={(e) => {
          e.preventDefault();
          if (!dragActive) setDragActive(true);
        }}
        onDragLeave={() => setDragActive(false)}
        onDrop={(e) => void handleDropFile(e)}
        className={cn(
          'rounded-[8px] border border-dashed px-2.5 py-1.5 flex items-center justify-between gap-2 transition-colors',
          dragActive
            ? 'border-accent bg-accent-soft/55'
            : 'border-hairline bg-subtle/45 hover:border-strong/80'
        )}
      >
        <div className="flex items-center gap-1.5 min-w-0 flex-1">
          <Select
            size="sm"
            aria-label="隔空快传目标范围"
            className="w-[126px] shrink-0"
            value={targetScope}
            onValueChange={(v) => setTargetScope(v || 'workbench')}
            options={scopeOptions}
          />
          <span className="hidden sm:inline truncate text-[11px] text-ink-muted">
            拖放快传
          </span>
        </div>
        <Button
          size="xs"
          variant="outline"
          loading={sendingFile}
          data-testid="widget-phone-send-file-btn"
          onClick={() => void handlePickAndSendFile()}
          className="shrink-0"
        >
          {!sendingFile && <Upload className="h-3 w-3" />}
          <span>选择文件发到手机</span>
        </Button>
      </div>

      {/* Recent Scoped Inbox / Remote Download Strip */}
      {visibleInbox.length > 0 ? (
        <div data-testid="widget-phone-inbox-strip" className="flex flex-col gap-0.5">
          {visibleInbox.map((item) => {
            const isScoped = item.scope !== 'clipboard';
            const isUrl = item.kind === 'url';
            const isTotp = item.kind === 'totp';
            return (
              <div
                key={item.id}
                data-testid={`widget-inbox-item-${item.id}`}
                data-inbox-scope={isScoped ? 'scoped' : 'clipboard'}
                className="flex items-center justify-between gap-2 rounded-[7px] border border-hairline bg-subtle/50 px-2.5 py-0.5"
              >
                <div className="flex items-center gap-1.5 min-w-0 flex-1">
                  {isUrl ? (
                    <Link2 className="h-3.5 w-3.5 text-accent shrink-0" />
                  ) : isTotp ? (
                    <ShieldCheck className="h-3.5 w-3.5 text-warning shrink-0" />
                  ) : (
                    <FileText className="h-3.5 w-3.5 text-ink-secondary shrink-0" />
                  )}
                  <span className="truncate text-[11.5px] font-medium text-ink">
                    {item.title || (isTotp ? '安全验证码' : item.content)}
                  </span>
                  {isScoped ? (
                    <Badge
                      variant="warning"
                      data-testid={`widget-inbox-scoped-badge-${item.id}`}
                      className="text-[10px] py-0 shrink-0"
                    >
                      定向防串号
                    </Badge>
                  ) : (
                    <Badge variant="default" className="text-[10px] py-0 shrink-0">
                      剪贴板雷达
                    </Badge>
                  )}
                </div>
                <div className="flex items-center gap-1 shrink-0">
                  {isUrl && (
                    <Button
                      size="xs"
                      variant="soft"
                      data-testid={`widget-inbox-open-${item.id}`}
                      onClick={() => void handleOpenInboxUrl(item)}
                    >
                      <ExternalLink className="h-3 w-3" />
                      <span>环境打开</span>
                    </Button>
                  )}
                  {!isScoped && !isTotp && (
                    <Button
                      size="xs"
                      variant="outline"
                      data-testid={`widget-inbox-copy-${item.id}`}
                      onClick={() => void handleCopyClipboardItem(item)}
                    >
                      <Copy className="h-3 w-3" />
                      <span>复制</span>
                    </Button>
                  )}
                  <button
                    type="button"
                    aria-label="清除收件箱条目"
                    data-testid={`widget-inbox-dismiss-${item.id}`}
                    onClick={() => void dismissInboxItem(item.id)}
                    className="inline-flex h-5 w-5 items-center justify-center rounded text-ink-muted hover:bg-hover hover:text-ink cursor-pointer"
                  >
                    <X className="h-3 w-3" />
                  </button>
                </div>
              </div>
            );
          })}
        </div>
      ) : recentRemoteTransfers.length > 0 ? (
        <div className="flex items-center justify-between gap-2 rounded-[7px] border border-hairline bg-subtle/40 px-2.5 py-1.5 text-[11px]">
          <div className="flex items-center gap-1.5 min-w-0">
            <Badge variant="success" className="text-[10px] py-0 shrink-0">
              {recentRemoteTransfers[0].quality === '隔空快传' ? '隔空快传' : '手机代下'}
            </Badge>
            <span className="truncate text-ink font-medium">
              {recentRemoteTransfers[0].title || recentRemoteTransfers[0].fileName}
            </span>
          </div>
          <button
            type="button"
            onClick={() => setWorkbenchView('transfers')}
            className="text-accent hover:underline shrink-0 cursor-pointer font-medium"
          >
            查看队列 →
          </button>
        </div>
      ) : (
        <div className="flex items-center justify-between gap-2 text-[11px] text-ink-muted px-0.5">
          <span className="truncate">定向收件箱空闲 · 手机投送即时送达</span>
          <button
            type="button"
            onClick={goPhoneSync}
            className="text-accent hover:underline shrink-0 cursor-pointer font-medium"
          >
            收件箱 →
          </button>
        </div>
      )}
      <div className="flex items-center justify-between border-t border-hairline pt-1">
        <Button variant="ghost" size="xs" data-testid="phone-scrcpy" onClick={() => jump('companions')}>
          <Smartphone size={13} />scrcpy 投屏
        </Button>
        <Button variant="ghost" size="xs" data-testid="phone-cloud" onClick={() => jump('cloud')}>
          <Upload size={13} />云同步
        </Button>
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
    case 'ai-quota': return <QuotaWidget/>;
    case 'phone-link':
      return <PhoneLinkWidget widget={widget} />;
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
