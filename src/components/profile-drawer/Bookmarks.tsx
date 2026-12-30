import { useRequests } from '../../runtime/useRequests';
import { guardAction } from '../../runtime/actions';
import { useCallback, useEffect, useState } from 'react';
import { Bookmark, ExternalLink, Plus, Trash2 } from 'lucide-react';
import { api } from '../../api/client';
import type { BookmarkItem } from '../../api/types';
import { useAppStore } from '../../store/useAppStore';
import { LumaEmptyState } from '../LumaEmptyState';
import { Button, Input, Tooltip, toast } from '../ui';
import type { DrawerProps } from './types';

export function Bookmarks({ profile, runningSession }: DrawerProps) {
  const inspectorProfileId = profile.id;
  const refreshState = useAppStore((s) => s.refreshState);
  const [bookmarks, setBookmarks] = useState<BookmarkItem[]>([]);
  const [bmLoading, setBmLoading] = useState(true);
  const [loadFailed, setLoadFailed] = useState(false);
  const reads = useRequests(inspectorProfileId);
  const [bmTitle, setBmTitle] = useState('');
  const [bmUrl, setBmUrl] = useState('');
  const [bmSaving, setBmSaving] = useState(false);
  const loadBookmarks = useCallback(async () => {
    if (!inspectorProfileId) return;
    const current = reads.begin();
    setBmLoading(true);
    try {
      const list = await api.listProfileBookmarks(inspectorProfileId);
      if (!current()) return;
      setBookmarks(list || []);
      setLoadFailed(false);
    } catch (e) {
      if (!current()) return;
      setLoadFailed(true);
      toast.error(String(e));
    } finally {
      if (current()) setBmLoading(false);
    }
  }, [inspectorProfileId, reads]);

  useEffect(() => {
    void loadBookmarks();
  }, [loadBookmarks]);

  const handleAddBookmark = async () => {
    if (bmLoading || bmSaving || loadFailed) return;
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
      setBmTitle((value) => value === bmTitle ? '' : value);
      setBmUrl((value) => value === bmUrl ? '' : value);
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

  return (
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
          disabled={bmLoading || loadFailed}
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
      ) : loadFailed ? (
        <Button size="sm" onClick={() => void loadBookmarks()}>重新读取书签</Button>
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
                      onClick={guardAction(async () => {
                        await api.createProfileTab(profile.id, bm.url);
                        toast.success(`已在窗口中打开「${bm.title}」`);
                      })}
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
  );
}
