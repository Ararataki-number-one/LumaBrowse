import { useRequests } from '../../runtime/useRequests';
import { api } from '../../api/client';
import type { EngineFamily } from '../../api/types';
import { Button, Dialog, Input, toast } from '../../components/ui';
import { useAppStore } from '../../store/useAppStore';

interface CustomPathDialogProps {
  pathModalFamily: EngineFamily | null;
  customPathVal: string;
  setCustomPathVal: (value: string) => void;
  onClose: () => void;
}

export function CustomPathDialog({
  pathModalFamily,
  customPathVal,
  setCustomPathVal,
  onClose,
}: CustomPathDialogProps) {
  const refreshState = useAppStore((s) => s.refreshState);

  const writes = useRequests(pathModalFamily, customPathVal);
  const handleSaveCustomPath = async () => {
    if (!pathModalFamily) return;
    try {
      const current = writes.begin();
      await api.setCustomEnginePath(pathModalFamily, customPathVal.trim());
      if (current()) onClose();
      await refreshState();
      toast.success('已更新自定义内核可执行文件路径');
    } catch (e) {
      toast.error(String(e));
    }
  };

  return (
    <Dialog
      open={Boolean(pathModalFamily)}
      onOpenChange={(open) => {
        if (!open) onClose();
      }}
      width={520}
      title={`自定义 ${
        pathModalFamily === 'camoucat'
          ? 'Camoucat'
          : pathModalFamily === 'servo'
            ? 'Servo (Rust)'
            : 'Chromium'
      } 可执行文件路径`}
      footer={
        <>
          <Button variant="outline" onClick={onClose}>
            取消
          </Button>
          <Button variant="primary" onClick={() => void handleSaveCustomPath()}>
            保存路径
          </Button>
        </>
      }
    >
      <Input
        placeholder="例如 C:\Program Files\Google\Chrome\Application\chrome.exe（留空恢复自动探测）"
        value={customPathVal}
        onChange={(e) => setCustomPathVal(e.target.value)}
      />
    </Dialog>
  );
}
