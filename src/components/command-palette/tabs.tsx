import { type MouseEvent, useCallback, useEffect, useRef, useState } from 'react';
import { Globe, Smartphone } from 'lucide-react';
import { api } from '../../api/client';
import type { BootstrapState, RemotePeerTab, RunningTabItem } from '../../api/types';
import { useSyncUpdaterStore } from '../../store/useSyncUpdaterStore';
import { toast } from '../ui';
import type { QuickCommand } from './model';

export function usePaletteTabs(commandPaletteOpen: boolean, runningCount: number) {
  const [liveTabs, setLiveTabs] = useState<RunningTabItem[]>([]);
  const [tabsLoading, setTabsLoading] = useState(false);
  const [remoteTabs, setRemoteTabs] = useState<RemotePeerTab[]>([]);
  const [remoteTabsLoading, setRemoteTabsLoading] = useState(false);
  const inputRef = useRef<HTMLInputElement | null>(null);
  const trustedPeerCount = useSyncUpdaterStore((s) => s.syncStatus?.trustedPeers.length ?? 0);
  const revision = useRef(0);
  const open = useRef(false);

  const fetchLiveTabs = useCallback(async () => {
    const ticket = ++revision.current;
    if (runningCount === 0) {
      setLiveTabs([]);
      setTabsLoading(false);
      return;
    }
    setTabsLoading(true);
    try {
      const list = await api.listAllRunningTabs();
      if (ticket === revision.current) setLiveTabs(list || []);
    } catch {
      if (ticket === revision.current) setLiveTabs([]);
    } finally {
      if (ticket === revision.current) setTabsLoading(false);
    }
  }, [runningCount]);

  useEffect(() => {
    if (!commandPaletteOpen) {
      setLiveTabs([]);
      setTabsLoading(false);
      setRemoteTabs([]);
      setRemoteTabsLoading(false);
      return;
    }
    open.current = true;
    let cancelled = false;
    void fetchLiveTabs();
    if (trustedPeerCount > 0) {
      setRemoteTabsLoading(true);
      void useSyncUpdaterStore
        .getState()
        .fetchRemoteTabs()
        .then((list) => {
          if (!cancelled) setRemoteTabs(list || []);
        })
        .catch(() => {
          if (!cancelled) setRemoteTabs([]);
        })
        .finally(() => {
          if (!cancelled) setRemoteTabsLoading(false);
        });
    } else {
      setRemoteTabs([]);
      setRemoteTabsLoading(false);
    }
    const t = window.setTimeout(() => inputRef.current?.focus(), 20);
    return () => {
      cancelled = true;
      open.current = false;
      revision.current++;
      window.clearTimeout(t);
    };
  }, [commandPaletteOpen, fetchLiveTabs, trustedPeerCount]);

  const handleCloseLiveTab = useCallback(
    async (tab: RunningTabItem, e: MouseEvent) => {
      e.stopPropagation();
      try {
        await api.closeProfileTab(tab.profileId, tab.targetId);
        toast.success(`已关闭标签页：${tab.title || tab.url}`);
        if (!open.current) return;
        setLiveTabs((prev) =>
          prev.filter((t) => !(t.profileId === tab.profileId && t.targetId === tab.targetId))
        );
        void fetchLiveTabs();
      } catch (err) {
        toast.error(String(err));
      }
    },
    [fetchLiveTabs]
  );

  return { inputRef, liveTabs, tabsLoading, remoteTabs, remoteTabsLoading, handleCloseLiveTab };
}

export function appendTabs(
  items: QuickCommand[],
  close: () => void,
  bootstrap: BootstrapState | null,
  liveTabs: RunningTabItem[],
  remoteTabs: RemotePeerTab[]
) {
  for (const tab of liveTabs) {
    items.push({
      id: `live-tab-${tab.profileId}-${tab.targetId}`,
      group: '运行中跨窗标签页',
      title: tab.title || tab.url || '新标签页',
      subtitle: `${tab.serial} · ${tab.profileName} · ${tab.url}`,
      badge: tab.serial,
      badgeVariant: 'success',
      liveTab: tab,
      icon: <Globe size={14} className="text-success" />,
      run: async () => {
        close();
        try {
          await api.activateProfileTab(tab.profileId, tab.targetId);
          toast.success(`已切换至「${tab.profileName}」标签页`);
        } catch (e) {
          toast.error(String(e));
        }
      },
    });
  }

  remoteTabs.forEach((rtab, rIdx) => {
    const matchedProfile = (bootstrap?.profiles || []).find(
      (p) => !p.archived && p.trashed === 0 && p.syncUuid === rtab.syncUuid
    );
    items.push({
      id: `remote-tab-${rtab.peerNodeId}-${rtab.syncUuid}-${rIdx}`,
      group: '手机实时标签（电脑互通）',
      title: rtab.title || rtab.url || '手机网页标签',
      subtitle: rtab.url,
      badge: rtab.envName || matchedProfile?.config.name || rtab.peerName,
      badgeVariant: 'success',
      remoteTab: rtab,
      remoteTabIndex: rIdx,
      icon: <Smartphone size={14} className="text-success" />,
      run: async () => {
        close();
        try {
          await api.openWorkbenchPluginUrl(rtab.url, matchedProfile?.id ?? 0);
          toast.success(
            matchedProfile
              ? `已在「${matchedProfile.config.name}」打开手机标签页`
              : '已在桌面隔离环境打开手机标签页'
          );
        } catch (e) {
          toast.error(String(e));
        }
      },
    });
  });
}
