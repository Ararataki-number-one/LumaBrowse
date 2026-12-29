import { useState, type FC } from 'react';
import { ShieldCheck } from 'lucide-react';
import type { DetectedEngine, EngineFamily } from '../api/types';
import { useAppStore } from '../store/useAppStore';
import { CustomPathDialog } from './kernels/CustomPathDialog';
import { DetectedEngines } from './kernels/DetectedEngines';
import { InstalledKernels } from './kernels/InstalledKernels';
import { KernelCatalog } from './kernels/KernelCatalog';
import { KernelHealth } from './kernels/KernelHealth';
import { KernelMaintenance } from './kernels/KernelMaintenance';
import { LocalKernelDialog } from './kernels/LocalKernelDialog';
import { useKernelInventory } from './kernels/useKernelInventory';

export const KernelsPage: FC = () => {
  const bootstrap = useAppStore((s) => s.bootstrap);
  const { catalog, catalogLoading, healthReport, setHealthReport, loadCatalog, loadHealth } =
    useKernelInventory();
  const [pathModalFamily, setPathModalFamily] = useState<EngineFamily | null>(null);
  const [customPathVal, setCustomPathVal] = useState('');
  const [zipModalOpen, setZipModalOpen] = useState(false);

  const detected = bootstrap?.detectedEngines ?? [];
  const installed = bootstrap?.installedKernels ?? [];
  const prefs = bootstrap?.prefs;
  const activeMap = prefs?.activeKernels ?? {};
  const activeChromium = detected.find((e) => e.family === 'chromium');
  const activeServo = detected.find((e) => e.family === 'servo');
  const activeFpKernel = installed.find((k) => k.family === 'chromium' && k.isFingerprintPatched);

  const editCustomPath = (eng: DetectedEngine) => {
    setPathModalFamily(eng.family);
    setCustomPathVal(eng.customPath || eng.path || '');
  };

  return (
    <div className="flex-1 min-h-0 overflow-y-auto px-5 py-4">
      <div className="mx-auto flex max-w-[1040px] flex-col gap-4 pb-6">
        {/* Top Architecture Notice */}
        <div className="flex items-start gap-3 rounded-[11px] border border-accent/25 bg-accent-soft/60 px-4 py-3">
          <ShieldCheck className="h-4 w-4 text-accent mt-0.5 shrink-0" />
          <div className="min-w-0">
            <div className="text-[13px] font-semibold text-ink">
              独立真实浏览器内核引擎（独立进程 + 独立数据目录 + 独立代理桥接）
            </div>
            <div className="mt-0.5 text-[12px] text-ink-secondary leading-relaxed">
              优先使用 C++ 底层指纹版 Fingerprint-Chromium，其次无缝调用本机 Chrome / Edge / Brave（持久 CDP + 深度 Stealth 注入），并支持高风控 Camoucat (Gecko C++) 与 100% Rust 并行渲染引擎 Servo（全量 46 项指纹 --userscripts + 原生 prefs.json + 定时拉取更新与自检维修）。
            </div>
          </div>
        </div>

        <DetectedEngines
          detected={detected}
          onImportZip={() => setZipModalOpen(true)}
          onEditPath={editCustomPath}
        />
        <KernelMaintenance
          prefs={prefs}
          healthReport={healthReport}
          setHealthReport={setHealthReport}
          loadCatalog={loadCatalog}
          loadHealth={loadHealth}
        />
        <KernelHealth
          activeChromium={activeChromium}
          activeServo={activeServo}
          activeFpKernel={activeFpKernel}
        />
        <InstalledKernels
          installed={installed}
          detected={detected}
          activeChromium={activeChromium}
          activeMap={activeMap}
          catalog={catalog}
          healthReport={healthReport}
          loadHealth={loadHealth}
        />
        <KernelCatalog
          installed={installed}
          catalog={catalog}
          catalogLoading={catalogLoading}
          loadCatalog={loadCatalog}
        />
      </div>

      <CustomPathDialog
        pathModalFamily={pathModalFamily}
        customPathVal={customPathVal}
        setCustomPathVal={setCustomPathVal}
        onClose={() => setPathModalFamily(null)}
      />
      <LocalKernelDialog zipModalOpen={zipModalOpen} setZipModalOpen={setZipModalOpen} />
    </div>
  );
};
