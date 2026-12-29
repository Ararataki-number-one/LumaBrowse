import { Check, Download, RefreshCw, XCircle } from 'lucide-react';
import { api } from '../../api/client';
import type { CatalogKernel, InstalledKernel } from '../../api/types';
import { Badge, Button, toast } from '../../components/ui';
import { useAppStore } from '../../store/useAppStore';
import { formatBytes, formatEta } from '../../theme/tokens';
import type { KernelInventory } from './useKernelInventory';

interface KernelCatalogProps extends Pick<KernelInventory, 'catalog' | 'catalogLoading' | 'loadCatalog'> {
  installed: InstalledKernel[];
}

export function KernelCatalog({ installed, catalog, catalogLoading, loadCatalog }: KernelCatalogProps) {
  const kernelDownloads = useAppStore((s) => s.kernelDownloads);
  const refreshState = useAppStore((s) => s.refreshState);

  const handleInstallCatalog = async (kernel: CatalogKernel) => {
    try {
      toast.info(`开始流式下载 ${kernel.name} (${kernel.version})...`);
      await api.installKernelFromCatalog(kernel);
      await refreshState();
      toast.success(`内核「${kernel.name}」安装完成并已就绪`);
    } catch (e) {
      const msg = String(e);
      if (msg.includes('取消')) {
        toast.warning('已取消内核下载并清理临时文件');
      } else {
        toast.error(`安装内核失败：${msg}`);
      }
    }
  };

  const handleCancelDownload = async (kernelId: string) => {
    try {
      await api.cancelKernelDownload(kernelId);
      toast.info('正在中断下载并清理分片...');
    } catch (e) {
      toast.error(String(e));
    }
  };

  return (
    <section className="flex flex-col gap-2.5">
      <div className="flex items-center justify-between gap-2">
        <h2 className="m-0 text-[14.5px] font-semibold text-ink">官方独立内核在线目录</h2>
        <Button
          size="xs"
          variant="outline"
          loading={catalogLoading}
          onClick={() => void loadCatalog(true)}
        >
          <RefreshCw className="h-3 w-3" />
          <span>刷新 GitHub Releases</span>
        </Button>
      </div>

      <div className="flex flex-col gap-2.5">
        {catalogLoading && catalog.length === 0 && (
          <>
            {[0, 1].map((idx) => (
              <div
                key={idx}
                className="rounded-[12px] border border-hairline bg-canvas p-4 animate-pulse flex flex-col gap-2"
              >
                <div className="h-4 w-48 rounded bg-subtle" />
                <div className="h-3 w-80 rounded bg-subtle" />
              </div>
            ))}
          </>
        )}
        {catalog.map((item) => {
          const dl = kernelDownloads[item.id];
          const isInstalled = installed.some((k) => k.id === item.id);
          return (
            <div
              key={item.id}
              className="rounded-[12px] border border-hairline bg-canvas p-4 flex flex-col gap-2.5"
            >
              <div className="flex flex-wrap items-center justify-between gap-3">
                <div className="min-w-0 flex-1">
                  <div className="flex flex-wrap items-center gap-1.5">
                    <span className="text-[14px] font-semibold text-ink">{item.name}</span>
                    <Badge className="tabular-nums">v{item.version}</Badge>
                    {item.recommended && <Badge variant="accent">推荐</Badge>}
                    <Badge>{item.sizeHint}</Badge>
                    <Badge variant={item.source === 'github-live' ? 'success' : 'default'}>
                      {item.source === 'github-live' ? 'GitHub 实时源' : '内置镜像目录'}
                    </Badge>
                  </div>
                  <div className="mt-1 text-[12px] text-ink-secondary">{item.notes}</div>
                </div>
                <div className="flex items-center gap-1.5 shrink-0">
                  {dl && !dl.done && (
                    <Button
                      size="sm"
                      variant="danger-outline"
                      data-testid={`cancel-dl-btn-${item.id}`}
                      onClick={() => void handleCancelDownload(item.id)}
                    >
                      <XCircle className="h-3.5 w-3.5" />
                      <span>取消下载</span>
                    </Button>
                  )}
                  <Button
                    size="sm"
                    variant={isInstalled ? 'outline' : item.recommended ? 'primary' : 'outline'}
                    className={
                      isInstalled
                        ? 'disabled:bg-success-soft disabled:text-success disabled:border-success/30'
                        : undefined
                    }
                    data-testid={`install-catalog-btn-${item.id}`}
                    disabled={Boolean(dl && !dl.done) || isInstalled}
                    onClick={() => void handleInstallCatalog(item)}
                  >
                    {isInstalled ? (
                      <Check className="h-3.5 w-3.5" />
                    ) : (
                      <Download className="h-3.5 w-3.5" />
                    )}
                    <span>
                      {isInstalled
                        ? '已安装'
                        : dl && !dl.done
                          ? `${dl.stage} ${dl.percent}%`
                          : '下载并安装'}
                    </span>
                  </Button>
                </div>
              </div>
              {dl && !dl.done && (
                <div
                  data-testid={`kernel-dl-progress-${item.id}`}
                  className="flex flex-col gap-1"
                >
                  <div className="h-1.5 overflow-hidden rounded-full bg-subtle">
                    <div
                      style={{ width: `${dl.percent}%` }}
                      className="h-full rounded-full bg-accent transition-[width] duration-150"
                    />
                  </div>
                  <div className="tabular-nums text-[11.5px] text-ink-muted">
                    {dl.stage} · {formatBytes(dl.downloadedBytes)}
                    {dl.totalBytes ? ` / ${formatBytes(dl.totalBytes)}` : ''}
                    {dl.speedBytesPerSec && dl.speedBytesPerSec > 0
                      ? ` · ${formatBytes(dl.speedBytesPerSec)}/s`
                      : ''}
                    {formatEta(dl.etaSeconds) ? ` · ${formatEta(dl.etaSeconds)}` : ''}
                  </div>
                </div>
              )}
              {dl?.error && (
                <div className="rounded-[8px] border border-danger/35 bg-danger-soft px-3 py-1.5 text-[12px] text-danger">
                  {dl.error}
                </div>
              )}
            </div>
          );
        })}
      </div>
    </section>
  );
}
