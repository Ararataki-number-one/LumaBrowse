import { Bookmark, Filter, Search, X } from 'lucide-react';
import { Select } from '../../components/WindowControls';
import { cn } from '../../lib/cn';
import { getProfileColorDot } from '../../theme/tokens';

import { Button, Input, Popover, Separator } from '../../components/ui';

import { COLOR_SELECT_OPTIONS, KERNEL_SELECT_OPTIONS } from './options';
import { SORT_LABELS, SortField } from './preferences';
import { type WindowsPageModel } from './useWindowsPageModel';

export function Filters({ model }: { model: WindowsPageModel }) {
  const {
    activeProjectFilter,
    setActiveProjectFilter,
    statusTab,
    filterPopoverOpen,
    setFilterPopoverOpen,
    setCurrentPage,
    search,
    setSearch,
    tagFilter,
    setTagFilter,
    kernelFilter,
    setKernelFilter,
    colorFilter,
    setColorFilter,
    quickFilter,
    setQuickFilter,
    sortField,
    sortDir,
    updateSort,
    saveFilterOpen,
    setSaveFilterOpen,
    filterNameInput,
    setFilterNameInput,
    qfCounts,
    hasActiveFilters,
    resetAllFilters,
    tagSelectOptions,
    projectSelectOptions,
    handleSaveFilterView,
    popoverFilterCount,
  } = model;
  return (
    <>
      {/* Layer 2: Single Crisp Edge Control Row (Search + Project + Aggregated Filter Popover + Inline Alerts + Sort) */}
      <div className="flex flex-wrap items-center gap-1.5 shrink-0">
        <Input
          size="sm"
          clearable
          data-testid="windows-search-input"
          leading={<Search className="h-3.5 w-3.5" />}
          placeholder="搜索窗口名称、编号、备注或标签..."
          containerClassName="w-[216px] sm:w-[244px]"
          value={search}
          onChange={(e) => {
            setSearch(e.target.value);
            setCurrentPage(1);
          }}
        />
        <Select
          size="sm"
          allowClear
          placeholder="全部项目"
          aria-label="按项目筛选"
          className="w-[132px]"
          value={
            activeProjectFilter === null
              ? null
              : activeProjectFilter === ''
                ? '__default__'
                : activeProjectFilter
          }
          onValueChange={(v) => {
            setActiveProjectFilter(v === null ? null : v === '__default__' ? '' : v);
            setCurrentPage(1);
          }}
          options={projectSelectOptions}
        />

        {statusTab !== 'trash' && (
          <Popover
            open={filterPopoverOpen}
            onOpenChange={setFilterPopoverOpen}
            align="start"
            trigger={
              <Button
                size="sm"
                variant={popoverFilterCount > 0 ? 'soft' : 'outline'}
                data-testid="filter-popover-btn"
              >
                <Filter className="h-3.5 w-3.5" />
                <span>筛选{popoverFilterCount > 0 ? ` (${popoverFilterCount})` : ''}</span>
              </Button>
            }
            content={
              <div
                data-testid="filter-popover-panel"
                className="w-[336px] flex flex-col gap-3"
                onClick={(e) => e.stopPropagation()}
              >
                <div className="flex items-center justify-between">
                  <span className="text-[12.5px] font-semibold text-ink">多维筛选</span>
                  {hasActiveFilters && (
                    <button
                      type="button"
                      onClick={() => {
                        resetAllFilters();
                        setFilterPopoverOpen(false);
                      }}
                      className="text-[11.5px] text-accent hover:underline cursor-pointer"
                    >
                      清空全部
                    </button>
                  )}
                </div>

                <div className="grid grid-cols-3 gap-2">
                  <div className="flex flex-col gap-1">
                    <span className="text-[11px] text-ink-muted">标签</span>
                    <Select
                      size="sm"
                      allowClear
                      placeholder="全部标签"
                      aria-label="按标签筛选"
                      className="w-full"
                      value={tagFilter || null}
                      onValueChange={(v) => {
                        setTagFilter(v || '');
                        setCurrentPage(1);
                      }}
                      options={tagSelectOptions}
                    />
                  </div>
                  <div className="flex flex-col gap-1">
                    <span className="text-[11px] text-ink-muted">内核</span>
                    <Select
                      size="sm"
                      allowClear
                      placeholder="全部内核"
                      aria-label="按内核筛选"
                      className="w-full"
                      value={kernelFilter || null}
                      onValueChange={(v) => {
                        setKernelFilter(v || '');
                        setCurrentPage(1);
                      }}
                      options={KERNEL_SELECT_OPTIONS}
                    />
                  </div>
                  <div className="flex flex-col gap-1">
                    <span className="text-[11px] text-ink-muted">色标</span>
                    <Select
                      size="sm"
                      allowClear
                      data-testid="color-filter-select"
                      placeholder="全部色标"
                      aria-label="按色标筛选"
                      className="w-full"
                      value={colorFilter !== null ? String(colorFilter) : null}
                      onValueChange={(v) => {
                        setColorFilter(v ? Number(v) : null);
                        setCurrentPage(1);
                      }}
                      options={COLOR_SELECT_OPTIONS}
                    />
                  </div>
                </div>

                <Separator />

                <div className="flex flex-col gap-1.5">
                  <span className="text-[11px] text-ink-muted">快捷状态</span>
                  <div data-testid="quick-filter-bar" className="flex flex-wrap items-center gap-1.5">
                    {(
                      [
                        {
                          key: 'running',
                          label: '运行中',
                          count: qfCounts.running,
                          dot: qfCounts.running > 0,
                        },
                        { key: 'direct', label: '无代理直连', count: qfCounts.direct },
                        {
                          key: 'proxy_err',
                          label: '代理异常',
                          count: qfCounts.proxy_err,
                          danger: qfCounts.proxy_err > 0,
                        },
                        { key: 'today', label: '今日打开', count: qfCounts.today },
                        { key: 'favorite', label: '已标星', count: qfCounts.favorite },
                      ] as const
                    ).map((chip) => {
                      const active = quickFilter === chip.key;
                      const isWarn = 'danger' in chip && chip.danger;
                      return (
                        <button
                          key={chip.key}
                          type="button"
                          data-testid={`qf-chip-${chip.key}`}
                          data-active={active ? '1' : '0'}
                          onClick={() => {
                            setCurrentPage(1);
                            setQuickFilter((cur) => (cur === chip.key ? '' : chip.key));
                          }}
                          className={cn(
                            'inline-flex h-6 items-center gap-1.5 rounded-full border px-2.5 text-[11.5px] font-medium transition-colors cursor-pointer select-none',
                            active
                              ? 'bg-accent-soft border-accent/35 text-accent'
                              : isWarn
                                ? 'bg-danger-soft/75 border-danger/35 text-danger hover:bg-danger-soft'
                                : 'bg-subtle border-hairline text-ink-secondary hover:bg-hover hover:text-ink'
                          )}
                        >
                          {'dot' in chip && chip.dot && (
                            <span className="h-1.5 w-1.5 rounded-full bg-success" />
                          )}
                          <span>{chip.label}</span>
                          <span className="tabular-nums opacity-75">{chip.count}</span>
                        </button>
                      );
                    })}
                  </div>
                </div>
              </div>
            }
          />
        )}

        {/* Inline alert chip when broken proxies exist */}
        {statusTab !== 'trash' && qfCounts.proxy_err > 0 && quickFilter !== 'proxy_err' && (
          <button
            type="button"
            data-testid="inline-proxy-err-chip"
            onClick={() => {
              setCurrentPage(1);
              setQuickFilter('proxy_err');
            }}
            className="inline-flex h-7 items-center gap-1.5 rounded-[7px] bg-danger-soft border border-danger/35 px-2 text-[11.5px] font-semibold text-danger hover:brightness-95 transition-all cursor-pointer tabular-nums"
          >
            <span className="h-1.5 w-1.5 rounded-full bg-danger" />
            <span>代理异常 {qfCounts.proxy_err}</span>
          </button>
        )}

        {/* Inline removable active filter pills */}
        {statusTab !== 'trash' && hasActiveFilters && (
          <div className="flex flex-wrap items-center gap-1">
            {quickFilter && (
              <span
                data-testid="active-filter-quick"
                className="inline-flex h-6 items-center gap-1 rounded-[6px] bg-accent-soft px-2 text-[11px] font-medium text-accent"
              >
                {quickFilter === 'running'
                  ? '状态:运行中'
                  : quickFilter === 'direct'
                    ? '状态:直连'
                    : quickFilter === 'proxy_err'
                      ? '状态:代理异常'
                      : quickFilter === 'today'
                        ? '状态:今日打开'
                        : '状态:已标星'}
                <button
                  type="button"
                  aria-label="清除状态筛选"
                  onClick={() => setQuickFilter('')}
                  className="cursor-pointer"
                >
                  <X className="h-2.5 w-2.5" />
                </button>
              </span>
            )}
            {activeProjectFilter !== null && (
              <span
                data-testid="active-filter-project"
                className="inline-flex h-6 items-center gap-1 rounded-[6px] bg-accent-soft px-2 text-[11px] font-medium text-accent"
              >
                项目:{activeProjectFilter || '默认项目'}
                <button
                  type="button"
                  aria-label="清除项目筛选"
                  onClick={() => setActiveProjectFilter(null)}
                  className="cursor-pointer"
                >
                  <X className="h-2.5 w-2.5" />
                </button>
              </span>
            )}
            {tagFilter && (
              <span
                data-testid="active-filter-tag"
                className="inline-flex h-6 items-center gap-1 rounded-[6px] bg-accent-soft px-2 text-[11px] font-medium text-accent"
              >
                标签:{tagFilter}
                <button
                  type="button"
                  aria-label="清除标签筛选"
                  onClick={() => setTagFilter('')}
                  className="cursor-pointer"
                >
                  <X className="h-2.5 w-2.5" />
                </button>
              </span>
            )}
            {kernelFilter && (
              <span
                data-testid="active-filter-kernel"
                className="inline-flex h-6 items-center gap-1 rounded-[6px] bg-accent-soft px-2 text-[11px] font-medium text-accent"
              >
                内核:{kernelFilter}
                <button
                  type="button"
                  aria-label="清除内核筛选"
                  onClick={() => setKernelFilter('')}
                  className="cursor-pointer"
                >
                  <X className="h-2.5 w-2.5" />
                </button>
              </span>
            )}
            {colorFilter !== null && (
              <span
                data-testid="active-filter-color"
                className="inline-flex h-6 items-center gap-1 rounded-[6px] bg-accent-soft px-2 text-[11px] font-medium text-accent"
              >
                色标:{getProfileColorDot(colorFilter).label}
                <button
                  type="button"
                  aria-label="清除色标筛选"
                  onClick={() => setColorFilter(null)}
                  className="cursor-pointer"
                >
                  <X className="h-2.5 w-2.5" />
                </button>
              </span>
            )}
            {search.trim() && (
              <span
                data-testid="active-filter-search"
                className="inline-flex h-6 items-center gap-1 rounded-[6px] bg-accent-soft px-2 text-[11px] font-medium text-accent"
              >
                搜:{search.trim()}
                <button
                  type="button"
                  aria-label="清除搜索关键词"
                  onClick={() => setSearch('')}
                  className="cursor-pointer"
                >
                  <X className="h-2.5 w-2.5" />
                </button>
              </span>
            )}
            <Popover
              open={saveFilterOpen}
              onOpenChange={setSaveFilterOpen}
              align="start"
              trigger={
                <Button size="xs" variant="outline" data-testid="save-filter-btn">
                  <Bookmark className="h-3 w-3" />
                  <span>保存筛选</span>
                </Button>
              }
              content={
                <div className="flex items-center gap-1.5 w-[238px]">
                  <Input
                    size="sm"
                    autoFocus
                    data-testid="save-filter-name-input"
                    placeholder="输入筛选视图名称"
                    value={filterNameInput}
                    onChange={(e) => setFilterNameInput(e.target.value)}
                    onKeyDown={(e) => {
                      if (e.key === 'Enter') void handleSaveFilterView();
                    }}
                  />
                  <Button size="sm" variant="primary" onClick={() => void handleSaveFilterView()}>
                    保存
                  </Button>
                </div>
              }
            />
            <button
              type="button"
              data-testid="reset-all-filters-btn"
              onClick={resetAllFilters}
              className="text-[11.5px] font-medium text-ink-secondary hover:text-accent underline-offset-2 hover:underline px-1 cursor-pointer"
            >
              重置筛选
            </button>
          </div>
        )}

        {/* Right-aligned Sort Control (+ Save Filter when sort-only is active) */}
        <div className="ml-auto flex items-center gap-1.5">
          {statusTab !== 'trash' && !hasActiveFilters && sortField !== 'default' && (
            <Popover
              open={saveFilterOpen}
              onOpenChange={setSaveFilterOpen}
              align="end"
              trigger={
                <Button size="xs" variant="outline" data-testid="save-filter-btn">
                  <Bookmark className="h-3 w-3" />
                  <span>保存视图</span>
                </Button>
              }
              content={
                <div className="flex items-center gap-1.5 w-[238px]">
                  <Input
                    size="sm"
                    autoFocus
                    data-testid="save-filter-name-input"
                    placeholder="输入筛选视图名称"
                    value={filterNameInput}
                    onChange={(e) => setFilterNameInput(e.target.value)}
                    onKeyDown={(e) => {
                      if (e.key === 'Enter') void handleSaveFilterView();
                    }}
                  />
                  <Button size="sm" variant="primary" onClick={() => void handleSaveFilterView()}>
                    保存
                  </Button>
                </div>
              }
            />
          )}
          {sortField !== 'default' && (
            <button
              type="button"
              data-testid="sort-reset-default-btn"
              title="点击恢复自定义拖拽顺序"
              onClick={() => updateSort({ field: 'default', dir: 'asc' })}
              className="inline-flex h-6 items-center gap-1 rounded-[6px] bg-accent-soft border border-accent/30 px-2 text-[11px] font-medium text-accent hover:brightness-95 cursor-pointer"
            >
              <span>
                {SORT_LABELS[sortField]} {sortDir === 'asc' ? '↑' : '↓'}
              </span>
              <X className="h-3 w-3" />
            </button>
          )}
          <Select
            size="sm"
            aria-label="排序方式"
            data-testid="sort-field-select"
            className="w-[108px]"
            value={sortField}
            onValueChange={(v) => {
              if (!v) return;
              updateSort({
                field: v as SortField,
                dir: v === 'lastUsed' || v === 'created' ? 'desc' : 'asc',
              });
            }}
            options={[
              { value: 'default', label: '默认拖拽序' },
              { value: 'id', label: '按编号排序' },
              { value: 'name', label: '按名称排序' },
              { value: 'lastUsed', label: '按最后打开' },
              { value: 'created', label: '按创建时间' },
            ]}
          />
        </div>
      </div>
    </>
  );
}
