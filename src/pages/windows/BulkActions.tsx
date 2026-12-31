import { guardAction } from '../../runtime/actions';
import {
  Activity,
  Bookmark,
  GitCompareArrows,
  Globe,
  Play,
  RotateCcw,
  Square,
  Tag as TagIcon,
  Trash2,
} from 'lucide-react';
import { api } from '../../api/client';
import { cn } from '../../lib/cn';

import { Button, Separator, toast, useAnyDialogOpen } from '../../components/ui';
import { useAppStore } from '../../store/useAppStore';

import { type WindowsPageModel } from './useWindowsPageModel';

export function BulkActions({ model }: { model: WindowsPageModel }) {
  const sidebarCollapsed = useAppStore((s) => s.sidebarCollapsed);
  const anyDialogOpen = useAnyDialogOpen();
  const {
    selectedProfileIds,
    setSelectedProfileIds,
    refreshState,
    optimisticRestoreProfiles,
    statusTab,
    bulkProbeBusy,
    setBulkProbeBusy,
    setProxyModalIds,
    setSelectedRouteIds,
    setBatchModalOpen,
    setComparePair,
    setBulkBookmarksOpen,
    selectedBoundRouteIds,
    handleBatchOpen,
    handleBatchClose,
    requestDeleteProfiles,
  } = model;
  return (
    <>
      {/* Frosted Glass Floating Dock Bulk Action Bar (centered over <main>, auto-hidden when ANY Dialog is open) */}
      {!anyDialogOpen && (
        <div
          data-testid="bulk-action-bar"
          className={cn(
            'luma-bulk-bar luma-glass-dock fixed bottom-[68px] z-[1050] -translate-x-1/2 flex flex-nowrap items-center gap-1.5 rounded-[13px] border border-strong px-3 py-1.5 max-w-[calc(100vw-240px)] overflow-x-auto transition-[left] duration-180 ease-[var(--luma-ease)]',
            sidebarCollapsed ? 'left-[calc(50%+30px)]' : 'left-[calc(50%+107px)]'
          )}
        >
          <span className="tabular-nums px-1 text-[12.5px] font-semibold text-ink whitespace-nowrap">
            已选 {selectedProfileIds.length} 项
          </span>
          <Separator orientation="vertical" />
          {statusTab === 'trash' ? (
            <>
              <Button
                size="xs"
                variant="primary"
                onClick={guardAction(async () => {
                  await optimisticRestoreProfiles(selectedProfileIds);
                  toast.success('已批量恢复所选窗口');
                })}
              >
                <RotateCcw className="h-3 w-3" />
                <span>批量恢复</span>
              </Button>
              <Button
                size="xs"
                variant="danger-outline"
                onClick={() => requestDeleteProfiles(selectedProfileIds, true)}
              >
                <Trash2 className="h-3 w-3" />
                <span>彻底删除</span>
              </Button>
            </>
          ) : (
            <>
              <Button size="xs" variant="primary" onClick={() => void handleBatchOpen()}>
                <Play className="h-3 w-3" />
                <span>批量打开</span>
              </Button>
              <Button size="xs" variant="outline" onClick={() => void handleBatchClose()}>
                <Square className="h-2.5 w-2.5" />
                <span>批量关闭</span>
              </Button>
              {selectedProfileIds.length === 2 && (
                <Button
                  size="xs"
                  variant="outline"
                  data-testid="bulk-compare-fp-btn"
                  className="border-accent/40 text-accent hover:bg-accent-soft"
                  onClick={() => setComparePair([selectedProfileIds[0], selectedProfileIds[1]])}
                >
                  <GitCompareArrows className="h-3 w-3" />
                  <span>对比指纹</span>
                </Button>
              )}
              <Button
                size="xs"
                variant="outline"
                data-testid="bulk-assign-proxy-btn"
                onClick={() => {
                  setProxyModalIds([...selectedProfileIds]);
                  setSelectedRouteIds([]);
                }}
              >
                <Globe className="h-3 w-3" />
                <span>分配代理</span>
              </Button>
              <Button
                size="xs"
                variant="outline"
                data-testid="bulk-probe-proxies-btn"
                loading={bulkProbeBusy}
                disabled={selectedBoundRouteIds.length === 0}
                onClick={async () => {
                  setBulkProbeBusy(true);
                  try {
                    const res = await api.probeProxies(selectedBoundRouteIds);
                    const okCnt = (res || []).filter((x) => x.ok).length;
                    await refreshState();
                    toast.success(
                      `所选 ${selectedBoundRouteIds.length} 条代理测速完成：${okCnt} 条可用`
                    );
                  } catch (e) {
                    toast.error(String(e));
                  } finally {
                    setBulkProbeBusy(false);
                  }
                }}
              >
                <Activity className="h-3 w-3" />
                <span>
                  测速代理
                  {selectedBoundRouteIds.length > 0 ? ` (${selectedBoundRouteIds.length})` : ''}
                </span>
              </Button>
              <Button
                size="xs"
                variant="outline"
                data-testid="bulk-edit-btn"
                onClick={() => setBatchModalOpen(true)}
              >
                <TagIcon className="h-3 w-3" />
                <span>批量改属性</span>
              </Button>
              <Button
                size="xs"
                variant="outline"
                data-testid="bulk-bookmarks-btn"
                onClick={() => setBulkBookmarksOpen(true)}
              >
                <Bookmark className="h-3 w-3" />
                <span>批量书签</span>
              </Button>
              <Button
                size="xs"
                variant="danger-outline"
                onClick={() => requestDeleteProfiles(selectedProfileIds, false)}
              >
                <Trash2 className="h-3 w-3" />
                <span>移入回收站</span>
              </Button>
            </>
          )}
          <Button size="xs" variant="ghost" onClick={() => setSelectedProfileIds([])}>
            取消
          </Button>
        </div>
      )}
    </>
  );
}
