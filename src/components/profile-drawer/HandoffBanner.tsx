import { useState } from 'react';
import { Smartphone } from 'lucide-react';
import { api } from '../../api/client';
import { useAppStore } from '../../store/useAppStore';
import { useSyncUpdaterStore } from '../../store/useSyncUpdaterStore';
import { Button, toast } from '../ui';
import type { DrawerProps } from './types';

export function HandoffBanner({ profile, handleOpenOrFocus }: Pick<DrawerProps, 'profile'> & { handleOpenOrFocus: () => Promise<void> }) {
  const refreshState = useAppStore((s) => s.refreshState);
  const [syncBusy, setSyncBusy] = useState(false);
  const handlePullHandoffAndOpen = async () => {
    const peer = useSyncUpdaterStore.getState().syncStatus?.trustedPeers[0];
    setSyncBusy(true);
    try {
      if (peer) {
        await api.syncPullProfileFromPeer(profile.id, peer.nodeId);
        toast.success('已拉取手机最新 Cookie 与标签');
      } else {
        await api.syncDismissHandoffNotice(profile.id);
        toast.warning('当前无在线已配对手机，已清除提醒并准备打开窗口');
      }
      await Promise.all([refreshState(), useSyncUpdaterStore.getState().refreshSyncStatus()]);
      await handleOpenOrFocus();
    } catch (e) {
      toast.error(String(e));
    } finally {
      setSyncBusy(false);
    }
  };

  const handleDismissHandoff = async () => {
    setSyncBusy(true);
    try {
      await api.syncDismissHandoffNotice(profile.id);
      await Promise.all([refreshState(), useSyncUpdaterStore.getState().refreshSyncStatus()]);
      toast.info('已忽略手机接力提醒');
    } catch (e) {
      toast.error(String(e));
    } finally {
      setSyncBusy(false);
    }
  };

  return (
    <div
      data-testid="drawer-phone-handoff-banner"
      className="rounded-[10px] border border-warning/35 bg-warning-soft/75 px-3 py-2.5 flex flex-wrap items-center justify-between gap-2 text-[12px] shrink-0"
    >
      <div className="flex items-center gap-2 min-w-0 flex-1">
        <Smartphone className="h-4 w-4 text-warning shrink-0" />
        <span className="text-ink leading-snug">
          该环境刚在手机端使用，建议先拉取最新 Cookie 与标签后再打开，避免同 Cookie 撞号
        </span>
      </div>
      <div className="flex items-center gap-1.5 shrink-0">
        <Button
          size="xs"
          variant="soft"
          loading={syncBusy}
          onClick={() => void handlePullHandoffAndOpen()}
        >
          立即拉取并打开
        </Button>
        <Button
          size="xs"
          variant="outline"
          disabled={syncBusy}
          onClick={() => void handleDismissHandoff()}
        >
          忽略提醒
        </Button>
      </div>
    </div>
  );
}
