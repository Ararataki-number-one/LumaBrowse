import { guardAction } from '../../runtime/actions';
import { FolderKanban, RefreshCw, Trash2 } from 'lucide-react';
import { cn } from '../../lib/cn';
import { Button, Dialog, Input, Separator, toast } from '../../components/ui';
import type { ProxyModel } from './useProxyModel';

export function ProxyBulkActions({ model }: { model: ProxyModel }) {
  const {
    sidebarCollapsed,
    optimisticDeleteRoutes,
    anyDialogOpen,
    selectedIds,
    setSelectedIds,
    probing,
    batchGroupOpen,
    setBatchGroupOpen,
    batchGroupValue,
    setBatchGroupValue,
    deleteTarget,
    setDeleteTarget,
    groupCounts,
    handleBatchGroupSave,
    handleProbe,
  } = model;


  return (
    <>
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
              onClick={guardAction(async () => {
                if (!deleteTarget) return;
                const ids = deleteTarget.ids;
                setDeleteTarget(null);
                await optimisticDeleteRoutes(ids);
                setSelectedIds((prev) => prev.filter((id) => !ids.includes(id)));
                toast.success('已删除所选代理线路');
              })}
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
    </>
  );
}
