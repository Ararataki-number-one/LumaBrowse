import { inboxTarget } from '../../inboxTarget';
import { useRequests } from '../../../runtime/useRequests';
import { reportError } from '../../../runtime/actions';
import React, { useEffect, useMemo, useState } from 'react';
import {
  Copy,
  ExternalLink,
  FileText,
  Link2,
  RefreshCw,
  ShieldCheck,
  Smartphone,
  Upload,
  X,
} from 'lucide-react';
import { api, isTauriRuntime } from '../../../api/client';
import type { InboxItem, ProfileView, TransferRecord } from '../../../api/types';
import { cn } from '../../../lib/cn';
import { useAppStore } from '../../../store/useAppStore';
import { useSyncUpdaterStore } from '../../../store/useSyncUpdaterStore';
import { useWorkbenchStore } from '../../../store/useWorkbenchStore';
import type { CanvasWidgetItem } from '../../../types/workbenchCanvas';
import { Badge, Button, Select, toast } from '../../ui';
import { getTransferCategory } from '../TransferQueuePanel';

function formatShortPeerLabel(name: string): string {
  const cleaned = (name || '')
    .replace(/^(PocketChat|LumaBrowse)\s*[·•-]\s*/i, '')
    .trim();
  return cleaned || name || '已配对手机';
}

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
  const picker = useRequests(primaryPeer?.nodeId, targetScope, profiles);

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
    if (!scopeOptions.some((option) => option.value === targetScope)) {
      toast.warning('目标环境已更改，请重新选择');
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
      const current = picker.begin();
      const { open } = await import('@tauri-apps/plugin-dialog');
      if (!current()) return;
      const selected = await open({
        title: '选择要隔空发送到手机的文件',
        multiple: false,
      });
      if (!current() || !selected || Array.isArray(selected)) return;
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
    const matchedProfile = inboxTarget(item, profiles);
    if (matchedProfile === undefined) {
      toast.warning('原定向环境已不可用，未打开该链接');
      return;
    }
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
                    onClick={() => void dismissInboxItem(item.id).catch(reportError)}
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
