import { Copy, Download } from 'lucide-react';
import { api } from '../../api/client';
import { Button, Dialog, Input, Textarea, toast } from '../../components/ui';
import { guardAction } from '../../runtime/actions';

import { type ProfileEditorPageModel } from './useProfileEditorPageModel';

export default function EditorDialogs({ model }: { model: ProfileEditorPageModel }) {
  const {
    tplModalOpen,
    setTplModalOpen,
    tplName,
    setTplName,
    presetModalMode,
    setPresetModalMode,
    presetJsonText,
    setPresetJsonText,
    handleSaveTemplate,
    fp,
    handleConfirmImportPreset,
  } = model;

  return (
    <>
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
          <div className="text-[12px] text-ink-muted leading-relaxed">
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
