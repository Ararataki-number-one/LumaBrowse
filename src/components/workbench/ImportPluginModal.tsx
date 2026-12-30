import { useRequests } from '../../runtime/useRequests';
import React, { useState } from 'react';
import { FolderOpen, PackagePlus, ShieldCheck } from 'lucide-react';
import { isTauriRuntime } from '../../api/client';
import { useWorkbenchStore } from '../../store/useWorkbenchStore';
import { useWorkbenchCanvasStore } from '../../store/useWorkbenchCanvasStore';
import { Button, Dialog, Input, Switch, toast } from '../ui';

export interface ImportPluginModalProps {
  open: boolean;
  onOpenChange: (open: boolean) => void;
}

export const ImportPluginModal: React.FC<ImportPluginModalProps> = ({ open, onOpenChange }) => {
  const importLocalPlugin = useWorkbenchStore((s) => s.importLocalPlugin);
  const addWidget = useWorkbenchCanvasStore((s) => s.addWidget);

  const [folderPath, setFolderPath] = useState('');
  const [addToCanvas, setAddToCanvas] = useState(true);
  const [busy, setBusy] = useState(false);

  const requests = useRequests(open, folderPath);
  const handleBrowseFolder = async () => {
    if (!isTauriRuntime() || busy) return;
    const current = requests.begin();
    try {
      const { open: openDialog } = await import('@tauri-apps/plugin-dialog');
      const selected = await openDialog({
        directory: true,
        title: '选择包含 luma-plugin.json 的本地插件目录',
      });
      if (current() && typeof selected === 'string' && selected) {
        setFolderPath(selected);
      }
    } catch (e) {
      toast.error(String(e));
    }
  };

  const handleImport = async () => {
    const clean = folderPath.trim();
    if (!clean) {
      toast.warning('请选择或输入包含 luma-plugin.json 的目录路径');
      return;
    }
    if (busy) return;
    const current = requests.begin();
    const board = useWorkbenchCanvasStore.getState().layout.activeBoardId;
    setBusy(true);
    try {
      const imported = await importLocalPlugin(clean);
      if (!current()) return;
      if (addToCanvas && board === useWorkbenchCanvasStore.getState().layout.activeBoardId) {
        addWidget({
          type: 'local-plugin',
          title: imported.name,
          size: 'S',
          tone: 'cobalt',
          pluginId: imported.id,
          toolUrl: imported.entryUrl,
          toolIcon: imported.icon,
          toolDesc: imported.description,
          profileId: imported.defaultProfileId,
        });
      }
      toast.success(`已导入本地插件「${imported.name}」`);
      setFolderPath('');
      onOpenChange(false);
    } catch (e) {
      toast.error(String(e));
    } finally {
      setBusy(false);
    }
  };

  return (
    <Dialog
      open={open}
      onOpenChange={onOpenChange}
      width={520}
      data-testid="import-plugin-modal"
      title="导入本地插件（luma-plugin.json）"
      description="支持任意遵循开放 MIT 清单规范的本地工作台模块，自动校验 Schema 并拦截路径穿越与符号链接。"
      footer={
        <>
          <Button variant="outline" onClick={() => onOpenChange(false)}>
            取消
          </Button>
          <Button
            variant="primary"
            loading={busy}
            data-testid="import-plugin-confirm-btn"
            onClick={() => void handleImport()}
          >
            <PackagePlus className="h-3.5 w-3.5" />
            <span>校验并导入</span>
          </Button>
        </>
      }
    >
      <div className="flex flex-col gap-3.5">
        <div className="flex flex-col gap-1.5">
          <label className="text-[12px] font-medium text-ink">
            插件目录或 luma-plugin.json 路径
          </label>
          <div className="flex items-center gap-2">
            <Input
              data-testid="import-plugin-path-input"
              containerClassName="flex-1"
              placeholder="选择包含 luma-plugin.json 的文件夹"
              value={folderPath}
              onChange={(e) => setFolderPath(e.target.value)}
            />
            <Button variant="outline" onClick={() => void handleBrowseFolder()}>
              <FolderOpen className="h-3.5 w-3.5" />
              <span>浏览</span>
            </Button>
          </div>
        </div>

        <div className="rounded-[9px] border border-hairline bg-subtle/70 p-3 flex flex-col gap-1.5">
          <div className="flex items-center gap-1.5 text-[11.5px] font-semibold text-ink-secondary">
            <ShieldCheck className="h-3.5 w-3.5 text-success" />
            <span>标准 luma-plugin.json 清单示例</span>
          </div>
          <pre className="m-0 overflow-x-auto font-mono text-[11px] leading-relaxed text-ink-secondary">
{`{
  "id": "my.research-panel",
  "name": "科研情报小组件",
  "version": "1.0.0",
  "category": "tool",
  "kind": "web_tool",
  "icon": "sparkles",
  "entryUrl": "https://example.com/panel"
}`}
          </pre>
        </div>

        <div className="flex items-center justify-between gap-3 rounded-[9px] border border-hairline bg-subtle/60 px-3 py-2.5">
          <div>
            <div className="text-[12.5px] font-medium text-ink">导入后添加到当前桌面画布</div>
            <div className="text-[11px] text-ink-muted">
              直接以独立小组件砖块出现在工作台桌面上，可随时调整尺寸与位置
            </div>
          </div>
          <Switch
            aria-label="导入后添加到当前桌面画布"
            checked={addToCanvas}
            onCheckedChange={setAddToCanvas}
          />
        </div>
      </div>
    </Dialog>
  );
};
