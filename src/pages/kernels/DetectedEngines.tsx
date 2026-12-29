import { AlertTriangle, Cpu, FolderArchive, Settings2 } from 'lucide-react';
import type { DetectedEngine } from '../../api/types';
import { Badge, Button } from '../../components/ui';

interface DetectedEnginesProps {
  detected: DetectedEngine[];
  onImportZip: () => void;
  onEditPath: (engine: DetectedEngine) => void;
}

export function DetectedEngines({ detected, onImportZip, onEditPath }: DetectedEnginesProps) {
  return (
    <section className="flex flex-col gap-2.5">
      <div className="flex items-center justify-between gap-2">
        <h2 className="m-0 text-[14.5px] font-semibold text-ink">本机已探测内核引擎</h2>
        <Button size="xs" variant="outline" onClick={onImportZip}>
          <FolderArchive className="h-3.5 w-3.5" />
          <span>导入本地 .zip 内核包</span>
        </Button>
      </div>

      <div className="grid grid-cols-1 md:grid-cols-2 gap-3 items-stretch">
        {detected.map((eng) => (
          <div
            key={eng.family}
            className="h-full rounded-[12px] border border-hairline bg-canvas p-4 flex flex-col gap-2.5"
          >
            <div className="flex items-center justify-between gap-2">
              <div className="flex items-center gap-2">
                <Cpu className="h-4 w-4 text-accent" />
                <span className="text-[14px] font-semibold text-ink">{eng.name}</span>
              </div>
              <Badge variant={eng.available ? 'success' : 'default'}>
                {eng.available ? `可用 · ${eng.version || '就绪'}` : '未安装'}
              </Badge>
            </div>
            <div className="text-[12px] text-ink-secondary break-words leading-relaxed">
              {eng.available
                ? `${eng.detectedName || eng.name} — ${eng.path}`
                : '暂未在本机探测到该内核，可从下方官方目录一键下载或指定本地 .exe 路径。'}
            </div>
            {eng.fallbackNotice && (
              <div
                data-testid={`kernel-fallback-notice-${eng.family}`}
                className="flex items-start gap-2 rounded-[8px] border border-warning/35 bg-warning-soft px-2.5 py-1.5 text-[11.5px] text-warning"
              >
                <AlertTriangle className="h-3.5 w-3.5 mt-0.5 shrink-0" />
                <span>{eng.fallbackNotice}</span>
              </div>
            )}
            <div className="flex flex-wrap gap-1.5">
              {eng.isFingerprintPatched && <Badge variant="accent">C++ 底层指纹补丁</Badge>}
              {eng.family === 'servo' && <Badge variant="accent">Rust 原生内核</Badge>}
              {eng.capabilities.map((cap) => (
                <Badge key={cap}>{cap}</Badge>
              ))}
            </div>
            <div className="mt-auto flex justify-end pt-3">
              <Button
                size="xs"
                variant="outline"
                onClick={() => onEditPath(eng)}
              >
                <Settings2 className="h-3 w-3" />
                <span>指定自定义 .exe 路径</span>
              </Button>
            </div>
          </div>
        ))}
      </div>
    </section>
  );
}
