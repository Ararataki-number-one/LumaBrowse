import { Suspense, lazy } from 'react';

import { Button, Dialog } from '../../components/ui';

import { type WindowsPageModel } from './useWindowsPageModel';
const FingerprintCompareModal = lazy(() =>
  import('../../components/FingerprintCompareModal').then((m) => ({
    default: m.FingerprintCompareModal,
  }))
);
const BatchCloneModal = lazy(() =>
  import('../../components/BatchCloneModal').then((m) => ({ default: m.BatchCloneModal }))
);
const BulkBookmarksModal = lazy(() =>
  import('../../components/BulkBookmarksModal').then((m) => ({ default: m.BulkBookmarksModal }))
);
const CookieTransferModal = lazy(() =>
  import('../../components/CookieTransferModal').then((m) => ({ default: m.CookieTransferModal }))
);
const AssignProxyModal = lazy(() =>
  import('../../components/WindowsBatchModals').then((m) => ({ default: m.AssignProxyModal }))
);
const BatchEditModal = lazy(() =>
  import('../../components/WindowsBatchModals').then((m) => ({ default: m.BatchEditModal }))
);

export function Dialogs({ model }: { model: WindowsPageModel }) {
  const {
    bootstrap,
    selectedProfileIds,
    refreshState,
    proxyModalIds,
    setProxyModalIds,
    selectedRouteIds,
    setSelectedRouteIds,
    batchModalOpen,
    setBatchModalOpen,
    batchCloneSource,
    setBatchCloneSource,
    cookieTransferProfile,
    setCookieTransferProfile,
    comparePair,
    setComparePair,
    bulkBookmarksOpen,
    setBulkBookmarksOpen,
    emptyTrashOpen,
    setEmptyTrashOpen,
    emptyTrashBusy,
    deleteConfirm,
    setDeleteConfirm,
    deleteConfirmBusy,
    profiles,
    routes,
    runningMap,
    counts,
    allTagOptions,
    executeDeleteConfirm,
    handleEmptyTrashConfirm,
  } = model;
  return (
    <>
      {/* Lazy Modals */}
      {proxyModalIds && proxyModalIds.length > 0 && (
        <Suspense fallback={null}>
          <AssignProxyModal
            key={proxyModalIds.join(',')}
            profileIds={proxyModalIds}
            initialRouteIds={selectedRouteIds}
            isSingleRunning={proxyModalIds.length === 1 && runningMap.has(proxyModalIds[0])}
            routes={routes}
            onClose={() => {
              setProxyModalIds(null);
              setSelectedRouteIds([]);
            }}
            onSuccess={refreshState}
          />
        </Suspense>
      )}

      {batchModalOpen && (
        <Suspense fallback={null}>
          <BatchEditModal
            profileIds={selectedProfileIds}
            projects={bootstrap?.projects ?? []}
            allTagOptions={allTagOptions}
            onClose={() => setBatchModalOpen(false)}
            onSuccess={refreshState}
          />
        </Suspense>
      )}

      {batchCloneSource && (
        <Suspense fallback={null}>
          <BatchCloneModal
            key={batchCloneSource.id}
            sourceProfile={batchCloneSource}
            routes={routes}
            profiles={profiles}
            onClose={() => setBatchCloneSource(null)}
            onSuccess={refreshState}
          />
        </Suspense>
      )}

      {cookieTransferProfile && (
        <Suspense fallback={null}>
          <CookieTransferModal
            sourceProfile={cookieTransferProfile}
            allProfiles={profiles}
            runningMap={runningMap}
            onClose={() => setCookieTransferProfile(null)}
            onTransferred={() => void refreshState()}
          />
        </Suspense>
      )}

      {comparePair && (
        <Suspense fallback={null}>
          <FingerprintCompareModal
            profileAId={comparePair[0]}
            initialProfileBId={comparePair[1]}
            allProfiles={profiles}
            routes={routes}
            detectedEngines={bootstrap?.detectedEngines}
            onClose={() => setComparePair(null)}
            onDifferentiated={refreshState}
          />
        </Suspense>
      )}

      {bulkBookmarksOpen && (
        <Suspense fallback={null}>
          <BulkBookmarksModal
            open={bulkBookmarksOpen}
            profileIds={selectedProfileIds}
            onClose={() => setBulkBookmarksOpen(false)}
            onSuccess={refreshState}
          />
        </Suspense>
      )}

      {/* Confirm Trash / Permanent Delete Dialog */}
      <Dialog
        open={Boolean(deleteConfirm)}
        onOpenChange={(open) => {
          if (!open && !deleteConfirmBusy) setDeleteConfirm(null);
        }}
        width={440}
        data-testid="delete-confirm-dialog"
        title={
          deleteConfirm?.permanent
            ? `彻底删除 ${deleteConfirm.ids.length} 个窗口？`
            : `将 ${deleteConfirm?.ids.length ?? 0} 个窗口移入回收站？`
        }
        footer={
          <>
            <Button
              variant="outline"
              disabled={deleteConfirmBusy}
              onClick={() => setDeleteConfirm(null)}
            >
              取消
            </Button>
            <Button
              variant="danger"
              data-testid="delete-confirm-ok-btn"
              loading={deleteConfirmBusy}
              onClick={() => void executeDeleteConfirm()}
            >
              {deleteConfirm?.permanent ? '彻底删除并释放空间' : '移入回收站'}
            </Button>
          </>
        }
      >
        <div className="text-[13px] leading-relaxed text-ink-secondary">
          {deleteConfirm?.permanent
            ? '彻底删除会物理清除对应的独立浏览器会话目录与 Cookie 缓存，释放磁盘空间，操作不可恢复。'
            : '移入回收站后可随时一键恢复。'}
        </div>
      </Dialog>

      {/* Confirm Empty Trash Dialog */}
      <Dialog
        open={emptyTrashOpen}
        onOpenChange={(open) => {
          if (!open && !emptyTrashBusy) setEmptyTrashOpen(false);
        }}
        width={460}
        data-testid="empty-trash-modal"
        title={`清空回收站（共 ${counts.trash} 个窗口）？`}
        footer={
          <>
            <Button
              variant="outline"
              disabled={emptyTrashBusy}
              onClick={() => setEmptyTrashOpen(false)}
            >
              取消
            </Button>
            <Button
              variant="danger"
              data-testid="empty-trash-confirm-btn"
              loading={emptyTrashBusy}
              onClick={() => void handleEmptyTrashConfirm()}
            >
              确认彻底清空并释放空间
            </Button>
          </>
        }
      >
        <div className="text-[13px] leading-relaxed text-ink-secondary">
          将永久删除回收站内全部 <strong className="text-ink">{counts.trash}</strong>{' '}
          个窗口的配置记录，并物理清除对应的独立会话目录（
          <code className="rounded bg-subtle px-1 py-0.5 font-mono text-[11.5px]">
            sessions/&lt;id&gt;
          </code>
          ）与本地 Cookie 缓存以释放磁盘空间。此操作不可撤销。
        </div>
      </Dialog>
    </>
  );
}
