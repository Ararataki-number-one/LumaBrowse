import {
  Bookmark,
  Columns3,
  Layers,
  LayoutGrid,
  LayoutList,
  Pin,
  RefreshCw,
  Trash2,
  X,
  Zap,
} from 'lucide-react';
import { DropdownMenu } from '../../components/WindowControls';
import { cn } from '../../lib/cn';

import {
  Button,
  Checkbox,
  Popover,
  SegmentedTabs,
  Separator,
  Switch,
  Tooltip,
  toast,
} from '../../components/ui';

import { StatusTab } from './preferences';
import { type WindowsPageModel } from './useWindowsPageModel';

export function Toolbar({ model }: { model: WindowsPageModel }) {
  const {
    setSelectedProfileIds,
    savePreferences,
    refreshState,
    statusTab,
    setStatusTab,
    viewMode,
    pinRunning,
    setCurrentPage,
    colSettingsOpen,
    setColSettingsOpen,
    setEmptyTrashOpen,
    setLocalWidths,
    prefs,
    savedFilters,
    virtualAllMode,
    hiddenCols,
    counts,
    handleApplySavedFilter,
    handleDeleteSavedFilter,
    isSavedFilterActive,
    handleQuickCreate,
    toggleViewMode,
    togglePinRunning,
    arrangeMenuItems,
    toggleableColumns,
    toggleColumnVisibility,
    compactView,
  } = model;
  return (
    <>
      {/* Layer 1: Segmented Status Tabs + Saved Views + Compact Tool Strip */}
      <div className="flex flex-wrap items-center justify-between gap-2 shrink-0">
        <div className="flex flex-wrap items-center gap-2 min-w-0">
          <SegmentedTabs
            aria-label="窗口状态分组"
            value={statusTab}
            onValueChange={(v) => {
              setStatusTab(v as StatusTab);
              setSelectedProfileIds([]);
              setCurrentPage(1);
            }}
            items={[
              { value: 'all', label: '全部窗口', badge: counts.all, 'data-testid': 'tab-all' },
              {
                value: 'favorite',
                label: '收藏',
                badge: counts.favorite,
                'data-testid': 'tab-favorite',
              },
              {
                value: 'running',
                label: '已打开',
                badge: counts.running,
                'data-testid': 'tab-running',
              },
              { value: 'trash', label: '回收站', badge: counts.trash, 'data-testid': 'tab-trash' },
            ]}
          />

          {savedFilters.length > 0 && (
            <div data-testid="saved-filters-bar" className="flex flex-wrap items-center gap-1">
              {savedFilters.map((sf) => {
                const active = isSavedFilterActive(sf);
                return (
                  <span
                    key={sf.name}
                    role="button"
                    tabIndex={0}
                    data-testid={`saved-filter-pill-${sf.name}`}
                    onClick={() => handleApplySavedFilter(sf)}
                    onKeyDown={(e) => {
                      if (e.key === 'Enter' || e.key === ' ') handleApplySavedFilter(sf);
                    }}
                    className={cn(
                      'inline-flex h-6 items-center gap-1 rounded-[7px] border px-2 text-[11.5px] font-medium cursor-pointer transition-colors',
                      active
                        ? 'bg-accent-soft border-accent/35 text-accent'
                        : 'bg-subtle border-hairline text-ink-secondary hover:bg-hover hover:text-ink'
                    )}
                  >
                    <Bookmark className="h-3 w-3 shrink-0" />
                    <span className="max-w-[96px] truncate">{sf.name}</span>
                    <button
                      type="button"
                      aria-label={`删除视图 ${sf.name}`}
                      data-testid={`saved-filter-delete-${sf.name}`}
                      onClick={(e) => {
                        e.stopPropagation();
                        void handleDeleteSavedFilter(sf.name);
                      }}
                      className="inline-flex opacity-65 hover:opacity-100 cursor-pointer"
                    >
                      <X className="h-2.5 w-2.5" />
                    </button>
                  </span>
                );
              })}
            </div>
          )}
        </div>

        <div className="flex flex-wrap items-center gap-1.5 shrink-0">
          {statusTab !== 'trash' && (
            <Button
              size="sm"
              variant="secondary"
              data-testid="quick-create-btn"
              onClick={handleQuickCreate}
            >
              <Zap className="h-3.5 w-3.5 text-accent" />
              <span>快速创建</span>
            </Button>
          )}
          {statusTab === 'trash' && counts.trash > 0 && (
            <Button
              size="sm"
              variant="danger-outline"
              data-testid="empty-trash-btn"
              onClick={() => setEmptyTrashOpen(true)}
            >
              <Trash2 className="h-3.5 w-3.5" />
              <span>清空回收站</span>
            </Button>
          )}
          {statusTab !== 'trash' && (
            <>
              <Tooltip
                content={
                  compactView
                    ? '当前为简洁视图（点击切换为详细多列视图）'
                    : '切换为简洁视图（仅显示名称、操作与代理状态）'
                }
              >
                <Button
                  size="sm"
                  variant={compactView ? 'soft' : 'outline'}
                  data-testid="table-view-mode-toggle"
                  data-view-mode={viewMode}
                  onClick={toggleViewMode}
                >
                  <LayoutList className="h-3.5 w-3.5" />
                  <span className="hidden lg:inline">{compactView ? '简洁' : '详细'}</span>
                </Button>
              </Tooltip>
              <Tooltip
                content={
                  pinRunning ? '已开启运行中置顶（点击关闭）' : '开启后所有运行中窗口自动排在列表最顶部'
                }
              >
                <Button
                  size="sm"
                  variant={pinRunning ? 'soft' : 'outline'}
                  data-testid="pin-running-toggle"
                  data-pinned={pinRunning ? '1' : '0'}
                  onClick={togglePinRunning}
                >
                  <Pin className="h-3.5 w-3.5" />
                  <span className="hidden xl:inline">运行置顶</span>
                </Button>
              </Tooltip>
            </>
          )}
          <DropdownMenu
            items={arrangeMenuItems}
            trigger={
              <Button size="sm" variant="outline" aria-label="排列运行窗口">
                <LayoutGrid className="h-3.5 w-3.5" />
                <span className="hidden lg:inline">排列</span>
              </Button>
            }
          />
          <Popover
            open={colSettingsOpen}
            onOpenChange={setColSettingsOpen}
            align="end"
            trigger={
              <Button size="sm" variant="outline" aria-label="列设置">
                <Columns3 className="h-3.5 w-3.5" />
                <span className="hidden xl:inline">列设置</span>
              </Button>
            }
            content={colSettingsOpen &&
              <div className="w-[186px] flex flex-col gap-2">
                <div className="text-[12px] font-semibold text-ink">自定义列表列与密度</div>
                <div className="flex flex-col gap-1.5">
                  {toggleableColumns.map((col) => (
                    <label
                      key={col.key}
                      className="flex items-center gap-2 text-[12.5px] text-ink-secondary cursor-pointer select-none"
                    >
                      <Checkbox
                        checked={!hiddenCols.has(col.key)}
                        onCheckedChange={() => toggleColumnVisibility(col.key)}
                      />
                      <span>{col.label}</span>
                    </label>
                  ))}
                </div>
                <Separator />
                <div className="flex items-center justify-between text-[12px] text-ink-secondary">
                  <span>紧凑行高</span>
                  <Switch
                    size="sm"
                    aria-label="切换紧凑行高"
                    checked={Boolean(prefs?.compact)}
                    onCheckedChange={(v) => void savePreferences({ compact: v })}
                  />
                </div>
                <Button
                  size="xs"
                  variant="outline"
                  className="w-full"
                  onClick={() => {
                    setLocalWidths({});
                    void savePreferences({ columnWidths: {} });
                    toast.success('已重置全部列宽');
                  }}
                >
                  重置全部列宽
                </Button>
              </div>
            }
          />
          <Tooltip
            content={
              virtualAllMode
                ? '当前已开启全量连续滚动（点击切回分页）'
                : '启用 1,000+ 窗口全量虚拟滚动模式'
            }
          >
            <Button
              size="sm"
              variant={virtualAllMode ? 'soft' : 'outline'}
              data-testid="virtual-scroll-toggle"
              onClick={() => void savePreferences({ perPage: virtualAllMode ? 20 : 0 })}
            >
              <Layers className="h-3.5 w-3.5" />
              <span className="hidden lg:inline">{virtualAllMode ? '虚拟滚动中' : '虚拟滚动'}</span>
            </Button>
          </Tooltip>
          <Tooltip content="刷新实时状态">
            <Button
              size="icon-sm"
              variant="outline"
              aria-label="刷新实时状态"
              onClick={() => void refreshState()}
            >
              <RefreshCw className="h-3.5 w-3.5" />
            </Button>
          </Tooltip>
        </div>
      </div>
    </>
  );
}
