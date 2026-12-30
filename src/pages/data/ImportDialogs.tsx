import { guardAction } from '../../runtime/actions';
import { invalidateChecks } from './useDataPageModel';
import React from 'react';
import { api } from '../../api/client';

import { Badge, Button, Dialog, Textarea, toast } from '../../components/ui';

import { type DataPageModel } from './useDataPageModel';
const MigrationPreview = React.lazy(() => import('../DataRows'));

export function ImportDialogs({ model }: { model: DataPageModel }) {
  const {
    refreshState,
    importModalOpen,
    setImportModalOpen,
    importText,
    setImportText,
    importPreview,
    restorePreview,
    setRestorePreview,
    handlePreviewSettingsImport,
    handleCommitSettingsImport,
  } = model;
  return (
    <>
      {/* Batch Import Dialog */}
      <Dialog
        open={importModalOpen}
        onOpenChange={setImportModalOpen}
        width={620}
        title="批量导入窗口配置（JSON / CSV / TSV）"
        footer={
          <>
            <Button variant="outline" onClick={() => setImportModalOpen(false)}>
              取消
            </Button>
            <Button variant="outline" onClick={() => void handlePreviewSettingsImport()}>
              解析预览
            </Button>
            <Button
              variant="primary"
              disabled={importPreview.length === 0}
              onClick={() => void handleCommitSettingsImport()}
            >
              确认导入 ({importPreview.length})
            </Button>
          </>
        }
      >
        <div className="flex flex-col gap-3">
          <Textarea
            rows={7}
            placeholder="粘贴 lulu浏览器 JSON 配置，或带表头的 CSV/TSV（如 name,group,proxy,note,tags）"
            value={importText}
            onChange={(e) => setImportText(e.target.value)}
          />
          {importPreview.length > 0 && (
            <React.Suspense fallback={null}>
              <MigrationPreview items={importPreview} />
            </React.Suspense>
          )}
        </div>
      </Dialog>

      {/* Restore Diff Preview Dialog */}
      <Dialog
        open={Boolean(restorePreview)}
        onOpenChange={(open) => {
          if (!open) setRestorePreview(null);
        }}
        width={640}
        title={`备份差异对比：${restorePreview?.preview.profileName || ''}`}
        footer={
          <>
            <Button variant="outline" onClick={() => setRestorePreview(null)}>
              取消
            </Button>
            <Button
              variant="primary"
              onClick={guardAction(async () => {
                if (!restorePreview) return;
                try {
                  await api.restoreProfileBackup(restorePreview.profileId, restorePreview.path);
                } finally {
                  setRestorePreview((current) => current === restorePreview ? null : current);
                }
                invalidateChecks();
                await refreshState();
                toast.success('已按备份文件恢复窗口配置');
              })}
            >
              确认覆盖恢复
            </Button>
          </>
        }
      >
        {restorePreview && (
          <div data-testid="backup-diff-modal" className="flex flex-col gap-3">
            <div className="flex flex-wrap items-center gap-2">
              <Badge variant={restorePreview.preview.encrypted ? 'success' : 'default'}>
                {restorePreview.preview.encrypted ? 'DPAPI 硬件加密信封已解密校验' : '普通 JSON 备份'}
              </Badge>
              <Badge variant="accent">
                共检测到 {restorePreview.preview.changes.length} 项字段差异
              </Badge>
            </div>
            <div className="overflow-x-auto rounded-[9px] border border-hairline">
              <table className="w-full border-collapse text-left text-[12px]">
                <thead className="bg-subtle border-b border-hairline text-[11.5px] text-ink-secondary">
                  <tr>
                    <th className="py-2 px-3 font-semibold w-[130px]">字段</th>
                    <th className="py-2 px-3 font-semibold">当前值</th>
                    <th className="py-2 px-3 font-semibold">备份值</th>
                  </tr>
                </thead>
                <tbody className="divide-y divide-hairline">
                  {restorePreview.preview.changes.map((ch) => (
                    <tr key={ch.field} className="hover:bg-subtle/60">
                      <td className="py-2 px-3 font-medium text-ink">{ch.label}</td>
                      <td className="py-2 px-3 text-ink-secondary break-words">{ch.before}</td>
                      <td className="py-2 px-3 text-ink break-words">{ch.after}</td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
          </div>
        )}
      </Dialog>
    </>
  );
}
