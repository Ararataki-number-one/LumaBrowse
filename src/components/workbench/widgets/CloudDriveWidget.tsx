import React, { useEffect, useState } from 'react';
import { Copy, Download, ExternalLink } from 'lucide-react';
import { api } from '../../../api/client';
import type { ParsedCloudLink } from '../../../api/types';
import { useWorkbenchStore } from '../../../store/useWorkbenchStore';
import type { CanvasWidgetItem } from '../../../types/workbenchCanvas';
import { Badge, Button, Textarea, toast } from '../../ui';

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
