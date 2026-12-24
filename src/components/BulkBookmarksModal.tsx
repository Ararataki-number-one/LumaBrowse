import React, { useMemo, useState } from 'react';
import { App as AntApp, Button, Input, Modal, Space, Tag } from 'antd';
import { Bookmark } from 'lucide-react';
import { api } from '../api/client';
import type { BookmarkItem } from '../api/types';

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
  const { message } = AntApp.useApp();
  const [rawText, setRawText] = useState('');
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
      message.warning('请输入至少一条以 http:// 或 https:// 开头的有效书签');
      return;
    }
    setBusy(true);
    try {
      const updated = await api.batchApplyBookmarks(profileIds, parsedItems);
      await onSuccess();
      message.success(`已向 ${updated} 个窗口无损下发 ${parsedItems.length} 条书签`);
      setRawText('');
      onClose();
    } catch (e) {
      message.error(String(e));
    } finally {
      setBusy(false);
    }
  };

  return (
    <Modal
      open={open}
      transitionName=""
      width={560}
      onCancel={onClose}
      title={
        <span style={{ display: 'inline-flex', alignItems: 'center', gap: 8 }}>
          <Bookmark size={16} color="var(--luma-accent)" />
          <span>向已选 {profileIds.length} 个窗口批量下发书签</span>
        </span>
      }
      footer={
        <Space>
          <Button onClick={onClose}>取消</Button>
          <Button
            type="primary"
            data-testid="bulk-bookmarks-submit-btn"
            loading={busy}
            disabled={parsedItems.length === 0}
            onClick={() => void handleSubmit()}
          >
            下发书签 ({parsedItems.length} 条)
          </Button>
        </Space>
      }
    >
      <div
        data-testid="bulk-bookmarks-modal"
        style={{ display: 'flex', flexDirection: 'column', gap: 10, paddingTop: 4 }}
      >
        <div style={{ fontSize: 12, color: 'var(--luma-text-secondary)', lineHeight: 1.55 }}>
          按 URL 自动去重合并至目标窗口书签栏（保留原有书签不覆盖），每行支持 <code>标题,URL</code> 或纯 <code>URL</code>：
        </div>
        <div style={{ display: 'flex', alignItems: 'center', gap: 6, flexWrap: 'wrap' }}>
          <span style={{ fontSize: 11.5, color: 'var(--luma-text-muted)' }}>快捷添加：</span>
          {BOOKMARK_PRESETS.map((bm) => (
            <button
              key={bm.url}
              type="button"
              className="luma-preset-pill"
              onClick={() =>
                setRawText((prev) =>
                  prev.includes(bm.url)
                    ? prev
                    : `${prev ? `${prev.trimEnd()}\n` : ''}${bm.title},${bm.url}`
                )
              }
            >
              + {bm.title}
            </button>
          ))}
        </div>
        <Input.TextArea
          rows={6}
          data-testid="bulk-bookmarks-textarea"
          placeholder={
            'Amazon 后台,https://sellercentral.amazon.com/\n物流追踪,https://www.17track.net/'
          }
          value={rawText}
          onChange={(e) => setRawText(e.target.value)}
        />
        <div className="luma-subtle-box" style={{ padding: '7px 10px', fontSize: 12, display: 'flex', justifyContent: 'space-between', alignItems: 'center' }}>
          <span>启动 Fingerprint-Chromium / Chrome 时将自动无损合并至原生书签栏</span>
          <Tag color={parsedItems.length > 0 ? 'green' : 'default'} className="tabular-nums" style={{ margin: 0 }}>
            识别 {parsedItems.length} 条
          </Tag>
        </div>
      </div>
    </Modal>
  );
};
