import {
  ChevronLeft,
  ChevronRight,
  Compass,
  Edit3,
  ExternalLink,
  Globe,
  Plus,
  Search,
  ShieldCheck,
  Trash2,
  Upload,
} from 'lucide-react';
import { api } from '../../api/client';
import { cn } from '../../lib/cn';
import { COUNTRY_NAMES, formatProfileCode } from '../../theme/tokens';
import { CountryFlagCircle } from '../../components/BrandLogo';
import { LumaEmptyState } from '../../components/LumaEmptyState';
import { Badge, Button, Checkbox, Popover, Select, toast } from '../../components/ui';
import type { ProxyModel } from './useProxyModel';

export function ProxyTable({ model }: { model: ProxyModel }) {
  const {
    setInspectorProfileId,
    setPage,
    refreshState,
    setSearch,
    setGroupFilter,
    setCountryFilter,
    setHealthFilter,
    setCurrentPage,
    pageSize,
    setPageSize,
    boundPopoverRouteId,
    setBoundPopoverRouteId,
    setDeleteTarget,
    setBatchOpen,
    routes,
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
    handleProbe,
    openSingleModal,
  } = model;


  return (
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
  );
}
