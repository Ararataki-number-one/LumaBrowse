import { useDeferredValue, useEffect, useMemo, useState } from 'react';
import { api } from '../../api/client';
import type { ProbeResult, ProfileView, RouteView } from '../../api/types';
import { useAppStore } from '../../store/useAppStore';
import { useBatchTaskStore } from '../../store/useBatchTaskStore';
import { toast, useAnyDialogOpen } from '../../components/ui';

function extractProxyHostPort(display: string): string {
  if (!display) return '';
  const dotIdx = display.indexOf('·');
  const rest = dotIdx >= 0 ? display.slice(dotIdx + 1).trim() : display.trim();
  const spIdx = rest.indexOf(' ');
  return (spIdx >= 0 ? rest.slice(0, spIdx) : rest).toLowerCase();
}

export type ProxyModel = ReturnType<typeof useProxyModel>;

export function useProxyModel() {
  const probeProgress = useAppStore((s) => s.probeProgress);
  const sidebarCollapsed = useAppStore((s) => s.sidebarCollapsed);
  const setInspectorProfileId = useAppStore((s) => s.setInspectorProfileId);
  const setPage = useAppStore((s) => s.setPage);
  const refreshState = useAppStore((s) => s.refreshState);
  const optimisticDeleteRoutes = useAppStore((s) => s.optimisticDeleteRoutes);
  const optimisticBatchUpdateRouteGroup = useAppStore((s) => s.optimisticBatchUpdateRouteGroup);
  const anyDialogOpen = useAnyDialogOpen();

  const [search, setSearch] = useState('');
  const [groupFilter, setGroupFilter] = useState<string>('__all__');
  const [countryFilter, setCountryFilter] = useState<string>('');
  const [healthFilter, setHealthFilter] = useState<string>('');
  const [selectedIds, setSelectedIds] = useState<string[]>([]);
  const [currentPage, setCurrentPage] = useState(1);
  const [pageSize, setPageSize] = useState(20);
  const [boundPopoverRouteId, setBoundPopoverRouteId] = useState<string | null>(null);
  const [probing, setProbing] = useState(false);
  const [dedupBusy, setDedupBusy] = useState(false);
  const [batchGroupOpen, setBatchGroupOpen] = useState(false);
  const [batchGroupValue, setBatchGroupValue] = useState('');
  const [deleteTarget, setDeleteTarget] = useState<{ ids: string[]; label: string } | null>(null);

  // Local network probe
  const [localNet, setLocalNet] = useState<ProbeResult | null>(null);
  const [localProbing, setLocalProbing] = useState(false);

  const [routeModalOpen, setRouteModalOpen] = useState(false);
  const [editingRoute, setEditingRoute] = useState<RouteView | null>(null);
  const [batchOpen, setBatchOpen] = useState(false);

  const routes = useAppStore((s) => s.bootstrap?.routes) ?? [];
  const profiles = useAppStore((s) => s.bootstrap?.profiles) ?? [];

  useEffect(() => {
    useBatchTaskStore.getState().setBulkBarCount(selectedIds.length);
    return () => {
      useBatchTaskStore.getState().setBulkBarCount(0);
    };
  }, [selectedIds.length]);

  const countryOptions = useMemo(() => {
    const s = new Set<string>();
    for (const r of routes) {
      if (r.countryCode) s.add(r.countryCode.toUpperCase());
    }
    return Array.from(s).sort();
  }, [routes]);

  const failedRouteIds = useMemo(
    () => routes.filter((r) => Boolean(r.lastError)).map((r) => r.id),
    [routes]
  );

  const groupCounts = useMemo(() => {
    const counts = new Map<string, number>();
    let ungrouped = 0;
    for (const r of routes) {
      const g = (r.group || '').trim();
      if (!g) {
        ungrouped += 1;
      } else {
        counts.set(g, (counts.get(g) ?? 0) + 1);
      }
    }
    return {
      ungrouped,
      named: Array.from(counts.entries()).sort((a, b) => a[0].localeCompare(b[0])),
    };
  }, [routes]);

  const duplicateEstimate = useMemo(() => {
    const seen = new Set<string>();
    let dups = 0;
    for (const r of routes) {
      const key = `${r.scheme}|${r.hostPort.toLowerCase()}|${r.hasAuth ? '1' : '0'}`;
      if (seen.has(key)) dups += 1;
      else seen.add(key);
    }
    return dups;
  }, [routes]);

  const deferredSearch = useDeferredValue(search);
  const filteredRoutes = useMemo(() => {
    const q = deferredSearch.trim().toLowerCase();
    return routes.filter((r) => {
      if (groupFilter === '__ungrouped__' && (r.group || '').trim() !== '') return false;
      if (
        groupFilter !== '__all__' &&
        groupFilter !== '__ungrouped__' &&
        (r.group || '').trim() !== groupFilter
      ) {
        return false;
      }
      if (countryFilter && r.countryCode.toUpperCase() !== countryFilter) return false;
      if (healthFilter === 'ok' && (r.lastError || r.lastLatencyMs === null)) return false;
      if (healthFilter === 'err' && !r.lastError) return false;
      if (healthFilter === 'untested' && (r.lastError || r.lastLatencyMs !== null)) return false;
      if (q) {
        return [r.name, r.addressDisplay, r.group, r.country, r.countryCode, r.city, r.lastIp, r.note]
          .join(' ')
          .toLowerCase()
          .includes(q);
      }
      return true;
    });
  }, [countryFilter, deferredSearch, groupFilter, healthFilter, routes]);

  // Strict O(profiles + routes) single-pass reverse lookup index
  const boundProfilesMap = useMemo(() => {
    const byDisplay = new Map<string, ProfileView[]>();
    const byHostPort = new Map<string, ProfileView[]>();
    for (const p of profiles) {
      if (p.trashed !== 0 || p.archived || !p.proxyDisplay) continue;
      let list = byDisplay.get(p.proxyDisplay);
      if (!list) {
        list = [];
        byDisplay.set(p.proxyDisplay, list);
      }
      list.push(p);
      const hp = extractProxyHostPort(p.proxyDisplay);
      if (hp) {
        let hpList = byHostPort.get(hp);
        if (!hpList) {
          hpList = [];
          byHostPort.set(hp, hpList);
        }
        hpList.push(p);
      }
    }
    const empty: ProfileView[] = [];
    const map = new Map<string, ProfileView[]>();
    for (const r of routes) {
      const exact = byDisplay.get(r.addressDisplay);
      if (exact && exact.length > 0) {
        map.set(r.id, exact);
      } else if (r.hostPort) {
        map.set(r.id, byHostPort.get(r.hostPort.toLowerCase()) ?? empty);
      } else {
        map.set(r.id, empty);
      }
    }
    return map;
  }, [profiles, routes]);

  const maxPage = Math.max(1, Math.ceil(filteredRoutes.length / pageSize));
  const safePage = Math.min(currentPage, maxPage);
  const pagedRoutes = useMemo(
    () => filteredRoutes.slice((safePage - 1) * pageSize, safePage * pageSize),
    [filteredRoutes, pageSize, safePage]
  );

  const selectedIdSet = useMemo(() => new Set(selectedIds), [selectedIds]);
  const allPagedSelected =
    pagedRoutes.length > 0 && pagedRoutes.every((r) => selectedIdSet.has(r.id));
  const somePagedSelected =
    !allPagedSelected && pagedRoutes.some((r) => selectedIdSet.has(r.id));

  const toggleAllPaged = (checked: boolean) => {
    if (checked) {
      const next = new Set(selectedIds);
      for (const r of pagedRoutes) next.add(r.id);
      setSelectedIds(Array.from(next));
    } else {
      const pageSet = new Set(pagedRoutes.map((r) => r.id));
      setSelectedIds(selectedIds.filter((id) => !pageSet.has(id)));
    }
  };

  const toggleOne = (id: string, checked: boolean) => {
    if (checked) {
      if (!selectedIdSet.has(id)) setSelectedIds([...selectedIds, id]);
    } else {
      setSelectedIds(selectedIds.filter((x) => x !== id));
    }
  };

  const handleDeduplicate = async () => {
    setDedupBusy(true);
    try {
      const res = await api.deduplicateRoutes();
      await refreshState();
      if (res && res.removed > 0) {
        toast.success(
          `去重完成：已合并移除 ${res.removed} 条重复节点，保留 ${res.kept} 条最优线路（重绑 ${res.remappedProfiles} 个窗口）`
        );
      } else {
        toast.info('当前代理池无重复节点');
      }
    } catch (e) {
      toast.error(String(e));
    } finally {
      setDedupBusy(false);
    }
  };

  const handleBatchGroupSave = async () => {
    if (selectedIds.length === 0) return;
    try {
      const n = await optimisticBatchUpdateRouteGroup(selectedIds, batchGroupValue.trim());
      setBatchGroupOpen(false);
      setBatchGroupValue('');
      setSelectedIds([]);
      toast.success(`已更新 ${n} 条代理的分组`);
    } catch (e) {
      toast.error(String(e));
    }
  };

  const handleProbe = async (ids: string[]) => {
    if (ids.length === 0) return;
    setProbing(true);
    const batch = useBatchTaskStore.getState();
    batch.startTask({
      id: 'proxy-probe',
      title: '代理并发探活',
      total: ids.length,
      cancellable: false,
      detail: `正在并发探测 ${ids.length} 条代理节点`,
    });
    try {
      const res = await api.probeProxies(ids);
      const okCnt = (res || []).filter((x) => x.ok).length;
      const failCnt = ids.length - okCnt;
      batch.finishTask('proxy-probe', {
        ok: okCnt,
        failed: failCnt,
        detail: '全部线路检测完成',
      });
      await refreshState();
      if (okCnt === 0) {
        toast.error(`测速完成：0/${ids.length} 条代理连通，请检查线路地址或网络`);
      } else if (failCnt > 0) {
        toast.warning(`测速完成：${okCnt}/${ids.length} 条代理连通（${failCnt} 条异常）`);
      } else {
        toast.success(`测速完成：${okCnt}/${ids.length} 条代理全部连通`);
      }
    } catch (e) {
      batch.finishTask('proxy-probe', {
        ok: 0,
        failed: ids.length,
        cancelled: true,
        detail: String(e),
      });
      toast.error(String(e));
    } finally {
      setProbing(false);
    }
  };

  const handleProbeLocal = async () => {
    setLocalProbing(true);
    try {
      const res = await api.probeLocalNetwork();
      setLocalNet(res || null);
      if (res?.ok) {
        toast.success(`本机出口 ${res.ip} (${res.country || res.countryCode})`);
      } else if (res?.error) {
        toast.warning(res.error);
      }
    } catch (e) {
      toast.error(String(e));
    } finally {
      setLocalProbing(false);
    }
  };

  const openSingleModal = (route?: RouteView) => {
    setEditingRoute(route ?? null);
    setRouteModalOpen(true);
  };

  return {
    probeProgress,
    sidebarCollapsed,
    setInspectorProfileId,
    setPage,
    refreshState,
    optimisticDeleteRoutes,
    anyDialogOpen,
    search,
    setSearch,
    groupFilter,
    setGroupFilter,
    countryFilter,
    setCountryFilter,
    healthFilter,
    setHealthFilter,
    selectedIds,
    setSelectedIds,
    setCurrentPage,
    pageSize,
    setPageSize,
    boundPopoverRouteId,
    setBoundPopoverRouteId,
    probing,
    dedupBusy,
    batchGroupOpen,
    setBatchGroupOpen,
    batchGroupValue,
    setBatchGroupValue,
    deleteTarget,
    setDeleteTarget,
    localNet,
    localProbing,
    routeModalOpen,
    setRouteModalOpen,
    editingRoute,
    batchOpen,
    setBatchOpen,
    routes,
    countryOptions,
    failedRouteIds,
    groupCounts,
    duplicateEstimate,
    filteredRoutes,
    boundProfilesMap,
    maxPage,
    safePage,
    pagedRoutes,
    selectedIdSet,
    allPagedSelected,
    somePagedSelected,
    toggleAllPaged,
    toggleOne,
    handleDeduplicate,
    handleBatchGroupSave,
    handleProbe,
    handleProbeLocal,
    openSingleModal,
  };
}
