import { useState } from 'react';
import { Link2, Send, Smartphone } from 'lucide-react';
import { api } from '../../api/client';
import type { TrustedPeer } from '../../api/types';
import { cn } from '../../lib/cn';
import { useAppStore } from '../../store/useAppStore';
import { useSyncUpdaterStore } from '../../store/useSyncUpdaterStore';
import { Badge, Button, Input, Popover, Switch, toast } from '../ui';
import type { DrawerProps } from './types';

const EMPTY_PEERS: TrustedPeer[] = [];

export function PhoneSync({ profile }: Pick<DrawerProps, 'profile'>) {
  const setInspectorProfileId = useAppStore((s) => s.setInspectorProfileId);
  const setPage = useAppStore((s) => s.setPage);
  const refreshState = useAppStore((s) => s.refreshState);
  const [syncBusy, setSyncBusy] = useState(false);
  const [sendLinkOpen, setSendLinkOpen] = useState(false);
  const [sendLinkText, setSendLinkText] = useState('');
  const [sendingLink, setSendingLink] = useState(false);
  const trustedPeers = useSyncUpdaterStore((s) => s.syncStatus?.trustedPeers ?? EMPTY_PEERS);

  const handleTogglePhoneSync = async (enabled: boolean) => {
    setSyncBusy(true);
    try {
      await api.syncSetProfileEnabled(profile.id, enabled);
      await Promise.all([refreshState(), useSyncUpdaterStore.getState().refreshSyncStatus()]);
      toast.success(enabled ? '已开启同步到手机「电脑互通」' : '已关闭手机互通同步');
    } catch (e) {
      toast.error(String(e));
    } finally {
      setSyncBusy(false);
    }
  };

  const handleHandoffToPhone = async () => {
    const peer = useSyncUpdaterStore.getState().syncStatus?.trustedPeers[0];
    if (!peer) {
      setInspectorProfileId(null);
      setPage('phone-sync');
      toast.info('请先在「手机互联」扫码配对手机端 PocketChat');
      return;
    }
    setSyncBusy(true);
    try {
      await api.syncPushProfileToPeer(profile.id, peer.nodeId, true);
      await Promise.all([refreshState(), useSyncUpdaterStore.getState().refreshSyncStatus()]);
      toast.success(`已将「${profile.config.name}」安全接力至手机「${peer.name}」`);
    } catch (e) {
      toast.error(`接力到手机失败：${String(e)}`);
    } finally {
      setSyncBusy(false);
    }
  };

  const handleSendScopedLinkToPhone = async () => {
    const peer = trustedPeers[0];
    const clean = sendLinkText.trim();
    if (!peer || !clean) return;
    const kind = /^https?:\/\//i.test(clean) ? 'url' : 'text';
    setSendingLink(true);
    try {
      await useSyncUpdaterStore
        .getState()
        .sendInboxToPeer(
          peer.nodeId,
          profile.syncUuid,
          kind,
          clean,
          `来自「${profile.config.name}」的定向投送`
        );
      setSendLinkText('');
      setSendLinkOpen(false);
      toast.success(`已定向发送至手机「${profile.config.name}」隔离收件箱`);
    } catch (e) {
      toast.error(`发送失败：${String(e)}`);
    } finally {
      setSendingLink(false);
    }
  };

  return (
    <div
      data-testid="drawer-phone-sync-bar"
      className="rounded-[10px] bg-canvas border border-hairline px-3 py-2.5 flex flex-wrap items-center justify-between gap-2"
    >
      <div className="flex items-center gap-2 min-w-0">
        <Smartphone
          className={cn(
            'h-4 w-4 shrink-0',
            profile.syncToPhone ? 'text-accent' : 'text-ink-muted'
          )}
        />
        <div className="min-w-0">
          <div className="flex items-center gap-1.5 text-[12.5px] font-medium text-ink">
            <span>同步到手机「电脑互通」</span>
            {profile.syncToPhone && (
              <Badge variant="accent" className="text-[10px] py-0 tabular-nums">
                Rev {profile.syncRevision || 1}
              </Badge>
            )}
          </div>
          <div className="text-[11px] text-ink-muted">
            桌面 46 项指纹保持原样，仅双向同步 Cookie、2FA 与代理隧道
          </div>
        </div>
      </div>
      <div className="flex items-center gap-2 shrink-0 flex-wrap">
        {profile.syncToPhone && trustedPeers.length > 0 && (
          <Popover
            open={sendLinkOpen}
            onOpenChange={setSendLinkOpen}
            align="end"
            trigger={
              <Button size="xs" variant="soft" data-testid="drawer-send-link-to-phone-btn">
                <Link2 className="h-3 w-3" />
                <span>发链接到手机该环境</span>
              </Button>
            }
            content={
              <div className="w-[292px] flex flex-col gap-2">
                <div className="text-[12.5px] font-semibold text-ink">
                  定向发送至手机「{profile.config.name}」
                </div>
                <div className="text-[11px] text-ink-muted leading-snug">
                  直达手机端该环境的独立收件箱，不写入手机系统剪贴板。
                </div>
                <Input
                  size="sm"
                  data-testid="drawer-send-link-input"
                  placeholder="粘贴 https:// 链接或短文本..."
                  value={sendLinkText}
                  onChange={(e) => setSendLinkText(e.target.value)}
                  onKeyDown={(e) => {
                    if (e.key === 'Enter') void handleSendScopedLinkToPhone();
                  }}
                />
                <div className="flex justify-end gap-1.5 pt-0.5">
                  <Button size="xs" variant="outline" onClick={() => setSendLinkOpen(false)}>
                    取消
                  </Button>
                  <Button
                    size="xs"
                    variant="soft"
                    loading={sendingLink}
                    disabled={!sendLinkText.trim()}
                    data-testid="drawer-send-link-submit"
                    onClick={() => void handleSendScopedLinkToPhone()}
                  >
                    发送
                  </Button>
                </div>
              </div>
            }
          />
        )}
        <Button
          size="xs"
          variant="outline"
          loading={syncBusy}
          onClick={() => void handleHandoffToPhone()}
        >
          <Send className="h-3 w-3" />
          <span>接力到手机</span>
        </Button>
        <Switch
          size="sm"
          aria-label="同步到手机电脑互通"
          checked={Boolean(profile.syncToPhone)}
          disabled={syncBusy}
          onCheckedChange={(v) => void handleTogglePhoneSync(v)}
        />
      </div>
    </div>
  );
}
