import { useRequests } from '../../runtime/useRequests';
import { reportError } from '../../runtime/actions';
import { useState } from 'react';
import { api, isTauriRuntime } from '../../api/client';
import type { EngineFamily } from '../../api/types';
import { Button, Dialog, Input, Select, toast } from '../../components/ui';
import { useAppStore } from '../../store/useAppStore';

interface LocalKernelDialogProps {
  zipModalOpen: boolean;
  setZipModalOpen: (open: boolean) => void;
}

export function LocalKernelDialog({ zipModalOpen, setZipModalOpen }: LocalKernelDialogProps) {
  const refreshState = useAppStore((s) => s.refreshState);
  const [zipFamily, setZipFamily] = useState<EngineFamily>('chromium');
  const [zipName, setZipName] = useState('Fingerprint-Chromium Local');
  const [zipVersion, setZipVersion] = useState('150');
  const [zipPath, setZipPath] = useState('');
  const [zipBusy, setZipBusy] = useState(false);

  const requests = useRequests(zipModalOpen, zipFamily, zipName, zipPath, zipVersion);
  const handlePickZip = async () => {
    if (!isTauriRuntime() || zipBusy) return;
    const current = requests.begin();
    const { open } = await import('@tauri-apps/plugin-dialog');
    const selected = await open({
      title: '选择本地内核 .zip 压缩包',
      filters: [{ name: 'Kernel ZIP', extensions: ['zip'] }],
    });
    if (current() && selected && !Array.isArray(selected)) {
      setZipPath(selected);
    }
  };

  const handleInstallZip = async () => {
    if (!zipPath.trim()) {
      toast.warning('请选择或输入本地 .zip 路径');
      return;
    }
    if (zipBusy) return;
    const current = requests.begin();
    setZipBusy(true);
    try {
      await api.installKernelFromZip(
        zipFamily,
        zipName.trim() || 'Local Kernel',
        zipVersion.trim() || 'custom',
        zipPath.trim()
      );
      if (current()) {
        setZipModalOpen(false);
        setZipPath('');
      }
      await refreshState();
      toast.success('已成功解压并登记本地真实内核');
    } catch (e) {
      toast.error(String(e));
    } finally {
      setZipBusy(false);
    }
  };

  return (
    <Dialog
      open={zipModalOpen}
      onOpenChange={setZipModalOpen}
      width={500}
      title="导入本地内核 .zip 压缩包"
      footer={
        <>
          <Button variant="outline" onClick={() => setZipModalOpen(false)}>
            取消
          </Button>
          <Button variant="primary" loading={zipBusy} onClick={() => void handleInstallZip()}>
            解压并安装
          </Button>
        </>
      }
    >
      <div className="flex flex-col gap-2.5">
        <Select
          aria-label="内核类型"
          className="w-full"
          value={zipFamily}
          onValueChange={(v) => {
            if (v) setZipFamily(v as EngineFamily);
          }}
          options={[
            { value: 'chromium', label: 'Chromium / Fingerprint-Chromium' },
            { value: 'camoucat', label: 'Camoucat (Gecko)' },
            { value: 'servo', label: 'Servo (Rust 并行内核 · servoshell.exe)' },
          ]}
        />
        <Input
          placeholder="显示名称"
          value={zipName}
          onChange={(e) => setZipName(e.target.value)}
        />
        <Input
          placeholder="版本号（如 150.0.7871.186）"
          value={zipVersion}
          onChange={(e) => setZipVersion(e.target.value)}
        />
        <div className="flex items-center gap-1.5">
          <Input
            containerClassName="flex-1"
            placeholder="本地 .zip 压缩包路径"
            value={zipPath}
            onChange={(e) => setZipPath(e.target.value)}
          />
          <Button variant="outline" onClick={() => void handlePickZip().catch(reportError)}>
            浏览
          </Button>
        </div>
      </div>
    </Dialog>
  );
}
