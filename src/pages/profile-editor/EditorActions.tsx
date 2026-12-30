import { guardAction } from '../../runtime/actions';
import { ArrowLeft, BookmarkPlus, Copy, Download, Play, Save } from 'lucide-react';
import { api } from '../../api/client';
import { Button, Dialog, Input, Textarea, toast } from '../../components/ui';

import { type ProfileEditorPageModel } from './useProfileEditorPageModel';

export function EditorActions({ model }: { model: ProfileEditorPageModel }) {
  const {
    editingProfileId,
    setPage,
    batchCount,
    saving,
    tplModalOpen,
    setTplModalOpen,
    tplName,
    setTplName,
    presetModalMode,
    setPresetModalMode,
    presetJsonText,
    setPresetJsonText,
    handleSave,
    handleSaveTemplate,
    fp,
    handleConfirmImportPreset,
  } = model;
  return (
    <>
      {/* Sticky Footer Action Bar */}
      <footer className="flex shrink-0 flex-wrap items-center justify-between gap-2 border-t border-hairline bg-canvas px-5 py-2.5">
        <div className="flex items-center gap-2">
          <Button size="sm" variant="outline" onClick={() => setPage('windows')}>
            <ArrowLeft className="h-3.5 w-3.5" />
            <span>返回窗口列表</span>
          </Button>
          <Button size="sm" variant="outline" onClick={() => setTplModalOpen(true)}>
            <BookmarkPlus className="h-3.5 w-3.5" />
            <span>存为模板</span>
          </Button>
        </div>
        <div className="flex items-center gap-2">
          <Button size="sm" variant="outline" onClick={() => setPage('windows')}>
            取消
          </Button>
          <Button
            size="sm"
            variant="primary"
            loading={saving}
            data-testid="editor-save-btn"
            onClick={() => void handleSave(false)}
          >
            <Save className="h-3.5 w-3.5" />
            <span>
              {editingProfileId > 0
                ? '保存修改'
                : batchCount > 1
                  ? `批量创建 (${batchCount})`
                  : '保存窗口'}
            </span>
          </Button>
          {batchCount === 1 && (
            <Button
              size="sm"
              variant="outline"
              className="border-accent/40 text-accent hover:bg-accent-soft"
              loading={saving}
              onClick={() => void handleSave(true)}
            >
              <Play className="h-3.5 w-3.5" />
              <span>保存并打开</span>
            </Button>
          )}
        </div>
      </footer>

      {/* Save Template Dialog */}
      <Dialog
        open={tplModalOpen}
        onOpenChange={setTplModalOpen}
        width={420}
        title="保存为环境模板"
        footer={
          <>
            <Button variant="outline" onClick={() => setTplModalOpen(false)}>
              取消
            </Button>
            <Button variant="primary" onClick={() => void handleSaveTemplate()}>
              保存模板
            </Button>
          </>
        }
      >
        <Input
          autoFocus
          placeholder="输入模板名称，例如：美西住宅 Win11 标准模板"
          value={tplName}
          onChange={(e) => setTplName(e.target.value)}
          onKeyDown={(e) => {
            if (e.key === 'Enter') void handleSaveTemplate();
          }}
        />
      </Dialog>

      {/* Preset Import / Export Dialog */}
      <Dialog
        open={presetModalMode !== null}
        onOpenChange={(open) => {
          if (!open) setPresetModalMode(null);
        }}
        width={560}
        title={presetModalMode === 'export' ? '导出脱敏指纹预设 JSON' : '导入指纹预设 JSON'}
        footer={
          presetModalMode === 'export' ? (
            <>
              <Button
                variant="outline"
                data-testid="fp-preset-copy-btn"
                onClick={guardAction(async () => {
                  await api.copyToClipboard(presetJsonText);
                  toast.success('已复制脱敏指纹预设 JSON 到剪贴板');
                })}
              >
                <Copy className="h-3.5 w-3.5" />
                <span>复制 JSON</span>
              </Button>
              <Button
                variant="outline"
                onClick={() => {
                  const blob = new Blob([presetJsonText], { type: 'application/json' });
                  const url = URL.createObjectURL(blob);
                  const a = document.createElement('a');
                  a.href = url;
                  a.download = `lumabrowse-fingerprint-${fp.os}-v${fp.browserVersion}.json`;
                  a.click();
                  URL.revokeObjectURL(url);
                }}
              >
                <Download className="h-3.5 w-3.5" />
                <span>下载 .json 文件</span>
              </Button>
              <Button variant="primary" onClick={() => setPresetModalMode(null)}>
                关闭
              </Button>
            </>
          ) : (
            <>
              <Button variant="outline" onClick={() => setPresetModalMode(null)}>
                取消
              </Button>
              <Button
                variant="primary"
                data-testid="fp-preset-apply-btn"
                onClick={handleConfirmImportPreset}
              >
                应用指纹预设
              </Button>
            </>
          )
        }
      >
        <div data-testid="fp-preset-modal" className="flex flex-col gap-2.5">
          <div className="text-[12px] text-ink-muted">
            {presetModalMode === 'export'
              ? '仅包含 46 项指纹参数，严格不含窗口名称、代理地址账密、Cookie 或任何敏感凭据。'
              : '粘贴通过 lulu浏览器 导出的脱敏指纹预设 JSON，即可一键套用底层 46 项指纹参数。'}
          </div>
          <Textarea
            rows={12}
            data-testid="fp-preset-textarea"
            readOnly={presetModalMode === 'export'}
            placeholder='{"format": "lumabrowse-fingerprint-preset-v1", "fingerprint": { ... }}'
            className="font-mono text-[12px]"
            value={presetJsonText}
            onChange={(e) => setPresetJsonText(e.target.value)}
          />
        </div>
      </Dialog>
    </>
  );
}
