import { useRequests } from '../runtime/useRequests';
import React, { useMemo, useState } from 'react';
import { Bookmark } from 'lucide-react';
import { api } from '../api/client';
import type { BookmarkItem } from '../api/types';
import { Badge, Button, Dialog, Textarea, toast } from './ui';

interface BulkBookmarksModalProps {
  open: boolean;
  profileIds: number[];
  onClose: () => void;
  onSuccess: () => Promise<void>;
}

const BOOKMARK_PRESETS: BookmarkItem[] = [
  { title: 'Amazon Seller Central', url: 'https://sellercentral.amazon.com/' },
  { title: 'TikTok Ads Manager', url: 'https://ads.tiktok.com/' },
  { title: 'BrowserScan 指纹体检', url: 'https://www.browserscan.net/' },
];

export const BulkBookmarksModal: React.FC<BulkBookmarksModalProps> = ({
  open,
  profileIds,
  onClose,
  onSuccess,
}) => {
  const [rawText, setRawText] = useState('');
  const writes = useRequests();
  const [busy, setBusy] = useState(false);

  const parsedItems = useMemo(() => {
    const lines = rawText
      .split(/\r?\n/)
      .map((l) => l.trim())
      .filter(Boolean);
    const items: BookmarkItem[] = [];
    const seen = new Set<string>();
    for (const line of lines) {
      let title = '';
      let url = '';
      if (line.includes('\t')) {
        const parts = line.split('\t').map((p) => p.trim());
        title = parts[0] || '';
        url = parts[1] || '';
      } else if (line.includes(',') && !/^https?:\/\//i.test(line)) {
        const idx = line.indexOf(',');
        title = line.slice(0, idx).trim();
        url = line.slice(idx + 1).trim();
      } else {
        url = line;
      }
      if (!/^https?:\/\//i.test(url)) continue;
      if (!seen.has(url)) {
        seen.add(url);
        items.push({ title: title || url, url });
      }
    }
    return items;
  }, [rawText]);

  const handleSubmit = async () => {
    if (profileIds.length === 0 || parsedItems.length === 0) {
      toast.warning('请输入至少一条以 http:// 或 https:// 开头的有效书签');
      return;
    }
    if (busy) return;
    const current = writes.begin();
    setBusy(true);
    try {
      const updated = await api.batchApplyBookmarks(profileIds, parsedItems);
      await onSuccess();
      toast.success(`已向 ${updated} 个窗口无损下发 ${parsedItems.length} 条书签`);
      setRawText('');
      if (current()) onClose();
    } catch (e) {
      toast.error(String(e));
    } finally {
      setBusy(false);
    }
  };

  return (
    <Dialog
      open={open}
      onOpenChange={(next) => {
        if (!next) onClose();
      }}
      width={560}
      data-testid="bulk-bookmarks-modal"
      title={
        <span className="inline-flex items-center gap-2">
          <Bookmark className="h-4 w-4 text-accent" />
          <span>向已选 {profileIds.length} 个窗口批量下发书签</span>
        </span>
      }
      footer={
        <>
          <Button variant="outline" onClick={onClose}>
            取消
          </Button>
          <Button
            variant="primary"
            data-testid="bulk-bookmarks-submit-btn"
            loading={busy}
            disabled={parsedItems.length === 0}
            onClick={() => void handleSubmit()}
          >
            下发书签 ({parsedItems.length} 条)
          </Button>
        </>
      }
    >
      <div className="flex flex-col gap-3">
        <div className="text-[12px] leading-relaxed text-ink-secondary">
          按 URL 自动去重合并至目标窗口书签栏（保留原有书签不覆盖），每行支持{' '}
          <code className="rounded bg-subtle px-1 py-0.5 font-mono text-[11.5px]">标题,URL</code>{' '}
          或纯 <code className="rounded bg-subtle px-1 py-0.5 font-mono text-[11.5px]">URL</code>：
        </div>
        <div className="flex flex-wrap items-center gap-1.5">
          <span className="text-[11.5px] text-ink-muted">快捷添加：</span>
          {BOOKMARK_PRESETS.map((bm) => (
            <button
              key={bm.url}
              type="button"
              onClick={() =>
                setRawText((prev) =>
                  prev.includes(bm.url)
                    ? prev
                    : `${prev ? `${prev.trimEnd()}\n` : ''}${bm.title},${bm.url}`
                )
              }
              className="inline-flex items-center rounded-[6px] bg-subtle border border-hairline px-2 py-0.5 text-[11.5px] text-ink-secondary hover:bg-hover hover:text-ink transition-colors cursor-pointer"
            >
              + {bm.title}
            </button>
          ))}
        </div>
        <Textarea
          rows={6}
          data-testid="bulk-bookmarks-textarea"
          placeholder={
            'Amazon 后台,https://sellercentral.amazon.com/\n物流追踪,https://www.17track.net/'
          }
          value={rawText}
          onChange={(e) => setRawText(e.target.value)}
        />
        <div className="flex items-center justify-between gap-2 rounded-[9px] bg-subtle border border-hairline px-3 py-2 text-[12px] text-ink-secondary">
          <span>启动 Fingerprint-Chromium / Chrome 时将自动无损合并至原生书签栏</span>
          <Badge variant={parsedItems.length > 0 ? 'success' : 'default'} className="tabular-nums">
            识别 {parsedItems.length} 条
          </Badge>
        </div>
      </div>
    </Dialog>
  );
};
