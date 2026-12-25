import React, { useEffect, useMemo, useState } from 'react';
import {
  ArrowLeft,
  CheckCircle2,
  Download,
  Film,
  FolderOpen,
  Headphones,
  Loader2,
  RefreshCw,
  ShieldCheck,
  Sparkles,
  Subtitles,
  X,
} from 'lucide-react';
import { api, isTauriRuntime } from '../api/client';
import type { ParsedMediaInfo } from '../api/types';
import { cn } from '../lib/cn';
import { useAppStore } from '../store/useAppStore';
import { useWorkbenchStore } from '../store/useWorkbenchStore';
import { formatProfileCode } from '../theme/tokens';
import { formatBytes, formatDisplayPath, formatDuration } from '../utils/pathDisplay';
import { TransferQueuePanel } from '../components/workbench/TransferQueuePanel';
import { Badge, Button, Input, Select, Tooltip, toast } from '../components/ui';

const QUICK_FORMAT_PRESETS = [
  { id: 'best', label: '最佳画质 MP4', desc: '自动合并最高分辨率视频与无损音轨' },
  { id: '1080p', label: '1080P 高清', desc: '体积与清晰度均衡' },
  { id: '720p', label: '720P 流畅', desc: '快速下载、节省空间' },
  { id: 'audio_mp3', label: '仅音频 MP3', desc: '播客/演讲/音乐提取' },
  { id: 'best_sub', label: '最佳画质 + 字幕', desc: '自动拉取中英文字幕并内嵌' },
];

export const VideoDownloaderView: React.FC = () => {
  const overview = useWorkbenchStore((s) => s.overview);
  const toolProgress = useWorkbenchStore((s) => s.toolProgress);
  const loadOverview = useWorkbenchStore((s) => s.loadOverview);
  const refreshMediaEngine = useWorkbenchStore((s) => s.refreshMediaEngine);
  const setDownloadDir = useWorkbenchStore((s) => s.setDownloadDir);
  const startMediaDownload = useWorkbenchStore((s) => s.startMediaDownload);

  const profiles = useAppStore((s) => s.bootstrap?.profiles ?? []);
  const setWorkbenchView = useAppStore((s) => s.setWorkbenchView);

  const [url, setUrl] = useState('');
  const [profileId, setProfileId] = useState('0');
  const [parsing, setParsing] = useState(false);
  const [parsed, setParsed] = useState<ParsedMediaInfo | null>(null);
  const [selectedFormat, setSelectedFormat] = useState('best');
  const [installing, setInstalling] = useState(false);
  const [refreshing, setRefreshing] = useState(false);

  useEffect(() => {
    if (!overview) {
      void loadOverview();
    }
  }, [loadOverview, overview]);

  const engine = overview?.mediaEngine;
  const activeProfiles = useMemo(
    () => profiles.filter((p) => p.trashed === 0 && !p.archived),
    [profiles]
  );

  const profileOptions = useMemo(
    () => [
      { value: '0', label: '本机直连（自动跟随 Windows 系统代理）' },
      ...activeProfiles.map((p) => ({
        value: String(p.id),
        label: `${formatProfileCode(p.id)} · ${p.config.name}${p.proxyDisplay ? ` · ${p.proxyDisplay}` : ' · 直连'}`,
      })),
    ],
    [activeProfiles]
  );

  const handleRefreshEngine = async () => {
    setRefreshing(true);
    try {
      await refreshMediaEngine();
      toast.success('已刷新本地解析引擎状态');
    } finally {
      setRefreshing(false);
    }
  };

  const handleInstallYtDlp = async () => {
    setInstalling(true);
    try {
      const st = await api.installOrUpdateYtDlp();
      await refreshMediaEngine();
      toast.success(`yt-dlp 已就绪${st?.version ? ` (${st.version})` : ''}`);
    } catch (e) {
      toast.error(String(e));
    } finally {
      setInstalling(false);
    }
  };

  const handleCancelInstall = async () => {
    await api.cancelYtDlpInstall();
    toast.info('正在取消 yt-dlp 安装...');
  };

  const handleChooseDownloadDir = async () => {
    if (!isTauriRuntime()) return;
    try {
      const { open } = await import('@tauri-apps/plugin-dialog');
      const selected = await open({
        directory: true,
        title: '选择视频与网盘默认下载目录',
      });
      if (typeof selected === 'string' && selected) {
        await setDownloadDir(selected);
        toast.success('已更新下载保存目录');
      }
    } catch (e) {
      toast.error(String(e));
    }
  };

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
      toast.success(`已解析：${info.title}`);
    } catch (e) {
      toast.error(String(e));
    } finally {
      setParsing(false);
    }
  };

  const handleStartDownload = async () => {
    const clean = (parsed?.url || url).trim();
    if (!clean) {
      toast.warning('请输入或先解析媒体链接');
      return;
    }
    const chosenOpt = parsed?.formatOptions.find((f) => f.id === selectedFormat);
    const presetOpt = QUICK_FORMAT_PRESETS.find((p) => p.id === selectedFormat);
    try {
      await startMediaDownload({
        url: clean,
        title: parsed?.title || undefined,
        profileId: Number(profileId) || 0,
        formatId: selectedFormat,
        qualityLabel: chosenOpt?.label || presetOpt?.label,
        subtitles: selectedFormat === 'best_sub',
      });
      toast.success('视频下载任务已加入统一传输队列');
    } catch (e) {
      toast.error(String(e));
    }
  };

  const isInstallingNow = installing || Boolean(toolProgress) || Boolean(engine?.installing);

  return (
    <div
      data-testid="video-downloader-page"
      className="flex flex-1 min-h-0 flex-col overflow-y-auto px-5 py-4"
    >
      <div className="mx-auto flex w-full max-w-[1160px] flex-col gap-3.5 pb-6">
        {/* Top Breadcrumb & Download Dir */}
        <div className="flex flex-wrap items-center justify-between gap-2">
          <div className="flex items-center gap-2.5">
            <Button
              size="xs"
              variant="outline"
              data-testid="video-back-canvas-btn"
              onClick={() => setWorkbenchView('canvas')}
            >
              <ArrowLeft className="h-3.5 w-3.5" />
              <span>返回桌面画布</span>
            </Button>
            <div className="flex items-center gap-2">
              <span className="inline-flex h-7 w-7 items-center justify-center rounded-[8px] bg-accent-soft text-accent border border-accent/20">
                <Film className="h-4 w-4" />
              </span>
              <div>
                <h1 className="m-0 text-[15px] font-semibold text-ink leading-tight">视频下载</h1>
                <div className="text-[11.5px] text-ink-muted">
                  万能链接解析 · yt-dlp / FFmpeg · 复用隔离环境 Cookie 与代理（零明文落盘）
                </div>
              </div>
            </div>
          </div>

          <div className="flex items-center gap-1.5">
            <span className="inline-flex items-center gap-1.5 rounded-[7px] bg-subtle border border-hairline px-2.5 py-1 text-[11.5px] text-ink-secondary">
              <FolderOpen className="h-3.5 w-3.5 text-ink-muted" />
              <span className="max-w-[200px] truncate">
                {formatDisplayPath(overview?.downloadDir)}
              </span>
            </span>
            <Button size="xs" variant="outline" onClick={() => void handleChooseDownloadDir()}>
              更改目录
            </Button>
          </div>
        </div>

        {/* Compact Top Engine Status Bar */}
        <section
          data-testid="video-engine-status-bar"
          className="rounded-[12px] border border-hairline bg-subtle/50 px-4 py-2.5 flex flex-wrap items-center justify-between gap-3"
        >
          <div className="flex items-center gap-2 flex-wrap">
            <span className="text-[12px] font-semibold text-ink-secondary mr-1">本地引擎状态</span>

            <div className="inline-flex items-center gap-1.5 rounded-[7px] bg-canvas border border-hairline px-2.5 py-1 text-[12px]">
              <span
                className={cn(
                  'h-2 w-2 rounded-full',
                  engine?.ytDlp.installed ? 'bg-success' : 'bg-warning'
                )}
              />
              <span className="font-medium text-ink">yt-dlp</span>
              <span className="text-ink-muted tabular-nums">
                {engine?.ytDlp.installed
                  ? engine.ytDlp.version || '已安装'
                  : '未安装'}
              </span>
              {engine?.ytDlp.managed && <Badge variant="accent">托管</Badge>}
            </div>

            <div className="inline-flex items-center gap-1.5 rounded-[7px] bg-canvas border border-hairline px-2.5 py-1 text-[12px]">
              <span
                className={cn(
                  'h-2 w-2 rounded-full',
                  engine?.ffmpeg.installed ? 'bg-success' : 'bg-ink-muted/50'
                )}
              />
              <span className="font-medium text-ink">FFmpeg</span>
              <span className="text-ink-muted tabular-nums">
                {engine?.ffmpeg.installed
                  ? engine.ffmpeg.version || '已就绪'
                  : '未检测到（高清音视频合并可选）'}
              </span>
            </div>

            <div className="inline-flex items-center gap-1.5 rounded-[7px] bg-canvas border border-hairline px-2.5 py-1 text-[12px]">
              <span
                className={cn(
                  'h-2 w-2 rounded-full',
                  engine?.node.installed ? 'bg-success' : 'bg-ink-muted/50'
                )}
              />
              <span className="font-medium text-ink">Node.js</span>
              <span className="text-ink-muted tabular-nums">
                {engine?.node.installed ? engine.node.version || '已就绪' : '未检测到'}
              </span>
            </div>
          </div>

          <div className="flex items-center gap-1.5">
            {isInstallingNow && toolProgress && (
              <div className="flex items-center gap-2 rounded-[7px] bg-canvas border border-accent/30 px-2.5 py-1 text-[11.5px] text-accent tabular-nums">
                <Loader2 className="h-3.5 w-3.5 animate-spin" />
                <span>
                  {toolProgress.stage} {toolProgress.percent.toFixed(0)}%
                </span>
                <button
                  type="button"
                  onClick={() => void handleCancelInstall()}
                  className="ml-1 inline-flex items-center text-danger hover:underline cursor-pointer"
                >
                  <X className="h-3 w-3" />
                  取消
                </button>
              </div>
            )}

            <Tooltip content="重新检测本地 yt-dlp / FFmpeg / Node.js">
              <Button
                size="icon-sm"
                variant="outline"
                aria-label="刷新引擎状态"
                loading={refreshing}
                onClick={() => void handleRefreshEngine()}
              >
                {!refreshing && <RefreshCw className="h-3.5 w-3.5" />}
              </Button>
            </Tooltip>

            <Button
              size="sm"
              variant="outline"
              className={
                !engine?.ytDlp.installed
                  ? 'border-warning/35 bg-warning-soft/75 text-warning hover:bg-warning-soft hover:border-warning/50'
                  : undefined
              }
              loading={isInstallingNow}
              data-testid="video-install-ytdlp-btn"
              onClick={() => void handleInstallYtDlp()}
            >
              <Download className="h-3.5 w-3.5" />
              <span>{engine?.ytDlp.installed ? '更新 yt-dlp' : '一键安装 yt-dlp'}</span>
            </Button>
          </div>
        </section>

        {/* Main URL Input & Profile Context Card */}
        <section className="rounded-[12px] border border-hairline bg-canvas p-4 flex flex-col gap-3">
          <div className="flex items-center gap-2">
            <Input
              size="lg"
              clearable
              containerClassName="flex-1"
              data-testid="video-url-input"
              placeholder="粘贴任意主流平台视频 / 播客 / 直播回放链接（YouTube、Bilibili、X、TikTok、抖音、小红书等）..."
              value={url}
              onChange={(e) => setUrl(e.target.value)}
              onKeyDown={(e) => {
                if (e.key === 'Enter') void handleParse();
              }}
            />
            <Button
              size="lg"
              variant="soft"
              loading={parsing}
              data-testid="video-parse-btn"
              onClick={() => void handleParse()}
            >
              <Sparkles className="h-4 w-4" />
              <span>解析链接</span>
            </Button>
          </div>

          <div className="flex flex-wrap items-center justify-between gap-3 pt-1">
            <div className="flex items-center gap-2 flex-wrap flex-1 min-w-[260px]">
              <span className="inline-flex items-center gap-1.5 text-[12px] font-medium text-ink-secondary whitespace-nowrap">
                <ShieldCheck className="h-3.5 w-3.5 text-success" />
                <span>复用环境登录态与代理</span>
              </span>
              <Select
                size="sm"
                aria-label="复用环境登录态与代理"
                data-testid="video-profile-select"
                className="w-[340px] max-w-full"
                value={profileId}
                onValueChange={(v) => setProfileId(v || '0')}
                options={profileOptions}
              />
            </div>
            <div className="text-[11.5px] text-ink-muted">
              Cookie 仅通过临时内存桥传递，任务结束或异常退出即覆零销毁
            </div>
          </div>
        </section>

        {/* Parsed Media Preview & Format Selector */}
        <section
          data-testid="video-format-panel"
          className="rounded-[12px] border border-hairline bg-canvas p-4 flex flex-col gap-3.5"
        >
          {parsed ? (
            <div className="flex flex-col md:flex-row gap-4">
              {/* Thumbnail */}
              <div className="relative h-[132px] w-full md:w-[234px] shrink-0 overflow-hidden rounded-[10px] border border-hairline bg-subtle flex items-center justify-center">
                {parsed.thumbnail ? (
                  <img
                    src={parsed.thumbnail}
                    alt={parsed.title}
                    className="h-full w-full object-cover"
                  />
                ) : (
                  <div className="flex flex-col items-center gap-1.5 text-ink-muted">
                    <Film className="h-7 w-7 text-accent/70" />
                    <span className="text-[11px]">{parsed.extractor}</span>
                  </div>
                )}
                {parsed.durationSecs ? (
                  <span className="absolute bottom-2 right-2 rounded-[5px] bg-black/75 px-1.5 py-0.5 text-[11px] font-mono text-white tabular-nums">
                    {formatDuration(parsed.durationSecs)}
                  </span>
                ) : null}
              </div>

              <div className="flex flex-1 min-w-0 flex-col justify-between gap-2.5">
                <div>
                  <div className="flex items-center gap-2 flex-wrap">
                    <Badge variant="accent">{parsed.extractor}</Badge>
                    {parsed.uploader && (
                      <span className="text-[12px] text-ink-secondary">{parsed.uploader}</span>
                    )}
                    {parsed.hasSubtitles && (
                      <Badge variant="success">
                        <Subtitles className="h-3 w-3" />
                        <span>含字幕 ({parsed.subtitleLangs.slice(0, 3).join(', ')})</span>
                      </Badge>
                    )}
                  </div>
                  <h2 className="m-0 mt-1.5 text-[15px] font-semibold text-ink leading-snug line-clamp-2">
                    {parsed.title}
                  </h2>
                </div>

                {/* Format Options Grid */}
                <div className="grid grid-cols-2 lg:grid-cols-5 gap-2">
                  {parsed.formatOptions.map((opt) => {
                    const active = selectedFormat === opt.id;
                    return (
                      <button
                        key={opt.id}
                        type="button"
                        data-testid={`video-format-opt-${opt.id}`}
                        onClick={() => setSelectedFormat(opt.id)}
                        className={cn(
                          'flex flex-col gap-0.5 rounded-[9px] border px-2.5 py-2 text-left transition-colors cursor-pointer',
                          active
                            ? 'border-accent bg-accent-soft/75 text-ink'
                            : 'border-hairline bg-subtle/50 text-ink-secondary hover:border-strong hover:bg-subtle'
                        )}
                      >
                        <div className="flex items-center justify-between gap-1">
                          <span className="text-[12px] font-semibold text-ink truncate">
                            {opt.resolution}
                          </span>
                          {opt.audioOnly ? (
                            <Headphones className="h-3 w-3 text-accent shrink-0" />
                          ) : opt.withSubtitles ? (
                            <Subtitles className="h-3 w-3 text-success shrink-0" />
                          ) : active ? (
                            <CheckCircle2 className="h-3 w-3 text-accent shrink-0" />
                          ) : null}
                        </div>
                        <span className="text-[10.5px] text-ink-muted truncate">
                          {opt.ext.toUpperCase()}
                          {opt.filesizeBytes ? ` · ${formatBytes(opt.filesizeBytes)}` : ''}
                        </span>
                      </button>
                    );
                  })}
                </div>
              </div>
            </div>
          ) : (
            <div className="flex flex-col gap-3">
              <div className="flex items-center justify-between gap-2">
                <span className="text-[13px] font-semibold text-ink">下载画质与输出规格预设</span>
                <span className="text-[11.5px] text-ink-muted">
                  可先「解析链接」预览标题/分辨率，也可直接选择规格一键下载
                </span>
              </div>
              <div className="grid grid-cols-2 sm:grid-cols-3 lg:grid-cols-5 gap-2">
                {QUICK_FORMAT_PRESETS.map((preset) => {
                  const active = selectedFormat === preset.id;
                  return (
                    <button
                      key={preset.id}
                      type="button"
                      data-testid={`video-preset-${preset.id}`}
                      onClick={() => setSelectedFormat(preset.id)}
                      className={cn(
                        'flex flex-col gap-1 rounded-[9px] border px-3 py-2.5 text-left transition-colors cursor-pointer',
                        active
                          ? 'border-accent bg-accent-soft/75'
                          : 'border-hairline bg-subtle/50 hover:border-strong hover:bg-subtle'
                      )}
                    >
                      <span className="text-[12.5px] font-semibold text-ink">{preset.label}</span>
                      <span className="text-[11px] text-ink-muted leading-snug">{preset.desc}</span>
                    </button>
                  );
                })}
              </div>
            </div>
          )}

          <div className="flex items-center justify-between gap-3 border-t border-hairline pt-3">
            <div className="text-[12px] text-ink-muted">
              将使用当前选定规格{' '}
              <span className="font-medium text-ink">
                {parsed?.formatOptions.find((f) => f.id === selectedFormat)?.label ||
                  QUICK_FORMAT_PRESETS.find((p) => p.id === selectedFormat)?.label}
              </span>{' '}
              保存至 <span className="font-mono text-ink-secondary">{formatDisplayPath(overview?.downloadDir)}</span>
            </div>
            <Button
              variant="primary"
              data-testid="video-start-download-btn"
              onClick={() => void handleStartDownload()}
            >
              <Download className="h-4 w-4" />
              <span>开始下载</span>
            </Button>
          </div>
        </section>

        {/* Embedded Unified Transfer Queue */}
        <TransferQueuePanel defaultFilter="video" />
      </div>
    </div>
  );
};
