import React, { useDeferredValue, useEffect, useMemo, useState } from 'react';
import {
  Activity,
  ChevronLeft,
  ChevronRight,
  Compass,
  Edit3,
  ExternalLink,
  FolderKanban,
  Globe,
  Plus,
  RefreshCw,
  Search,
  ShieldCheck,
  Sparkles,
  Trash2,
  Upload,
} from 'lucide-react';
import { api } from '../api/client';
import type { ParsedProxyPreview, ProbeResult, ProfileView, RouteView } from '../api/types';
import { cn } from '../lib/cn';
import { useAppStore } from '../store/useAppStore';
import { useBatchTaskStore } from '../store/useBatchTaskStore';
import { COUNTRY_NAMES, formatProfileCode } from '../theme/tokens';
import { CountryFlagCircle } from '../components/BrandLogo';
import { LumaEmptyState } from '../components/LumaEmptyState';
import {
  Badge,
  Button,
  Checkbox,
  Dialog,
  Input,
  Popover,
  Select,
  Separator,
  Textarea,
  Tooltip,
  toast,
  useAnyDialogOpen,
} from '../components/ui';

function extractProxyHostPort(display: string): string {
  if (!display) return '';
  const dotIdx = display.indexOf('·');
  const rest = dotIdx >= 0 ? display.slice(dotIdx + 1).trim() : display.trim();
  const spIdx = rest.indexOf(' ');
  return (spIdx >= 0 ? rest.slice(0, spIdx) : rest).toLowerCase();
}

export const ProxiesPage: React.FC = () => {
  const bootstrap = useAppStore((s) => s.bootstrap);
  const probeProgress = useAppStore((s) => s.probeProgress);
  const sidebarCollapsed = useAppStore((s) => s.sidebarCollapsed);
  const setInspectorProfileId = useAppStore((s) => s.setInspectorProfileId);
  const setPage = useAppStore((s) => s.setPage);
  const refreshState = useAppStore((s) => s.refreshState);
  const optimisticSaveRoute = useAppStore((s) => s.optimisticSaveRoute);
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

  // Single route create/edit modal
  const [routeModalOpen, setRouteModalOpen] = useState(false);
  const [editingRoute, setEditingRoute] = useState<RouteView | null>(null);
  const [routeName, setRouteName] = useState('');
  const [routeAddr, setRouteAddr] = useState('');
  const [routeGroup, setRouteGroup] = useState('');
  const [routeNote, setRouteNote] = useState('');

  // Batch smart paste import modal
  const [batchOpen, setBatchOpen] = useState(false);
  const [batchRaw, setBatchRaw] = useState('');
  const [batchGroup, setBatchGroup] = useState('');
  const [parsedPreview, setParsedPreview] = useState<ParsedProxyPreview[]>([]);
  const [batchBusy, setBatchBusy] = useState(false);

  const routes = bootstrap?.routes ?? [];
  const profiles = bootstrap?.profiles ?? [];

  useEffect(() => {
    useBatchTaskStore.getState().setBulkBarCount(selectedIds.length);
    return () => {
      useBatchTaskStore.getState().setBulkBarCount(0);
    };
  }, [selectedIds.length]);

  useEffect(() => {
    if (!batchOpen) return;
    if (!batchRaw.trim()) {
      setParsedPreview([]);
      return;
    }
    const timer = window.setTimeout(() => {
      void api
        .smartParseProxies(batchRaw)
        .then((res) => setParsedPreview(res || []))
        .catch(() => {});
    }, 180);
    return () => window.clearTimeout(timer);
  }, [batchOpen, batchRaw]);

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

  const parsedStats = useMemo(() => {
    const existingDisplays = new Set(routes.map((r) => r.addressDisplay));
    const seen = new Set<string>();
    let valid = 0;
    let duplicate = 0;
    let invalid = 0;
    const annotated = parsedPreview.map((item) => {
      if (!item.valid) {
        invalid += 1;
        return { ...item, duplicate: false };
      }
      const isDup = existingDisplays.has(item.display) || seen.has(item.display);
      seen.add(item.display);
      if (isDup) {
        duplicate += 1;
        return { ...item, duplicate: true };
      }
      valid += 1;
      return { ...item, duplicate: false };
    });
    return { valid, duplicate, invalid, annotated };
  }, [parsedPreview, routes]);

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
    setRouteName(route?.name ?? '');
    setRouteAddr('');
    setRouteGroup(route?.group ?? '');
    setRouteNote(route?.note ?? '');
    setRouteModalOpen(true);
  };

  const handleSaveSingle = async () => {
    if (!routeName.trim()) {
      toast.warning('请输入代理名称');
      return;
    }
    if (!editingRoute && !routeAddr.trim()) {
      toast.warning('请输入代理地址');
      return;
    }
    try {
      await optimisticSaveRoute({
        id: editingRoute?.id,
        name: routeName.trim(),
        address: routeAddr.trim() || '__LUMA_KEEP_PROXY__',
        group: routeGroup.trim(),
        note: routeNote.trim(),
      });
      setRouteModalOpen(false);
      toast.success(editingRoute ? '已更新代理配置' : '已添加代理线路');
    } catch (e) {
      toast.error(String(e));
    }
  };

  const handleBatchImport = async () => {
    if (!batchRaw.trim()) {
      toast.warning('请粘贴至少一条代理记录');
      return;
    }
    setBatchBusy(true);
    try {
      const count = await api.batchImportRoutes(batchRaw, batchGroup.trim());
      setBatchOpen(false);
      setBatchRaw('');
      setBatchGroup('');
      setParsedPreview([]);
      await refreshState();
      toast.success(`已成功导入 ${count} 条代理 IP（凭据自动 DPAPI 加密）`);
    } catch (e) {
      toast.error(String(e));
    } finally {
      setBatchBusy(false);
    }
  };

  return (
    <div className="flex flex-1 min-h-0 flex-col gap-2.5 px-4 pt-3 pb-3 overflow-hidden">
      {/* Local Exit Network Bar */}
      <div className="flex flex-wrap items-center justify-between gap-2 rounded-[10px] border border-hairline bg-subtle/60 px-3.5 py-2 shrink-0">
        <div className="flex items-center gap-2 min-w-0">
          <Activity className="h-4 w-4 text-accent shrink-0" />
          <span className="text-[12.5px] font-semibold text-ink shrink-0">本机网络出口检测</span>
          {localNet?.ok ? (
            <span className="inline-flex items-center gap-1.5 text-[12px] text-ink-secondary tabular-nums truncate">
              {localNet.countryCode && <CountryFlagCircle code={localNet.countryCode} size={14} />}
              <span>
                {localNet.ip} · {localNet.country} {localNet.city} · {localNet.ms}ms
              </span>
            </span>
          ) : (
            <span className="text-[12px] text-ink-muted truncate">
              点击右侧按钮检查当前本机直连出口 IP 与归属地
            </span>
          )}
        </div>
        <Button size="xs" variant="outline" loading={localProbing} onClick={() => void handleProbeLocal()}>
          检测本机出口
        </Button>
      </div>

      {/* Live Probe Progress Strip */}
      {probeProgress && (
        <div className="flex items-center gap-3 rounded-[9px] border border-accent/25 bg-accent-soft/50 px-3 py-1.5 shrink-0">
          <div className="h-1.5 flex-1 overflow-hidden rounded-full bg-canvas/80">
            <div
              style={{
                width: `${Math.round((probeProgress.done / Math.max(1, probeProgress.total)) * 100)}%`,
              }}
              className="h-full rounded-full bg-accent transition-[width] duration-150"
            />
          </div>
          <span className="tabular-nums text-[11.5px] font-medium text-accent shrink-0">
            测速中 {probeProgress.done}/{probeProgress.total}
          </span>
        </div>
      )}

      {/* Proxy Pool Group Pills Bar */}
      {routes.length > 0 && (
        <div data-testid="proxy-groups-bar" className="flex flex-wrap items-center gap-1.5 shrink-0">
          <span className="text-[11.5px] text-ink-muted">分组：</span>
          <button
            type="button"
            data-testid="proxy-group-pill-all"
            onClick={() => {
              setGroupFilter('__all__');
              setCurrentPage(1);
            }}
            className={cn(
              'inline-flex h-6 items-center rounded-full border px-2.5 text-[11.5px] font-medium transition-colors cursor-pointer tabular-nums',
              groupFilter === '__all__'
                ? 'bg-accent-soft border-accent/35 text-accent'
                : 'bg-subtle border-hairline text-ink-secondary hover:bg-hover hover:text-ink'
            )}
          >
            全部 ({routes.length})
          </button>
          {groupCounts.ungrouped > 0 && (
            <button
              type="button"
              data-testid="proxy-group-pill-ungrouped"
              onClick={() => {
                setGroupFilter('__ungrouped__');
                setCurrentPage(1);
              }}
              className={cn(
                'inline-flex h-6 items-center rounded-full border px-2.5 text-[11.5px] font-medium transition-colors cursor-pointer tabular-nums',
                groupFilter === '__ungrouped__'
                  ? 'bg-accent-soft border-accent/35 text-accent'
                  : 'bg-subtle border-hairline text-ink-secondary hover:bg-hover hover:text-ink'
              )}
            >
              未分组 ({groupCounts.ungrouped})
            </button>
          )}
          {groupCounts.named.map(([grp, cnt]) => (
            <button
              key={grp}
              type="button"
              data-testid={`proxy-group-pill-${grp}`}
              onClick={() => {
                setGroupFilter(grp);
                setCurrentPage(1);
              }}
              className={cn(
                'inline-flex h-6 items-center rounded-full border px-2.5 text-[11.5px] font-medium transition-colors cursor-pointer tabular-nums',
                groupFilter === grp
                  ? 'bg-accent-soft border-accent/35 text-accent'
                  : 'bg-subtle border-hairline text-ink-secondary hover:bg-hover hover:text-ink'
              )}
            >
              {grp} ({cnt})
            </button>
          ))}
        </div>
      )}

      {/* Toolbar */}
      <div className="flex flex-wrap items-center justify-between gap-2 shrink-0">
        <div className="flex flex-wrap items-center gap-1.5">
          <Button
            size="sm"
            variant="primary"
            data-testid="proxy-batch-import-btn"
            onClick={() => setBatchOpen(true)}
          >
            <Upload className="h-3.5 w-3.5" />
            <span>智能批量导入</span>
          </Button>
          <Button size="sm" variant="outline" onClick={() => openSingleModal()}>
            <Plus className="h-3.5 w-3.5" />
            <span>添加单条</span>
          </Button>
          <Input
            size="sm"
            clearable
            leading={<Search className="h-3.5 w-3.5" />}
            placeholder="搜索名称、地区、IP 或分组"
            containerClassName="w-[210px]"
            value={search}
            onChange={(e) => {
              setSearch(e.target.value);
              setCurrentPage(1);
            }}
          />
          <Select
            size="sm"
            allowClear
            placeholder="按国家筛选"
            aria-label="按国家筛选"
            className="w-[126px]"
            value={countryFilter || null}
            onValueChange={(v) => {
              setCountryFilter(v || '');
              setCurrentPage(1);
            }}
            options={countryOptions.map((c) => ({
              value: c,
              label: `${COUNTRY_NAMES[c] || c} (${c})`,
            }))}
          />
          <Select
            size="sm"
            allowClear
            data-testid="proxy-health-filter"
            placeholder="连通状态"
            aria-label="连通状态"
            className="w-[132px]"
            value={healthFilter || null}
            onValueChange={(v) => {
              setHealthFilter(v || '');
              setCurrentPage(1);
            }}
            options={[
              { value: 'ok', label: '连通正常' },
              { value: 'err', label: '仅看异常 / 超时' },
              { value: 'untested', label: '未检测' },
            ]}
          />
        </div>

        <div className="flex flex-wrap items-center gap-1.5">
          {routes.length > 1 && (
            <Button
              size="sm"
              variant={duplicateEstimate > 0 ? 'accent' : 'outline'}
              data-testid="proxy-dedup-btn"
              loading={dedupBusy}
              onClick={() => void handleDeduplicate()}
            >
              <Sparkles className="h-3.5 w-3.5" />
              <span>一键去重{duplicateEstimate > 0 ? ` (${duplicateEstimate})` : ''}</span>
            </Button>
          )}
          {failedRouteIds.length > 0 && (
            <Button
              size="sm"
              variant="danger-outline"
              data-testid="proxy-retry-failed-btn"
              loading={probing}
              onClick={() => void handleProbe(failedRouteIds)}
            >
              <RefreshCw className="h-3.5 w-3.5" />
              <span>重试失败 ({failedRouteIds.length})</span>
            </Button>
          )}
          <Button
            size="sm"
            variant="outline"
            loading={probing}
            disabled={routes.length === 0}
            onClick={() => void handleProbe(routes.map((r) => r.id))}
          >
            <RefreshCw className="h-3.5 w-3.5" />
            <span>并发测速全部</span>
          </Button>
        </div>
      </div>

      {/* Fast Zero-AntD Semantic Proxy Table */}
      <div className="flex flex-1 min-h-0 flex-col overflow-hidden rounded-[10px] border border-hairline bg-canvas">
        <div className="flex-1 min-h-0 overflow-auto">
          <table
            data-testid="proxies-table"
            className="w-full min-w-[960px] border-collapse text-left"
          >
            <thead className="sticky top-0 z-[5] bg-subtle border-b border-hairline text-[11.5px] font-semibold text-ink-secondary">
              <tr>
                <th className="w-[38px] px-1 py-2 text-center">
                  <Checkbox
                    aria-label="全选当前页代理"
                    checked={allPagedSelected}
                    indeterminate={somePagedSelected}
                    onCheckedChange={toggleAllPaged}
                  />
                </th>
                <th className="py-2 px-2.5 w-[176px]">代理名称 / 分组</th>
                <th className="py-2 px-2.5 w-[224px]">代理协议与地址（脱敏）</th>
                <th className="py-2 px-2.5 w-[210px]">地区 / 出口 IP / 时区</th>
                <th className="py-2 px-2.5 w-[156px]">连通延迟 / 历史波动</th>
                <th className="py-2 px-2.5 w-[96px]">已绑窗口</th>
                <th className="py-2 px-2.5 w-[198px]">操作</th>
              </tr>
            </thead>
            <tbody className="divide-y divide-hairline text-[12.5px]">
              {pagedRoutes.length === 0 ? (
                <tr>
                  <td colSpan={7} className="p-0">
                    {routes.length === 0 ? (
                      <LumaEmptyState
                        testId="proxies-empty-state"
                        compact
                        icon={<Globe className="h-5 w-5" />}
                        title="代理池为空"
                        description="支持 HTTP / SOCKS5 多格式一键粘贴批量导入，账密自动由 Windows DPAPI 硬件级加密存储。"
                        ctaLabel="智能批量导入代理"
                        ctaIcon={<Upload className="h-3.5 w-3.5" />}
                        ctaTestId="proxies-empty-import-btn"
                        onCta={() => setBatchOpen(true)}
                        secondaryLabel="添加单条"
                        secondaryIcon={<Plus className="h-3.5 w-3.5" />}
                        onSecondary={() => openSingleModal()}
                      />
                    ) : (
                      <LumaEmptyState
                        testId="proxies-empty-filtered"
                        compact
                        icon={<Search className="h-5 w-5" />}
                        title="暂无匹配的代理线路"
                        description="请尝试清除搜索词、分组、国家或连通状态筛选条件。"
                        ctaLabel="清空筛选条件"
                        onCta={() => {
                          setSearch('');
                          setGroupFilter('__all__');
                          setCountryFilter('');
                          setHealthFilter('');
                        }}
                      />
                    )}
                  </td>
                </tr>
              ) : (
                pagedRoutes.map((r) => {
                  const checked = selectedIdSet.has(r.id);
                  const boundList = boundProfilesMap.get(r.id) ?? [];
                  const boundCnt = boundList.length;
                  const canSyncGeo = boundCnt > 0 && Boolean(r.timezone || r.countryCode);
                  const samples = r.recentLatencies ?? [];
                  const validMax = Math.max(120, ...samples.filter((v) => v >= 0));
                  const sparkTip =
                    samples.length > 0
                      ? `最近 ${samples.length} 次探活：${samples
                          .map((v, i) => `#${i + 1} ${v < 0 ? '失败' : `${v}ms`}`)
                          .join(' · ')}`
                      : '';

                  return (
                    <tr
                      key={r.id}
                      data-row-key={r.id}
                      data-proxy-row={r.id}
                      className={cn(
                        'transition-colors duration-75',
                        checked ? 'bg-accent-soft/35' : 'hover:bg-subtle/70'
                      )}
                    >
                      <td className="px-1 py-2 text-center align-middle">
                        <Checkbox
                          data-testid={`proxy-checkbox-${r.id}`}
                          aria-label={`选择代理 ${r.name}`}
                          checked={checked}
                          onCheckedChange={(v) => toggleOne(r.id, v)}
                        />
                      </td>
                      <td className="py-2 px-2.5 align-middle">
                        <div className="font-semibold text-ink truncate max-w-[162px]">{r.name}</div>
                        {r.group && (
                          <Badge className="mt-1 py-0 text-[10.5px]">{r.group}</Badge>
                        )}
                      </td>
                      <td className="py-2 px-2.5 align-middle">
                        <div className="tabular-nums text-[12px] font-medium text-ink truncate max-w-[210px]">
                          {r.addressDisplay}
                        </div>
                        <div className="mt-1 flex items-center gap-1">
                          <Badge
                            variant={r.scheme === 'socks5' ? 'warning' : 'accent'}
                            className="py-0 text-[10px]"
                          >
                            {r.scheme.toUpperCase()}
                          </Badge>
                          {r.hasAuth && (
                            <Badge variant="success" className="py-0 text-[10px]">
                              <ShieldCheck className="h-2.5 w-2.5" />
                              <span>DPAPI 保护</span>
                            </Badge>
                          )}
                        </div>
                      </td>
                      <td className="py-2 px-2.5 align-middle">
                        <div className="flex items-center gap-2 min-w-0">
                          {r.countryCode ? (
                            <CountryFlagCircle code={r.countryCode} size={17} />
                          ) : (
                            <Globe className="h-4 w-4 text-ink-muted shrink-0" />
                          )}
                          <div className="min-w-0">
                            <div className="text-[12px] font-medium text-ink truncate">
                              {r.countryCode
                                ? `${COUNTRY_NAMES[r.countryCode.toUpperCase()] || r.country || r.countryCode}${r.city ? ` · ${r.city}` : ''}`
                                : '尚未探测地区'}
                            </div>
                            <div className="tabular-nums text-[11px] text-ink-muted truncate">
                              {r.lastIp
                                ? `${r.lastIp}${r.timezone ? ` · ${r.timezone}` : ''}`
                                : r.isp || '点击测速获取出口 IP'}
                            </div>
                          </div>
                        </div>
                      </td>
                      <td className="py-2 px-2.5 align-middle">
                        <div className="flex items-center gap-2">
                          {r.lastError ? (
                            <Badge variant="danger" title={r.lastError}>
                              异常
                            </Badge>
                          ) : r.lastLatencyMs !== null ? (
                            <Badge
                              variant={
                                r.lastLatencyMs < 150
                                  ? 'success'
                                  : r.lastLatencyMs <= 400
                                    ? 'warning'
                                    : 'danger'
                              }
                              className="tabular-nums"
                            >
                              {r.lastLatencyMs} ms
                            </Badge>
                          ) : (
                            <Badge>未检测</Badge>
                          )}
                          {samples.length > 0 && (
                            <div
                              className="luma-sparkline"
                              data-testid={`route-sparkline-${r.id}`}
                              title={sparkTip}
                              aria-label={sparkTip}
                            >
                              {Array.from({ length: Math.max(0, 6 - samples.length) }).map((_, emptyIdx) => (
                                <span key={`empty-${emptyIdx}`} className="luma-sparkline-slot" />
                              ))}
                              {samples.map((ms, idx) => {
                                const isErr = ms < 0;
                                const h = isErr
                                  ? 14
                                  : Math.max(4, Math.min(16, Math.round((ms / validMax) * 14) + 2));
                                const tone = isErr
                                  ? 'err'
                                  : ms < 150
                                    ? 'ok'
                                    : ms <= 400
                                      ? 'warn'
                                      : 'err';
                                return (
                                  <span
                                    key={idx}
                                    className={`luma-sparkline-bar ${tone}`}
                                    style={{ height: h }}
                                  />
                                );
                              })}
                            </div>
                          )}
                        </div>
                      </td>
                      <td className="py-2 px-2.5 align-middle">
                        {boundCnt === 0 ? (
                          <span className="tabular-nums text-[12px] text-ink-muted">0</span>
                        ) : (
                          <Popover
                            open={boundPopoverRouteId === r.id}
                            onOpenChange={(open) => setBoundPopoverRouteId(open ? r.id : null)}
                            align="start"
                            trigger={
                              <button
                                type="button"
                                data-testid={`route-bound-btn-${r.id}`}
                                className="inline-flex items-center rounded-[6px] bg-accent-soft border border-accent/25 px-1.5 py-0.5 text-[11px] font-semibold text-accent tabular-nums cursor-pointer hover:brightness-95"
                              >
                                {boundCnt} 个窗口
                              </button>
                            }
                            content={
                              <div
                                data-testid={`route-bound-popover-${r.id}`}
                                className="w-[252px] flex flex-col gap-1.5"
                              >
                                <div className="text-[12px] font-semibold text-ink">
                                  绑定此线路的窗口 ({boundCnt})
                                </div>
                                <div className="max-h-[210px] overflow-y-auto flex flex-col gap-1">
                                  {boundList.slice(0, 60).map((p) => (
                                    <button
                                      key={p.id}
                                      type="button"
                                      data-testid={`route-bound-jump-${p.id}`}
                                      onClick={() => {
                                        setBoundPopoverRouteId(null);
                                        setPage('windows');
                                        setInspectorProfileId(p.id, 'overview');
                                      }}
                                      className="flex items-center justify-between gap-2 rounded-[7px] px-2 py-1 text-left text-[12px] text-ink hover:bg-hover cursor-pointer"
                                    >
                                      <span className="truncate">
                                        <strong className="tabular-nums text-accent mr-1.5">
                                          {formatProfileCode(p.id)}
                                        </strong>
                                        {p.config.name}
                                      </span>
                                      <ExternalLink className="h-3 w-3 shrink-0 opacity-65" />
                                    </button>
                                  ))}
                                </div>
                              </div>
                            }
                          />
                        )}
                      </td>
                      <td className="py-2 px-2.5 align-middle">
                        <div className="inline-flex items-center gap-1">
                          <Button
                            size="xs"
                            variant="outline"
                            onClick={() => void handleProbe([r.id])}
                          >
                            测速
                          </Button>
                          {canSyncGeo && (
                            <Button
                              size="xs"
                              variant="outline"
                              className="border-accent/35 text-accent hover:bg-accent-soft"
                              title={`一键同步地区时区与语言至已绑定的 ${boundCnt} 个窗口`}
                              data-testid={`sync-route-geo-${r.id}`}
                              onClick={async () => {
                                try {
                                  const n = await api.syncRouteGeoToBoundProfiles(r.id);
                                  await refreshState();
                                  toast.success(`已同步地区时区至 ${n} 个绑定窗口`);
                                } catch (e) {
                                  toast.error(String(e));
                                }
                              }}
                            >
                              <Compass className="h-3 w-3" />
                              <span>同步({boundCnt})</span>
                            </Button>
                          )}
                          <Button
                            size="icon-xs"
                            variant="ghost"
                            aria-label={`编辑代理 ${r.name}`}
                            onClick={() => openSingleModal(r)}
                          >
                            <Edit3 className="h-3.5 w-3.5" />
                          </Button>
                          <Button
                            size="icon-xs"
                            variant="ghost"
                            className="text-ink-muted hover:bg-danger-soft hover:text-danger focus-visible:text-danger"
                            aria-label={`删除代理 ${r.name}`}
                            onClick={() =>
                              setDeleteTarget({ ids: [r.id], label: `代理「${r.name}」` })
                            }
                          >
                            <Trash2 className="h-3.5 w-3.5" />
                          </Button>
                        </div>
                      </td>
                    </tr>
                  );
                })
              )}
            </tbody>
          </table>
        </div>

        {/* Compact Pagination Footer */}
        <div className="flex shrink-0 flex-wrap items-center justify-between gap-2 border-t border-hairline bg-subtle/40 px-3 py-1.5 text-[12px] text-ink-secondary">
          <div className="flex items-center gap-2 tabular-nums">
            <span>共 {filteredRoutes.length} 条代理 IP</span>
            <Select
              size="sm"
              aria-label="每页条数"
              className="w-[88px]"
              value={String(pageSize)}
              onValueChange={(v) => {
                if (!v) return;
                setPageSize(Number(v));
                setCurrentPage(1);
              }}
              options={[
                { value: '20', label: '20 条/页' },
                { value: '50', label: '50 条/页' },
                { value: '100', label: '100 条/页' },
              ]}
            />
          </div>
          <div className="flex items-center gap-1 tabular-nums">
            <Button
              size="icon-xs"
              variant="outline"
              aria-label="上一页"
              disabled={safePage <= 1}
              onClick={() => setCurrentPage((p) => Math.max(1, p - 1))}
            >
              <ChevronLeft className="h-3.5 w-3.5" />
            </Button>
            <span className="px-2 text-[11.5px] font-medium text-ink">
              {safePage} / {maxPage}
            </span>
            <Button
              size="icon-xs"
              variant="outline"
              aria-label="下一页"
              disabled={safePage >= maxPage}
              onClick={() => setCurrentPage((p) => Math.min(maxPage, p + 1))}
            >
              <ChevronRight className="h-3.5 w-3.5" />
            </Button>
          </div>
        </div>
      </div>

      {/* Floating Dock Bulk Action Bar */}
      {selectedIds.length > 0 && !anyDialogOpen && (
        <div
          data-testid="proxy-bulk-bar"
          className={cn(
            'luma-bulk-bar luma-glass-dock fixed bottom-[56px] z-[1050] -translate-x-1/2 flex flex-nowrap items-center gap-1.5 rounded-[13px] border border-strong px-3 py-1.5',
            sidebarCollapsed ? 'left-[calc(50%+30px)]' : 'left-[calc(50%+107px)]'
          )}
        >
          <span className="tabular-nums px-1 text-[12.5px] font-semibold text-ink whitespace-nowrap">
            已选 {selectedIds.length} 条代理
          </span>
          <Separator orientation="vertical" />
          <Button
            size="xs"
            variant="primary"
            data-testid="proxy-batch-group-btn"
            onClick={() => setBatchGroupOpen(true)}
          >
            <FolderKanban className="h-3 w-3" />
            <span>批量改分组</span>
          </Button>
          <Button
            size="xs"
            variant="outline"
            loading={probing}
            data-testid="proxy-bulk-probe-btn"
            onClick={() => void handleProbe(selectedIds)}
          >
            <RefreshCw className="h-3 w-3" />
            <span>批量测速</span>
          </Button>
          <Button
            size="xs"
            variant="danger-outline"
            data-testid="proxy-bulk-del-btn"
            onClick={() =>
              setDeleteTarget({ ids: [...selectedIds], label: `已选 ${selectedIds.length} 条代理` })
            }
          >
            <Trash2 className="h-3 w-3" />
            <span>批量删除</span>
          </Button>
          <Button size="xs" variant="ghost" onClick={() => setSelectedIds([])}>
            取消
          </Button>
        </div>
      )}

      {/* Single Route Dialog */}
      <Dialog
        open={routeModalOpen}
        onOpenChange={setRouteModalOpen}
        width={480}
        title={editingRoute ? `编辑代理「${editingRoute.name}」` : '添加代理 IP'}
        footer={
          <>
            <Button variant="outline" onClick={() => setRouteModalOpen(false)}>
              取消
            </Button>
            <Button variant="primary" onClick={() => void handleSaveSingle()}>
              保存
            </Button>
          </>
        }
      >
        <div className="flex flex-col gap-2.5">
          <Input
            placeholder="线路名称，例如：东京住宅 01"
            value={routeName}
            onChange={(e) => setRouteName(e.target.value)}
          />
          <Input
            placeholder={
              editingRoute
                ? '留空保留当前 DPAPI 加密地址，或输入新代理地址覆盖'
                : '代理地址（http/socks5://user:pass@host:port 或 ip:port:user:pass）'
            }
            value={routeAddr}
            onChange={(e) => setRouteAddr(e.target.value)}
          />
          <Input
            placeholder="分组（可选，例如：日本线路）"
            value={routeGroup}
            onChange={(e) => setRouteGroup(e.target.value)}
          />
          <Input
            placeholder="备注（可选）"
            value={routeNote}
            onChange={(e) => setRouteNote(e.target.value)}
          />
        </div>
      </Dialog>

      {/* Batch Smart Paste Import Dialog */}
      <Dialog
        open={batchOpen}
        onOpenChange={setBatchOpen}
        width={640}
        title="智能多格式批量导入代理 IP"
        footer={
          <>
            <Button variant="outline" onClick={() => setBatchOpen(false)}>
              取消
            </Button>
            <Button
              variant="primary"
              loading={batchBusy}
              onClick={() => void handleBatchImport()}
            >
              导入有效代理 ({parsedStats.valid})
            </Button>
          </>
        }
      >
        <div className="flex flex-col gap-2.5">
          <Input
            placeholder="统一导入分组（可选，例如：北美住宅组）"
            value={batchGroup}
            onChange={(e) => setBatchGroup(e.target.value)}
          />
          <Textarea
            rows={6}
            data-testid="proxy-batch-textarea"
            placeholder={`每行一条，自动识别以下常见格式：\nsocks5://user:pass@1.2.3.4:1080\nhttp://user:pass@host:8080\n1.2.3.4:1080:user:pass\nuser:pass@1.2.3.4:1080\n1.2.3.4:8080`}
            value={batchRaw}
            onChange={(e) => setBatchRaw(e.target.value)}
          />
          {parsedPreview.length > 0 && (
            <div className="max-h-[205px] overflow-y-auto rounded-[9px] bg-subtle border border-hairline p-2.5 flex flex-col gap-1">
              <div className="flex flex-wrap items-center justify-between gap-2 pb-1">
                <span className="text-[12px] font-semibold text-ink">实时解析预览</span>
                <div className="flex items-center gap-1">
                  <Badge variant="success">有效 {parsedStats.valid}</Badge>
                  {parsedStats.duplicate > 0 && (
                    <Badge variant="warning">重复 {parsedStats.duplicate}</Badge>
                  )}
                  {parsedStats.invalid > 0 && (
                    <Badge variant="danger">无效 {parsedStats.invalid}</Badge>
                  )}
                </div>
              </div>
              {parsedStats.annotated.map((item, idx) => (
                <div
                  key={idx}
                  className="flex items-center justify-between gap-2 border-t border-hairline py-1 text-[12px]"
                >
                  <span className="tabular-nums truncate text-ink-secondary">
                    {item.valid ? item.display : item.raw}
                  </span>
                  {item.valid ? (
                    item.duplicate ? (
                      <Badge variant="warning">已存在/重复</Badge>
                    ) : (
                      <Badge variant="success">
                        {item.scheme.toUpperCase()} {item.hasAuth ? '· 认证' : ''}
                      </Badge>
                    )
                  ) : (
                    <Tooltip content="请检查是否为 host:port、host:port:user:pass 或 protocol://user:pass@host:port">
                      <Badge variant="danger">{item.error || '格式无效'}</Badge>
                    </Tooltip>
                  )}
                </div>
              ))}
            </div>
          )}
        </div>
      </Dialog>

      {/* Batch Group Dialog */}
      <Dialog
        open={batchGroupOpen}
        onOpenChange={setBatchGroupOpen}
        width={460}
        title={`为已选 ${selectedIds.length} 条代理统一设置分组`}
        footer={
          <>
            <Button variant="outline" onClick={() => setBatchGroupOpen(false)}>
              取消
            </Button>
            <Button
              variant="primary"
              data-testid="proxy-batch-group-confirm-btn"
              onClick={() => void handleBatchGroupSave()}
            >
              应用分组
            </Button>
          </>
        }
      >
        <div data-testid="proxy-batch-group-modal" className="flex flex-col gap-2.5">
          <Input
            autoFocus
            data-testid="proxy-batch-group-input"
            placeholder="输入目标分组名（留空则移入未分组）"
            value={batchGroupValue}
            onChange={(e) => setBatchGroupValue(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === 'Enter') void handleBatchGroupSave();
            }}
          />
          {groupCounts.named.length > 0 && (
            <div className="flex flex-wrap items-center gap-1.5">
              <span className="text-[11.5px] text-ink-muted">已有分组：</span>
              {groupCounts.named.map(([grp]) => (
                <button
                  key={grp}
                  type="button"
                  onClick={() => setBatchGroupValue(grp)}
                  className={cn(
                    'rounded-full border px-2 py-0.5 text-[11.5px] cursor-pointer transition-colors',
                    batchGroupValue === grp
                      ? 'bg-accent-soft border-accent/35 text-accent font-medium'
                      : 'bg-subtle border-hairline text-ink-secondary hover:bg-hover'
                  )}
                >
                  {grp}
                </button>
              ))}
            </div>
          )}
        </div>
      </Dialog>

      {/* Delete Confirm Dialog */}
      <Dialog
        open={Boolean(deleteTarget)}
        onOpenChange={(open) => {
          if (!open) setDeleteTarget(null);
        }}
        width={420}
        title={`确认删除${deleteTarget?.label || ''}？`}
        footer={
          <>
            <Button variant="outline" onClick={() => setDeleteTarget(null)}>
              取消
            </Button>
            <Button
              variant="danger"
              data-testid="proxy-delete-confirm-btn"
              onClick={async () => {
                if (!deleteTarget) return;
                const ids = deleteTarget.ids;
                setDeleteTarget(null);
                await optimisticDeleteRoutes(ids);
                setSelectedIds((prev) => prev.filter((id) => !ids.includes(id)));
                toast.success('已删除所选代理线路');
              }}
            >
              确认删除
            </Button>
          </>
        }
      >
        <div className="text-[12.5px] text-ink-secondary">
          删除后将立即清除本地 DPAPI 加密代理记录，已绑定该线路的窗口将保持原代理快照。
        </div>
      </Dialog>
    </div>
  );
};
