import { Activity, Plus, RefreshCw, Search, Sparkles, Upload } from 'lucide-react';
import { cn } from '../../lib/cn';
import { COUNTRY_NAMES } from '../../theme/tokens';
import { CountryFlagCircle } from '../../components/BrandLogo';
import { Button, Input, Select } from '../../components/ui';
import type { ProxyModel } from './useProxyModel';

export function ProxyToolbar({ model }: { model: ProxyModel }) {
  const {
    probeProgress,
    search,
    setSearch,
    groupFilter,
    setGroupFilter,
    countryFilter,
    setCountryFilter,
    healthFilter,
    setHealthFilter,
    setCurrentPage,
    probing,
    dedupBusy,
    localNet,
    localProbing,
    setBatchOpen,
    routes,
    countryOptions,
    failedRouteIds,
    groupCounts,
    duplicateEstimate,
    handleDeduplicate,
    handleProbe,
    handleProbeLocal,
    openSingleModal,
  } = model;


  return (
    <>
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
    </>
  );
}
