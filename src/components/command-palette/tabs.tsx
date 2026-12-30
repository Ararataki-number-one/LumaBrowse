import { type MouseEvent, useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { Globe, Smartphone } from 'lucide-react';
import { api } from '../../api/client';
import type { BootstrapState, RemotePeerTab, RunningSessionView, RunningTabItem } from '../../api/types';
import { useRequests } from '../../runtime/useRequests';
import { useAppStore } from '../../store/useAppStore';
import { useSyncUpdaterStore } from '../../store/useSyncUpdaterStore';
import { toast } from '../ui';
import type { QuickCommand } from './model';

async function readLocal() {
  const tabs = await api.listAllRunningTabs();
  const active = new Set(useAppStore.getState().bootstrap?.running.map((r) => r.profileId));
  return (tabs ?? []).filter((tab) => active.has(tab.profileId));
}

async function readRemote() {
  const state = useSyncUpdaterStore.getState;
  const tabs = await state().fetchRemoteTabs();
  const peers = new Set(state().syncStatus?.trustedPeers.map((peer) => peer.nodeId));
  return tabs.filter((tab) => peers.has(tab.peerNodeId));
}

// Hide the old list at render time, before the new membership's effect runs.
// A refetch for one tab source does not disturb the other source or input focus.
function useTabRows<T>(key: string, read: () => Promise<T[]>) {
  const scope = useRequests(key);
  const [snapshot, setSnapshot] = useState<{ owner: typeof scope; rows: T[] }>();
  const [loading, setLoading] = useState(false);
  const empty = useMemo<T[]>(() => [], []);
  const fetch = useCallback(async () => {
    if (!scope.active()) return;
    if (!key) {
      setSnapshot(undefined);
      setLoading(false);
      return;
    }
    const current = scope.begin();
    setLoading(true);
    try {
      const rows = await read();
      if (current()) setSnapshot({ owner: scope, rows });
    } catch {
      if (current()) setSnapshot(undefined);
    } finally {
      if (current()) setLoading(false);
    }
  }, [key, read, scope]);
  useEffect(() => {
    setSnapshot(undefined);
    void fetch();
  }, [fetch]);
  return { scope, rows: snapshot?.owner === scope ? snapshot.rows : empty, loading, fetch, setSnapshot };
}

export function usePaletteTabs(commandPaletteOpen: boolean, running?: RunningSessionView[]) {
  const inputRef = useRef<HTMLInputElement | null>(null);
  const peers = useSyncUpdaterStore((s) => s.syncStatus?.trustedPeers);
  const sessionsKey = useMemo(() => (running ?? []).map((s) =>
    [s.profileId, s.pid, s.startedAt, s.cdpPort, s.webdriverPort].join(':')
  ).sort().join('|'), [running]);
  const peerKey = useMemo(() => (peers ?? []).map((peer) =>
    peer.nodeId + ':' + peer.pairedAtMs
  ).sort().join('|'), [peers]);
  const { rows: liveTabs, loading: tabsLoading, fetch, scope, setSnapshot } =
    useTabRows(commandPaletteOpen ? sessionsKey : '', readLocal);
  const { rows: remoteTabs, loading: remoteTabsLoading } =
    useTabRows(commandPaletteOpen ? peerKey : '', readRemote);

  useEffect(() => {
    if (!commandPaletteOpen) return;
    const t = window.setTimeout(() => inputRef.current?.focus(), 20);
    return () => window.clearTimeout(t);
  }, [commandPaletteOpen]);

  const handleCloseLiveTab = useCallback(
    async (tab: RunningTabItem, e: MouseEvent) => {
      e.stopPropagation();
      if (!scope.active()) return;
      try {
        await api.closeProfileTab(tab.profileId, tab.targetId);
        if (!scope.active()) return;
        toast.success(`已关闭标签页：${tab.title || tab.url}`);
        setSnapshot((prev) => prev?.owner === scope ? {
          owner: scope,
          rows: prev.rows.filter((t) => !(t.profileId === tab.profileId && t.targetId === tab.targetId)),
        } : prev);
        void fetch();
      } catch (err) {
        if (scope.active()) toast.error(String(err));
      }
    },
    [fetch, scope, setSnapshot]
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
