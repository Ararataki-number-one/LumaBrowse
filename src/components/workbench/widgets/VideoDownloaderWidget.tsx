import React, { useMemo, useState } from 'react';
import { Download } from 'lucide-react';
import { api } from '../../../api/client';
import type { ParsedMediaInfo } from '../../../api/types';
import { cn } from '../../../lib/cn';
import { useAppStore } from '../../../store/useAppStore';
import { useWorkbenchStore } from '../../../store/useWorkbenchStore';
import { formatProfileCode } from '../../../theme/tokens';
import type { CanvasWidgetItem } from '../../../types/workbenchCanvas';
import { formatDuration } from '../../../utils/pathDisplay';
import { Badge, Button, Input, Select, toast } from '../../ui';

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
