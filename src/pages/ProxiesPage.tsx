import React, { useDeferredValue, useEffect, useMemo, useState } from 'react';
import {
  App as AntApp,
  Button,
  Input,
  Modal,
  Popconfirm,
  Popover,
  Progress,
  Select,
  Space,
  Table,
  Tag,
  Tooltip,
  type TableColumnsType,
} from 'antd';
import {
  Activity,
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
import { useAppStore } from '../store/useAppStore';
import { useBatchTaskStore } from '../store/useBatchTaskStore';
import { COUNTRY_NAMES, formatProfileCode } from '../theme/tokens';
import { CountryFlagCircle } from '../components/BrandLogo';
import { LumaEmptyState } from '../components/LumaEmptyState';

function extractProxyHostPort(display: string): string {
  if (!display) return '';
  const dotIdx = display.indexOf('·');
  const rest = dotIdx >= 0 ? display.slice(dotIdx + 1).trim() : display.trim();
  const spIdx = rest.indexOf(' ');
  return (spIdx >= 0 ? rest.slice(0, spIdx) : rest).toLowerCase();
}

export const ProxiesPage: React.FC = () => {
  const { message, modal } = AntApp.useApp();
  const {
    bootstrap,
    probeProgress,
    setInspectorProfileId,
    setPage,
    refreshState,
    optimisticSaveRoute,
    optimisticDeleteRoutes,
    optimisticBatchUpdateRouteGroup,
  } = useAppStore();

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
      if (groupFilter !== '__all__' && groupFilter !== '__ungrouped__' && (r.group || '').trim() !== groupFilter) {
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

  // Strict O(profiles + routes) single-pass reverse lookup index (eliminates O(R*P) scans at 1,000 profiles × 300 routes)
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

  const safePage = Math.min(currentPage, Math.max(1, Math.ceil(filteredRoutes.length / pageSize)));
  const pagedRoutes = useMemo(
    () => filteredRoutes.slice((safePage - 1) * pageSize, safePage * pageSize),
    [filteredRoutes, pageSize, safePage]
  );

  const handleDeduplicate = async () => {
    setDedupBusy(true);
    try {
      const res = await api.deduplicateRoutes();
      await refreshState();
      if (res && res.removed > 0) {
        message.success(
          `去重完成：已合并移除 ${res.removed} 条重复节点，保留 ${res.kept} 条最优线路（重绑 ${res.remappedProfiles} 个窗口）`
        );
      } else {
        message.info('当前代理池无重复节点');
      }
    } catch (e) {
      message.error(String(e));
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
      message.success(`已更新 ${n} 条代理的分组`);
    } catch (e) {
      message.error(String(e));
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
        detail: `可用 ${okCnt} / 异常 ${failCnt}`,
      });
      await refreshState();
      if (okCnt === 0) {
        message.error(`测速完成：0/${ids.length} 条代理连通，请检查线路地址或网络`);
      } else if (failCnt > 0) {
        message.warning(`测速完成：${okCnt}/${ids.length} 条代理连通（${failCnt} 条异常）`);
      } else {
        message.success(`测速完成：${okCnt}/${ids.length} 条代理全部连通`);
      }
    } catch (e) {
      batch.finishTask('proxy-probe', { ok: 0, failed: ids.length, cancelled: true, detail: String(e) });
      message.error(String(e));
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
        message.success(`本机出口 ${res.ip} (${res.country || res.countryCode})`);
      } else if (res?.error) {
        message.warning(res.error);
      }
    } catch (e) {
      message.error(String(e));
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
      message.warning('请输入代理名称');
      return;
    }
    if (!editingRoute && !routeAddr.trim()) {
      message.warning('请输入代理地址');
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
      message.success(editingRoute ? '已更新代理配置' : '已添加代理线路');
    } catch (e) {
      message.error(String(e));
    }
  };

  const handleBatchImport = async () => {
    if (!batchRaw.trim()) {
      message.warning('请粘贴至少一条代理记录');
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
      message.success(`已成功导入 ${count} 条代理 IP（凭据自动 DPAPI 加密）`);
    } catch (e) {
      message.error(String(e));
    } finally {
      setBatchBusy(false);
    }
  };

  const columns: TableColumnsType<RouteView> = [
    {
      title: '代理名称 / 分组',
      key: 'name',
      width: 184,
      render: (_, r) => (
        <div>
          <div style={{ fontWeight: 600 }}>{r.name}</div>
          {r.group && (
            <Tag style={{ marginTop: 3, marginBottom: 0, fontSize: 11 }}>{r.group}</Tag>
          )}
        </div>
      ),
    },
    {
      title: '代理协议与地址（脱敏展示）',
      key: 'address',
      width: 232,
      render: (_, r) => (
        <div style={{ display: 'flex', flexDirection: 'column', gap: 3 }}>
          <span className="tabular-nums" style={{ fontSize: 12.5, fontWeight: 500 }}>
            {r.addressDisplay}
          </span>
          <Space size={4}>
            <Tag color={r.scheme === 'socks5' ? 'purple' : 'blue'} style={{ margin: 0, fontSize: 11 }}>
              {r.scheme.toUpperCase()}
            </Tag>
            {r.hasAuth && (
              <Tag icon={<ShieldCheck size={10} />} color="green" style={{ margin: 0, fontSize: 11 }}>
                DPAPI 凭据保护
              </Tag>
            )}
          </Space>
        </div>
      ),
    },
    {
      title: '地区 / 出口 IP / 时区',
      key: 'geo',
      width: 212,
      render: (_, r) => (
        <div style={{ display: 'flex', alignItems: 'center', gap: 8 }}>
          {r.countryCode ? (
            <CountryFlagCircle code={r.countryCode} size={18} />
          ) : (
            <Globe size={16} color="var(--luma-text-muted)" />
          )}
          <div style={{ minWidth: 0 }}>
            <div style={{ fontSize: 12.5, fontWeight: 500 }}>
              {r.countryCode
                ? `${COUNTRY_NAMES[r.countryCode.toUpperCase()] || r.country || r.countryCode}${r.city ? ` · ${r.city}` : ''}`
                : '尚未探测地区'}
            </div>
            <div className="tabular-nums" style={{ fontSize: 11.5, color: 'var(--luma-text-muted)' }}>
              {r.lastIp ? `${r.lastIp}${r.timezone ? ` · ${r.timezone}` : ''}` : r.isp || '点击测速获取出口 IP'}
            </div>
          </div>
        </div>
      ),
    },
    {
      title: '连通延迟 / 历史波动',
      key: 'latency',
      width: 158,
      render: (_, r) => {
        const samples = r.recentLatencies ?? [];
        const validMax = Math.max(
          120,
          ...samples.filter((v) => v >= 0)
        );
        const sparkTip =
          samples.length > 0
            ? `最近 ${samples.length} 次探活：${samples
                .map((v, i) => `#${i + 1} ${v < 0 ? '失败' : `${v}ms`}`)
                .join(' · ')}`
            : '';

        const statusBadge = r.lastError ? (
          <Tag color="red" title={r.lastError} style={{ margin: 0 }}>
            异常
          </Tag>
        ) : r.lastLatencyMs !== null ? (
          <Tag
            color={r.lastLatencyMs < 150 ? 'green' : r.lastLatencyMs <= 400 ? 'orange' : 'red'}
            className="tabular-nums"
            style={{ margin: 0 }}
          >
            {r.lastLatencyMs} ms
          </Tag>
        ) : (
          <Tag style={{ margin: 0 }}>未检测</Tag>
        );

        return (
          <div style={{ display: 'flex', alignItems: 'center', gap: 7 }}>
            {statusBadge}
            {samples.length > 0 && (
              <div
                className="luma-sparkline"
                data-testid={`route-sparkline-${r.id}`}
                title={sparkTip}
                aria-label={sparkTip}
              >
                {samples.map((ms, idx) => {
                  const isErr = ms < 0;
                  const h = isErr
                    ? 14
                    : Math.max(4, Math.min(18, Math.round((ms / validMax) * 16) + 2));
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
        );
      },
    },
    {
      title: '已绑窗口',
      key: 'bound',
      width: 96,
      render: (_, r) => {
        const boundList = boundProfilesMap.get(r.id) ?? [];
        if (boundList.length === 0) {
          return (
            <span className="tabular-nums" style={{ color: 'var(--luma-text-muted)', fontSize: 12.5 }}>
              0
            </span>
          );
        }
        const boundTag = (
          <Tag
            color="blue"
            data-testid={`route-bound-btn-${r.id}`}
            className="tabular-nums"
            style={{ margin: 0, cursor: 'pointer', fontWeight: 600 }}
            onClick={() =>
              setBoundPopoverRouteId((cur) => (cur === r.id ? null : r.id))
            }
          >
            {boundList.length} 个窗口
          </Tag>
        );
        if (boundPopoverRouteId !== r.id) return boundTag;
        return (
          <Popover
            open
            onOpenChange={(open) => {
              if (!open) setBoundPopoverRouteId(null);
            }}
            trigger="click"
            placement="bottom"
            destroyOnHidden
            transitionName=""
            title={`绑定此线路的窗口 (${boundList.length})`}
            content={
              <div
                data-testid={`route-bound-popover-${r.id}`}
                style={{ width: 256, maxHeight: 220, overflowY: 'auto', display: 'flex', flexDirection: 'column', gap: 5 }}
              >
                {boundList.slice(0, 60).map((p) => (
                  <button
                    key={p.id}
                    type="button"
                    data-testid={`route-bound-jump-${p.id}`}
                    className="luma-context-menu-item"
                    style={{ justifyContent: 'space-between', padding: '5px 8px' }}
                    onClick={() => {
                      setBoundPopoverRouteId(null);
                      setPage('windows');
                      setInspectorProfileId(p.id, 'overview');
                    }}
                  >
                    <span style={{ overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap' }}>
                      <strong className="tabular-nums" style={{ color: 'var(--luma-accent)', marginRight: 6 }}>
                        {formatProfileCode(p.id)}
                      </strong>
                      {p.config.name}
                    </span>
                    <ExternalLink size={12} style={{ flexShrink: 0, opacity: 0.7 }} />
                  </button>
                ))}
              </div>
            }
          >
            {boundTag}
          </Popover>
        );
      },
    },
    {
      title: '操作',
      key: 'actions',
      width: 204,
      fixed: 'right',
      render: (_, r) => {
        const boundCnt = (boundProfilesMap.get(r.id) ?? []).length;
        const canSyncGeo = boundCnt > 0 && Boolean(r.timezone || r.countryCode);
        return (
          <Space size={4}>
            <Button size="small" onClick={() => void handleProbe([r.id])}>
              测速
            </Button>
            {canSyncGeo && (
              <Button
                size="small"
                type="primary"
                ghost
                title={`一键同步地区时区与语言至已绑定的 ${boundCnt} 个窗口`}
                data-testid={`sync-route-geo-${r.id}`}
                icon={<Compass size={12} />}
                onClick={async () => {
                  try {
                    const n = await api.syncRouteGeoToBoundProfiles(r.id);
                    await refreshState();
                    message.success(`已同步地区时区至 ${n} 个绑定窗口`);
                  } catch (e) {
                    message.error(String(e));
                  }
                }}
              >
                同步({boundCnt})
              </Button>
            )}
            <Button
              size="small"
              type="text"
              aria-label={`编辑代理 ${r.name}`}
              icon={<Edit3 size={13} />}
              onClick={() => openSingleModal(r)}
            />
            <Button
              size="small"
              type="text"
              danger
              aria-label={`删除代理 ${r.name}`}
              title={`删除代理「${r.name}」`}
              icon={<Trash2 size={13} />}
              onClick={() => {
                modal.confirm({
                  title: `删除代理「${r.name}」？`,
                  okText: '删除',
                  okButtonProps: { danger: true },
                  onOk: async () => {
                    await optimisticDeleteRoutes([r.id]);
                    message.success('已删除代理线路');
                  },
                });
              }}
            />
          </Space>
        );
      },
    },
  ];

  return (
    <div className="luma-page">
      <div
        className="luma-subtle-box"
        style={{
          padding: '10px 14px',
          marginBottom: 10,
          display: 'flex',
          alignItems: 'center',
          justifyContent: 'space-between',
          gap: 12,
          flexWrap: 'wrap',
          flexShrink: 0,
        }}
      >
        <div style={{ display: 'flex', alignItems: 'center', gap: 10 }}>
          <Activity size={16} color="var(--luma-accent)" />
          <span style={{ fontWeight: 600, fontSize: 13 }}>本机网络出口检测</span>
          {localNet?.ok ? (
            <Space size={6}>
              {localNet.countryCode && <CountryFlagCircle code={localNet.countryCode} size={15} />}
              <span className="tabular-nums" style={{ fontSize: 12.5 }}>
                {localNet.ip} · {localNet.country} {localNet.city} · {localNet.ms}ms
              </span>
            </Space>
          ) : (
            <span style={{ fontSize: 12, color: 'var(--luma-text-muted)' }}>
              点击右侧按钮检查当前本机直连出口 IP 与归属地
            </span>
          )}
        </div>
        <Button size="small" loading={localProbing} onClick={() => void handleProbeLocal()}>
          检测本机出口
        </Button>
      </div>

      {probeProgress && (
        <div style={{ marginBottom: 10, flexShrink: 0 }}>
          <Progress
            percent={Math.round((probeProgress.done / Math.max(1, probeProgress.total)) * 100)}
            size="small"
            format={() => `测速中 ${probeProgress.done}/${probeProgress.total}`}
          />
        </div>
      )}

      {/* Proxy Pool Group Pills Bar */}
      {routes.length > 0 && (
        <div
          data-testid="proxy-groups-bar"
          style={{
            display: 'flex',
            alignItems: 'center',
            gap: 6,
            flexWrap: 'wrap',
            marginBottom: 8,
            flexShrink: 0,
          }}
        >
          <span style={{ fontSize: 12, color: 'var(--luma-text-muted)' }}>分组：</span>
          <button
            type="button"
            data-testid="proxy-group-pill-all"
            className={`luma-preset-pill${groupFilter === '__all__' ? ' active' : ''}`}
            onClick={() => setGroupFilter('__all__')}
          >
            <span>全部 ({routes.length})</span>
          </button>
          {groupCounts.ungrouped > 0 && (
            <button
              type="button"
              data-testid="proxy-group-pill-ungrouped"
              className={`luma-preset-pill${groupFilter === '__ungrouped__' ? ' active' : ''}`}
              onClick={() => setGroupFilter('__ungrouped__')}
            >
              <span>未分组 ({groupCounts.ungrouped})</span>
            </button>
          )}
          {groupCounts.named.map(([grp, cnt]) => (
            <button
              key={grp}
              type="button"
              data-testid={`proxy-group-pill-${grp}`}
              className={`luma-preset-pill${groupFilter === grp ? ' active' : ''}`}
              onClick={() => setGroupFilter(grp)}
            >
              <span>
                {grp} ({cnt})
              </span>
            </button>
          ))}
        </div>
      )}

      <div className="luma-toolbar-row" style={{ paddingTop: 2 }}>
        <div className="luma-toolbar-group">
          <Button
            type="primary"
            icon={<Upload size={14} />}
            data-testid="proxy-batch-import-btn"
            onClick={() => setBatchOpen(true)}
          >
            智能批量导入
          </Button>
          <Button icon={<Plus size={14} />} onClick={() => openSingleModal()}>
            添加单条
          </Button>
          <Input
            allowClear
            prefix={<Search size={14} color="var(--luma-text-muted)" />}
            placeholder="搜索名称、地区、IP 或分组"
            style={{ width: 210 }}
            value={search}
            onChange={(e) => setSearch(e.target.value)}
          />
          <Select
            allowClear
            placeholder="按国家筛选"
            style={{ width: 124 }}
            value={countryFilter || undefined}
            onChange={(v) => setCountryFilter(v || '')}
            options={countryOptions.map((c) => ({
              value: c,
              label: `${COUNTRY_NAMES[c] || c} (${c})`,
            }))}
          />
          <Select
            allowClear
            data-testid="proxy-health-filter"
            placeholder="连通状态"
            style={{ width: 134 }}
            value={healthFilter || undefined}
            onChange={(v) => setHealthFilter(v || '')}
            options={[
              { value: 'ok', label: '连通正常' },
              { value: 'err', label: '仅看异常 / 超时' },
              { value: 'untested', label: '未检测' },
            ]}
          />
        </div>
        <div className="luma-toolbar-group">
          {routes.length > 1 && (
            <Button
              icon={<Sparkles size={13} />}
              data-testid="proxy-dedup-btn"
              loading={dedupBusy}
              type={duplicateEstimate > 0 ? 'primary' : 'default'}
              ghost={duplicateEstimate > 0}
              onClick={() => void handleDeduplicate()}
            >
              一键去重{duplicateEstimate > 0 ? ` (${duplicateEstimate})` : ''}
            </Button>
          )}
          {failedRouteIds.length > 0 && (
            <Button
              danger
              ghost
              data-testid="proxy-retry-failed-btn"
              icon={<RefreshCw size={13} />}
              loading={probing}
              onClick={() => void handleProbe(failedRouteIds)}
            >
              重试失败 ({failedRouteIds.length})
            </Button>
          )}
          <Button
            icon={<RefreshCw size={14} />}
            loading={probing}
            disabled={routes.length === 0}
            onClick={() => void handleProbe(routes.map((r) => r.id))}
          >
            并发测速全部
          </Button>
        </div>
      </div>

      <div className="luma-table-wrap">
        <Table<RouteView>
          rowKey="id"
          dataSource={pagedRoutes}
          columns={columns}
          rowSelection={{
            selectedRowKeys: selectedIds,
            onChange: (keys) => setSelectedIds(keys.map(String)),
          }}
          scroll={{ x: 'max-content' }}
          pagination={{
            current: safePage,
            pageSize,
            total: filteredRoutes.length,
            showSizeChanger: true,
            pageSizeOptions: ['20', '50', '100'],
            showTotal: (t) => `共 ${t} 条代理 IP`,
            onChange: (p, sz) => {
              setCurrentPage(p);
              if (sz && sz !== pageSize) setPageSize(sz);
            },
          }}
          locale={{
            emptyText:
              routes.length === 0 ? (
                <LumaEmptyState
                  testId="proxies-empty-state"
                  compact
                  icon={<Globe size={20} />}
                  title="代理池为空"
                  description="支持 HTTP / SOCKS5 多格式一键粘贴批量导入，账密自动由 Windows DPAPI 硬件级加密存储。"
                  ctaLabel="智能批量导入代理"
                  ctaIcon={<Upload size={14} />}
                  ctaTestId="proxies-empty-import-btn"
                  onCta={() => setBatchOpen(true)}
                  secondaryLabel="添加单条"
                  secondaryIcon={<Plus size={14} />}
                  onSecondary={() => openSingleModal()}
                />
              ) : (
                <LumaEmptyState
                  testId="proxies-empty-filtered"
                  compact
                  icon={<Search size={20} />}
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
              ),
          }}
        />
      </div>

      {routeModalOpen && (
      <Modal
        title={editingRoute ? `编辑代理「${editingRoute.name}」` : '添加代理 IP'}
        open
        onCancel={() => setRouteModalOpen(false)}
        onOk={() => void handleSaveSingle()}
        okText="保存"
      >
        <Space direction="vertical" style={{ width: '100%' }} size={10}>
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
        </Space>
      </Modal>
      )}

      {batchOpen && (
      <Modal
        title="智能多格式批量导入代理 IP"
        open
        onCancel={() => setBatchOpen(false)}
        onOk={() => void handleBatchImport()}
        confirmLoading={batchBusy}
        width={640}
        okText={`导入有效代理 (${parsedStats.valid})`}
      >
        <Space direction="vertical" style={{ width: '100%' }} size={10}>
          <Input
            placeholder="统一导入分组（可选，例如：北美住宅组）"
            value={batchGroup}
            onChange={(e) => setBatchGroup(e.target.value)}
          />
          <Input.TextArea
            rows={6}
            data-testid="proxy-batch-textarea"
            placeholder={`每行一条，自动识别以下常见格式：\nsocks5://user:pass@1.2.3.4:1080\nhttp://user:pass@host:8080\n1.2.3.4:1080:user:pass\nuser:pass@1.2.3.4:1080\n1.2.3.4:8080`}
            value={batchRaw}
            onChange={(e) => setBatchRaw(e.target.value)}
          />
          {parsedPreview.length > 0 && (
            <div
              className="luma-subtle-box"
              style={{ maxHeight: 205, overflowY: 'auto', padding: '8px 10px' }}
            >
              <div
                style={{
                  display: 'flex',
                  alignItems: 'center',
                  justifyContent: 'space-between',
                  flexWrap: 'wrap',
                  gap: 6,
                  marginBottom: 6,
                }}
              >
                <span style={{ fontSize: 12, fontWeight: 600 }}>实时解析预览</span>
                <Space size={5}>
                  <Tag color="green" style={{ margin: 0, fontSize: 11 }}>
                    有效 {parsedStats.valid}
                  </Tag>
                  {parsedStats.duplicate > 0 && (
                    <Tag color="orange" style={{ margin: 0, fontSize: 11 }}>
                      重复 {parsedStats.duplicate}
                    </Tag>
                  )}
                  {parsedStats.invalid > 0 && (
                    <Tag color="red" style={{ margin: 0, fontSize: 11 }}>
                      无效 {parsedStats.invalid}
                    </Tag>
                  )}
                </Space>
              </div>
              {parsedStats.annotated.map((item, idx) => (
                <div
                  key={idx}
                  style={{
                    display: 'flex',
                    alignItems: 'center',
                    justifyContent: 'space-between',
                    gap: 8,
                    padding: '4px 0',
                    borderBottom: '1px solid var(--luma-border)',
                    fontSize: 12,
                  }}
                >
                  <span
                    className="tabular-nums"
                    style={{ overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap' }}
                  >
                    {item.valid ? item.display : item.raw}
                  </span>
                  {item.valid ? (
                    item.duplicate ? (
                      <Tag color="orange" style={{ margin: 0 }}>
                        已存在/重复
                      </Tag>
                    ) : (
                      <Tag color="green" style={{ margin: 0 }}>
                        {item.scheme.toUpperCase()} {item.hasAuth ? '· 认证' : ''}
                      </Tag>
                    )
                  ) : (
                    <Tooltip title="请检查是否为 host:port、host:port:user:pass 或 protocol://user:pass@host:port">
                      <Tag color="red" style={{ margin: 0 }}>
                        {item.error || '格式无效'}
                      </Tag>
                    </Tooltip>
                  )}
                </div>
              ))}
            </div>
          )}
        </Space>
      </Modal>
      )}

      {selectedIds.length > 0 && (
        <div className="luma-bulk-bar" data-testid="proxy-bulk-bar">
          <span className="tabular-nums" style={{ fontWeight: 600, fontSize: 13 }}>
            已选 {selectedIds.length} 条代理
          </span>
          <Button
            size="small"
            type="primary"
            icon={<FolderKanban size={13} />}
            data-testid="proxy-batch-group-btn"
            onClick={() => setBatchGroupOpen(true)}
          >
            批量改分组
          </Button>
          <Button
            size="small"
            icon={<RefreshCw size={13} />}
            loading={probing}
            data-testid="proxy-bulk-probe-btn"
            onClick={() => void handleProbe(selectedIds)}
          >
            批量测速
          </Button>
          <Popconfirm
            title={`确认删除已选 ${selectedIds.length} 条代理？`}
            onConfirm={async () => {
              await optimisticDeleteRoutes(selectedIds);
              setSelectedIds([]);
              message.success('已批量删除所选代理');
            }}
          >
            <Button size="small" danger icon={<Trash2 size={13} />} data-testid="proxy-bulk-del-btn">
              批量删除
            </Button>
          </Popconfirm>
          <Button size="small" type="text" onClick={() => setSelectedIds([])}>
            取消
          </Button>
        </div>
      )}

      {batchGroupOpen && (
      <Modal
        title={`为已选 ${selectedIds.length} 条代理统一设置分组`}
        open
        transitionName=""
        onCancel={() => setBatchGroupOpen(false)}
        footer={
          <Space>
            <Button onClick={() => setBatchGroupOpen(false)}>取消</Button>
            <Button
              type="primary"
              data-testid="proxy-batch-group-confirm-btn"
              onClick={() => void handleBatchGroupSave()}
            >
              应用分组
            </Button>
          </Space>
        }
      >
        <div data-testid="proxy-batch-group-modal" style={{ display: 'flex', flexDirection: 'column', gap: 10 }}>
          <Input
            autoFocus
            data-testid="proxy-batch-group-input"
            placeholder="输入目标分组名（留空则移入未分组）"
            value={batchGroupValue}
            onChange={(e) => setBatchGroupValue(e.target.value)}
            onPressEnter={() => void handleBatchGroupSave()}
          />
          {groupCounts.named.length > 0 && (
            <div style={{ display: 'flex', alignItems: 'center', gap: 6, flexWrap: 'wrap' }}>
              <span style={{ fontSize: 12, color: 'var(--luma-text-muted)' }}>已有分组：</span>
              {groupCounts.named.map(([grp]) => (
                <button
                  key={grp}
                  type="button"
                  className={`luma-preset-pill${batchGroupValue === grp ? ' active' : ''}`}
                  onClick={() => setBatchGroupValue(grp)}
                >
                  {grp}
                </button>
              ))}
            </div>
          )}
        </div>
      </Modal>
      )}
    </div>
  );
};
