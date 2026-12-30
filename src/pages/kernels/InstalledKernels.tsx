import { guardAction } from '../../runtime/actions';
import { useState } from 'react';
import { AlertTriangle, ArrowUpCircle, CheckCircle2, ShieldCheck, Trash2, Wrench } from 'lucide-react';
import { api } from '../../api/client';
import type { CatalogKernel, DetectedEngine, InstalledKernel, Preferences } from '../../api/types';
import { Badge, Button, Popover, toast } from '../../components/ui';
import { useAppStore } from '../../store/useAppStore';
import { SYSTEM_KERNEL_ID, formatBytes } from '../../theme/tokens';
import type { KernelInventory } from './useKernelInventory';

interface InstalledKernelsProps extends Pick<KernelInventory, 'catalog' | 'healthReport' | 'loadHealth'> {
  installed: InstalledKernel[];
  detected: DetectedEngine[];
  activeChromium?: DetectedEngine;
  activeMap: Preferences['activeKernels'];
}

export function InstalledKernels({
  installed,
  detected,
  activeChromium,
  activeMap,
  catalog,
  healthReport,
  loadHealth,
}: InstalledKernelsProps) {
  const refreshState = useAppStore((s) => s.refreshState);
  const [removeConfirmId, setRemoveConfirmId] = useState<string | null>(null);

  const handleRepairOrUpdateKernel = async (target: CatalogKernel, label: string) => {
    try {
      toast.info(`开始${label} ${target.name} (v${target.version})...`);
      await api.repairOrUpdateKernel(target);
      await refreshState();
      await loadHealth(false);
      toast.success(`已完成${label}：${target.name} v${target.version}`);
    } catch (e) {
      const msg = String(e);
      if (msg.includes('取消')) {
        toast.warning('已取消内核维修下载');
      } else {
        toast.error(`${label}失败：${msg}`);
      }
    }
  };

  if (!installed.length && !activeChromium?.systemPath) return null;

  return (
    <section data-testid="switchable-kernels-section" className="flex flex-col gap-2">
      <h2 className="m-0 text-[14.5px] font-semibold text-ink">
        多版本内核快速切换 ({installed.length + (activeChromium?.systemPath ? 1 : 0)})
      </h2>
      <div className="flex flex-col gap-2">
        {installed.map((k) => {
          const isActive =
            activeMap[k.family] === k.id ||
            (!activeMap[k.family] &&
              detected.find((d) => d.family === k.family)?.activeKernelId === k.id);
          const health = healthReport?.items.find((i) => i.id === k.id);
          const matchedCatalog =
            (health?.latestCatalogId
              ? catalog.find((c) => c.id === health.latestCatalogId)
              : undefined) || catalog.find((c) => c.family === k.family);
          const repairTarget: CatalogKernel | undefined = matchedCatalog
            ? health?.updateAvailable
              ? matchedCatalog
              : { ...matchedCatalog, id: k.id }
            : undefined;
          return (
            <div
              key={k.id}
              data-testid={`kernel-row-${k.id}`}
              className="flex flex-wrap items-center justify-between gap-3 rounded-[10px] border border-hairline bg-subtle/60 px-3.5 py-2.5"
            >
              <div className="min-w-0 flex-1">
                <div className="flex flex-wrap items-center gap-1.5 font-semibold text-[13px] text-ink">
                  <span>
                    {k.name} · v{k.version}
                  </span>
                  <Badge variant={k.family === 'camoucat' ? 'warning' : 'accent'}>
                    {k.family}
                  </Badge>
                  {k.isFingerprintPatched && (
                    <Badge variant="success">
                      <ShieldCheck className="h-3 w-3" />
                      <span>C++ 指纹内核</span>
                    </Badge>
                  )}
                  {k.family === 'servo' && (
                    <Badge variant="success">
                      <ShieldCheck className="h-3 w-3" />
                      <span>46 项指纹 · Rust</span>
                    </Badge>
                  )}
                  {k.sha256 && <Badge variant="accent">SHA-256 已校验</Badge>}
                  {health && !health.healthy && (
                    <Badge variant="danger" data-testid={`kernel-health-broken-${k.id}`}>
                      <AlertTriangle className="h-3 w-3" />
                      <span>受损需维修</span>
                    </Badge>
                  )}
                  {health?.healthy && <Badge variant="success">PE 健康</Badge>}
                  {isActive && (
                    <Badge variant="success" data-testid={`kernel-active-tag-${k.id}`}>
                      <CheckCircle2 className="h-3 w-3" />
                      <span>当前默认激活</span>
                    </Badge>
                  )}
                </div>
                <div
                  title={k.executable}
                  className="mt-1 tabular-nums truncate text-[11.5px] text-ink-muted"
                >
                  {k.executable}
                  {k.diskSizeBytes ? ` · 占用 ${formatBytes(k.diskSizeBytes)}` : ''}
                  {k.sha256 ? ` · SHA256 ${k.sha256.slice(0, 16)}…` : ''}
                </div>
                {health && !health.healthy && health.issues.length > 0 && (
                  <div className="mt-1 text-[11.5px] text-danger">
                    体检异常：{health.issues.join('；')}
                  </div>
                )}
              </div>
              <div className="flex items-center gap-1.5 shrink-0">
                {health?.updateAvailable && matchedCatalog && (
                  <Button
                    size="xs"
                    variant="primary"
                    data-testid={`update-kernel-${k.id}`}
                    onClick={() =>
                      void handleRepairOrUpdateKernel(matchedCatalog, '拉取更新')
                    }
                  >
                    <ArrowUpCircle className="h-3 w-3" />
                    <span>拉取新版 v{health.latestVersion}</span>
                  </Button>
                )}
                {repairTarget && (
                  <Button
                    size="xs"
                    variant="outline"
                    data-testid={`repair-kernel-${k.id}`}
                    onClick={() =>
                      void handleRepairOrUpdateKernel(
                        matchedCatalog || repairTarget,
                        '重装维修'
                      )
                    }
                  >
                    <Wrench className="h-3 w-3" />
                    <span>重装维修</span>
                  </Button>
                )}
                {!isActive && (
                  <Button
                    size="xs"
                    variant="outline"
                    className="border-accent/35 text-accent hover:bg-accent-soft"
                    data-testid={`activate-kernel-${k.id}`}
                    onClick={guardAction(async () => {
                      await api.setActiveKernel(k.family, k.id);
                      await refreshState();
                      toast.success(`已设为 ${k.family} 默认激活内核`);
                    })}
                  >
                    设为默认
                  </Button>
                )}
                <Popover
                  open={removeConfirmId === k.id}
                  onOpenChange={(open) => setRemoveConfirmId(open ? k.id : null)}
                  align="end"
                  trigger={
                    <Button
                      size="icon-xs"
                      variant="ghost"
                      className="text-ink-muted hover:bg-danger-soft hover:text-danger focus-visible:text-danger"
                      aria-label={`卸载内核 ${k.name}`}
                    >
                      <Trash2 className="h-3.5 w-3.5" />
                    </Button>
                  }
                  content={
                    <div className="w-[210px] flex flex-col gap-2">
                      <div className="text-[12.5px] font-semibold text-ink">
                        删除托管内核「{k.name}」？
                      </div>
                      <div className="flex justify-end gap-1.5">
                        <Button
                          size="xs"
                          variant="outline"
                          onClick={() => setRemoveConfirmId(null)}
                        >
                          取消
                        </Button>
                        <Button
                          size="xs"
                          variant="danger"
                          onClick={guardAction(async () => {
                            setRemoveConfirmId(null);
                            await api.removeInstalledKernel(k.id);
                            await refreshState();
                            toast.success('已删除托管内核');
                          })}
                        >
                          删除
                        </Button>
                      </div>
                    </div>
                  }
                />
              </div>
            </div>
          );
        })}

        {activeChromium?.systemPath && (
          <div
            data-testid="kernel-row-system-chromium"
            className="flex flex-wrap items-center justify-between gap-3 rounded-[10px] border border-hairline bg-subtle/60 px-3.5 py-2.5"
          >
            <div className="min-w-0 flex-1">
              <div className="flex flex-wrap items-center gap-1.5 font-semibold text-[13px] text-ink">
                <span>
                  本机系统内核 · {activeChromium.systemName || 'Chromium'}{' '}
                  {activeChromium.systemVersion ? `v${activeChromium.systemVersion}` : ''}
                </span>
                <Badge>chromium · CDP + Stealth</Badge>
                {(activeMap.chromium === SYSTEM_KERNEL_ID ||
                  activeChromium.activeKernelId === SYSTEM_KERNEL_ID) && (
                  <Badge variant="success" data-testid="kernel-active-tag-system">
                    <CheckCircle2 className="h-3 w-3" />
                    <span>当前默认激活</span>
                  </Badge>
                )}
              </div>
              <div className="mt-1 tabular-nums truncate text-[11.5px] text-ink-muted">
                {activeChromium.systemPath}
              </div>
            </div>
            {activeMap.chromium !== SYSTEM_KERNEL_ID &&
              activeChromium.activeKernelId !== SYSTEM_KERNEL_ID && (
                <Button
                  size="xs"
                  variant="outline"
                  data-testid="activate-kernel-system"
                  onClick={guardAction(async () => {
                    await api.setActiveKernel('chromium', SYSTEM_KERNEL_ID);
                    await refreshState();
                    toast.success(
                      `已切换默认 Chromium 为本机 ${activeChromium.systemName || 'Chrome'}`
                    );
                  })}
                >
                  切换为默认
                </Button>
              )}
          </div>
        )}
      </div>
    </section>
  );
}
