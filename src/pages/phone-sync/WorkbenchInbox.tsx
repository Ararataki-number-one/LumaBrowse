import { inboxTarget } from '../../components/inboxTarget';
import { reportError } from '../../runtime/actions';
import { useMemo, useState } from 'react';
import { Copy, ExternalLink, FileText, Inbox, Link2, RefreshCw, Send, ShieldCheck, X } from 'lucide-react';
import { api, isTauriRuntime } from '../../api/client';
import type { InboxItem, ProfileView, TrustedPeer } from '../../api/types';
import { Badge, Button, Input, Select, toast } from '../../components/ui';
import { cn } from '../../lib/cn';
import { useSyncUpdaterStore } from '../../store/useSyncUpdaterStore';

interface WorkbenchInboxProps {
  primaryPeer: TrustedPeer | null;
  activeProfiles: ProfileView[];
  syncedProfiles: ProfileView[];
}

export function WorkbenchInbox({ primaryPeer, activeProfiles, syncedProfiles }: WorkbenchInboxProps) {
  const inboxItems = useSyncUpdaterStore((s) => s.inboxItems);
  const syncingWorkbench = useSyncUpdaterStore((s) => s.syncingWorkbench);
  const dismissInboxItem = useSyncUpdaterStore((s) => s.dismissInboxItem);
  const sendInboxToPeer = useSyncUpdaterStore((s) => s.sendInboxToPeer);
  const syncWorkbenchWithPeer = useSyncUpdaterStore((s) => s.syncWorkbenchWithPeer);
  const [inboxSendScope, setInboxSendScope] = useState('clipboard');
  const [inboxSendContent, setInboxSendContent] = useState('');
  const [inboxSending, setInboxSending] = useState(false);

  const inboxScopeOptions = useMemo(
    () => [
      { value: 'clipboard', label: '剪贴板雷达（通用）' },
      ...syncedProfiles.map((p) => ({
        value: p.syncUuid,
        label: `定向 · ${p.config.name}`,
      })),
    ],
    [syncedProfiles]
  );

  const handleSyncWorkbenchNow = async () => {
    if (!primaryPeer) {
      toast.info('请先扫码配对一台手机设备后再同步工作台');
      return;
    }
    try {
      const res = await syncWorkbenchWithPeer(primaryPeer.nodeId);
      toast.success(
        `已完成 Bento 工作台双向同步（便签 ${res.stats.memosMerged} · 网盘收藏 ${res.stats.bookmarksMerged} · 工具卡 ${res.stats.toolsMerged}）`
      );
    } catch (e) {
      toast.error(`同步工作台失败：${String(e)}`);
    }
  };

  const handleSendInbox = async () => {
    if (inboxSending) return;
    if (!inboxScopeOptions.some((option) => option.value === inboxSendScope)) {
      toast.warning('目标环境已更改，请重新选择');
      return;
    }
    const clean = inboxSendContent.trim();
    if (!clean) {
      toast.warning('请输入要发送到手机的链接或文本');
      return;
    }
    if (!primaryPeer) {
      toast.info('请先配对手机设备后再投送');
      return;
    }
    const kind = /^https?:\/\//i.test(clean) ? 'url' : 'text';
    setInboxSending(true);
    try {
      await sendInboxToPeer(
        primaryPeer.nodeId,
        inboxSendScope,
        kind,
        clean,
        kind === 'url' ? '电脑定向发来的链接' : '电脑发来的文本'
      );
      setInboxSendContent((value) => value === inboxSendContent ? '' : value);
      toast.success(
        inboxSendScope === 'clipboard'
          ? `已投送至「${primaryPeer.name}」剪贴板雷达`
          : `已定向投送至手机对应隔离环境（防串号隔离）`
      );
    } catch (e) {
      toast.error(`投送失败：${String(e)}`);
    } finally {
      setInboxSending(false);
    }
  };

  const handleOpenInboxItem = async (item: InboxItem) => {
    const targetProfileId = inboxTarget(item, activeProfiles);
    if (targetProfileId === undefined) {
      toast.warning('原定向环境已不可用，未打开该链接');
      return;
    }
    try {
      await api.openWorkbenchPluginUrl(item.content, targetProfileId);
      toast.success(
        item.profileName
          ? `已在隔离环境「${item.profileName}」打开链接（未写系统剪贴板）`
          : '已在桌面隔离环境打开链接'
      );
    } catch (e) {
      toast.error(String(e));
    }
  };

  const handleCopyInboxItem = async (item: InboxItem) => {
    if (item.scope !== 'clipboard') return;
    try {
      if (isTauriRuntime()) {
        await api.copyToClipboard(item.content);
      } else if (navigator.clipboard) {
        await navigator.clipboard.writeText(item.content);
      }
      toast.success('已复制到系统剪贴板');
    } catch (e) {
      toast.error(String(e));
    }
  };

  return (
    <section
      data-testid="phone-sync-workbench-card"
      className="rounded-[12px] border border-hairline bg-canvas p-4 flex flex-col gap-3"
    >
      <div className="flex flex-wrap items-center justify-between gap-2">
        <div className="flex items-center gap-2 flex-wrap">
          <Inbox className="h-4 w-4 text-accent shrink-0" />
          <h2 className="m-0 text-[14px] font-semibold text-ink">工作台互通与定向收件箱</h2>
          <Badge variant={inboxItems.length > 0 ? 'accent' : 'default'} className="tabular-nums">
            {inboxItems.length}
          </Badge>
          <span className="text-[11.5px] text-ink-muted">
            内存环形队列 · 防串号定向投送绝不写系统剪贴板
          </span>
        </div>
        <div className="flex items-center gap-1.5 shrink-0">
          {inboxItems.length > 0 && (
            <Button
              size="xs"
              variant="outline"
              data-testid="phone-sync-inbox-clear-btn"
              onClick={() => void dismissInboxItem('*').catch(reportError)}
            >
              清空全部
            </Button>
          )}
          <Button
            size="xs"
            variant="soft"
            loading={syncingWorkbench}
            data-testid="phone-sync-workbench-btn"
            onClick={() => void handleSyncWorkbenchNow()}
          >
            {!syncingWorkbench && <RefreshCw className="h-3 w-3" />}
            <span>同步工作台便签与收藏</span>
          </Button>
        </div>
      </div>

      {/* Quick Inline Send-to-Phone Bar */}
      <div className="flex flex-wrap items-center gap-2 rounded-[9px] border border-hairline bg-subtle/45 p-2">
        <Select
          size="sm"
          aria-label="选择定向投送范围"
          data-testid="phone-inbox-scope-select"
          className="w-[188px] shrink-0"
          value={inboxSendScope}
          onValueChange={(v) => setInboxSendScope(v || 'clipboard')}
          options={inboxScopeOptions}
        />
        <Input
          size="sm"
          clearable
          containerClassName="flex-1 min-w-[220px]"
          data-testid="phone-inbox-content-input"
          placeholder="定向发送链接（https://...）或短文本到手机..."
          value={inboxSendContent}
          onChange={(e) => setInboxSendContent(e.target.value)}
          onKeyDown={(e) => {
            if (e.key === 'Enter') void handleSendInbox();
          }}
        />
        <Button
          size="sm"
          variant="soft"
          loading={inboxSending}
          disabled={!primaryPeer || !inboxSendContent.trim()}
          data-testid="phone-inbox-send-btn"
          onClick={() => void handleSendInbox()}
        >
          {!inboxSending && <Send className="h-3.5 w-3.5" />}
          <span>发送</span>
        </Button>
      </div>

      {/* Received Inbox List */}
      <div data-testid="phone-sync-inbox-list" className="flex flex-col gap-1.5">
        {inboxItems.length === 0 ? (
          <div className="rounded-[9px] border border-dashed border-hairline bg-subtle/35 px-3.5 py-2.5 text-[12px] text-ink-muted">
            暂未收到手机投送内容 — 手机端发来的定向防串号链接与剪贴板雷达将实时送达此处（仅驻留内存，不落盘）。
          </div>
        ) : (
          inboxItems.map((item) => {
            const isScoped = item.scope !== 'clipboard';
            const isUrl = item.kind === 'url';
            const isTotp = item.kind === 'totp';
            return (
              <div
                key={item.id}
                data-testid={`phone-inbox-item-${item.id}`}
                data-inbox-scope={isScoped ? 'scoped' : 'clipboard'}
                className="flex flex-wrap items-center justify-between gap-2.5 rounded-[9px] border border-hairline bg-subtle/50 px-3 py-2"
              >
                <div className="flex items-start gap-2 min-w-0 flex-1">
                  <span
                    className={cn(
                      'mt-0.5 inline-flex h-7 w-7 shrink-0 items-center justify-center rounded-[7px] border',
                      isScoped
                        ? 'bg-warning-soft/75 border-warning/25 text-warning'
                        : 'bg-canvas border-hairline text-accent'
                    )}
                  >
                    {isUrl ? (
                      <Link2 className="h-3.5 w-3.5" />
                    ) : isTotp ? (
                      <ShieldCheck className="h-3.5 w-3.5" />
                    ) : (
                      <FileText className="h-3.5 w-3.5" />
                    )}
                  </span>
                  <div className="min-w-0 flex-1">
                    <div className="flex flex-wrap items-center gap-1.5">
                      <span className="truncate text-[12.5px] font-semibold text-ink">
                        {item.title}
                      </span>
                      {isScoped ? (
                        <Badge variant="warning" className="text-[10.5px]">
                          防串号定向（未写剪贴板）
                        </Badge>
                      ) : (
                        <Badge variant="default" className="text-[10.5px]">
                          剪贴板雷达
                        </Badge>
                      )}
                      {isScoped && item.profileName && (
                        <Badge variant="accent" className="text-[10.5px]">
                          {item.profileName}
                        </Badge>
                      )}
                    </div>
                    <div className="mt-0.5 truncate text-[11.5px] text-ink-muted font-mono">
                      {isTotp ? '••••••（敏感验证码已掩码保护）' : item.content}
                    </div>
                  </div>
                </div>

                <div className="flex items-center gap-1.5 shrink-0">
                  {isUrl && (
                    <Button
                      size="xs"
                      variant="soft"
                      data-testid={`phone-inbox-open-${item.id}`}
                      onClick={() => void handleOpenInboxItem(item)}
                    >
                      <ExternalLink className="h-3 w-3" />
                      <span>{isScoped ? '在对应环境打开' : '打开'}</span>
                    </Button>
                  )}
                  {!isScoped && !isTotp && (
                    <Button
                      size="xs"
                      variant="outline"
                      data-testid={`phone-inbox-copy-${item.id}`}
                      onClick={() => void handleCopyInboxItem(item)}
                    >
                      <Copy className="h-3 w-3" />
                      <span>复制</span>
                    </Button>
                  )}
                  <Button
                    size="xs"
                    variant="ghost"
                    data-testid={`phone-inbox-dismiss-${item.id}`}
                    onClick={() => void dismissInboxItem(item.id).catch(reportError)}
                  >
                    <X className="h-3 w-3" />
                    <span>清除</span>
                  </Button>
                </div>
              </div>
            );
          })
        )}
      </div>
    </section>
  );
}
