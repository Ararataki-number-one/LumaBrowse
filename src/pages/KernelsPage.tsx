import React, { useCallback, useEffect, useState } from 'react';
import {
  AlertTriangle,
  Check,
  CheckCircle2,
  Cpu,
  Download,
  FolderArchive,
  RefreshCw,
  Settings2,
  ShieldCheck,
  Trash2,
  XCircle,
} from 'lucide-react';
import { api, isTauriRuntime } from '../api/client';
import type { CatalogKernel, EngineFamily } from '../api/types';
import { useAppStore } from '../store/useAppStore';
import { SYSTEM_KERNEL_ID, formatBytes, formatEta } from '../theme/tokens';
import { Badge, Button, Dialog, Input, Popover, Select, toast } from '../components/ui';

export const KernelsPage: React.FC = () => {
  const bootstrap = useAppStore((s) => s.bootstrap);
  const kernelDownloads = useAppStore((s) => s.kernelDownloads);
  const refreshState = useAppStore((s) => s.refreshState);

  const [catalog, setCatalog] = useState<CatalogKernel[]>([]);
  const [catalogLoading, setCatalogLoading] = useState(false);

  // Custom exe path modal
  const [pathModalFamily, setPathModalFamily] = useState<EngineFamily | null>(null);
  const [customPathVal, setCustomPathVal] = useState('');

  // Local zip import modal
  const [zipModalOpen, setZipModalOpen] = useState(false);
  const [zipFamily, setZipFamily] = useState<EngineFamily>('chromium');
  const [zipName, setZipName] = useState('Fingerprint-Chromium Local');
  const [zipVersion, setZipVersion] = useState('150');
  const [zipPath, setZipPath] = useState('');
  const [zipBusy, setZipBusy] = useState(false);
  const [removeConfirmId, setRemoveConfirmId] = useState<string | null>(null);

  const loadCatalog = useCallback(async (force = false) => {
    setCatalogLoading(true);
    try {
      const list = await api.fetchKernelCatalog(force);
      setCatalog(list || []);
    } catch (e) {
      toast.error(`拉取内核目录失败：${String(e)}`);
    } finally {
      setCatalogLoading(false);
    }
  }, []);

  useEffect(() => {
    void loadCatalog(false);
  }, [loadCatalog]);

  const detected = bootstrap?.detectedEngines ?? [];
  const installed = bootstrap?.installedKernels ?? [];
  const activeMap = bootstrap?.prefs.activeKernels ?? {};
  const activeChromium = detected.find((e) => e.family === 'chromium');
  const activeFpKernel = installed.find((k) => k.family === 'chromium' && k.isFingerprintPatched);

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

  const handleSaveCustomPath = async () => {
    if (!pathModalFamily) return;
    try {
      await api.setCustomEnginePath(pathModalFamily, customPathVal.trim());
      setPathModalFamily(null);
      await refreshState();
      toast.success('已更新自定义内核可执行文件路径');
    } catch (e) {
      toast.error(String(e));
    }
  };

  const handlePickZip = async () => {
    if (!isTauriRuntime()) return;
    const { open } = await import('@tauri-apps/plugin-dialog');
    const selected = await open({
      title: '选择本地内核 .zip 压缩包',
      filters: [{ name: 'Kernel ZIP', extensions: ['zip'] }],
    });
    if (selected && !Array.isArray(selected)) {
      setZipPath(selected);
    }
  };

  const handleInstallZip = async () => {
    if (!zipPath.trim()) {
      toast.warning('请选择或输入本地 .zip 路径');
      return;
    }
    setZipBusy(true);
    try {
      await api.installKernelFromZip(
        zipFamily,
        zipName.trim() || 'Local Kernel',
        zipVersion.trim() || 'custom',
        zipPath.trim()
      );
      setZipModalOpen(false);
      setZipPath('');
      await refreshState();
      toast.success('已成功解压并登记本地真实内核');
    } catch (e) {
      toast.error(String(e));
    } finally {
      setZipBusy(false);
    }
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
              优先使用 C++ 底层指纹版 Fingerprint-Chromium，其次无缝调用本机 Chrome / Edge / Brave（持久 CDP + 深度 Stealth 注入），并支持高风控场景可选 Camoucat (Gecko C++)。
            </div>
          </div>
        </div>

        {/* Section 1: Detected Local Engines */}
        <section className="flex flex-col gap-2.5">
          <div className="flex items-center justify-between gap-2">
            <h2 className="m-0 text-[14.5px] font-semibold text-ink">本机已探测内核引擎</h2>
            <Button size="xs" variant="outline" onClick={() => setZipModalOpen(true)}>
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
                  {eng.capabilities.map((cap) => (
                    <Badge key={cap}>{cap}</Badge>
                  ))}
                </div>
                <div className="mt-auto flex justify-end pt-3">
                  <Button
                    size="xs"
                    variant="outline"
                    onClick={() => {
                      setPathModalFamily(eng.family);
                      setCustomPathVal(eng.customPath || eng.path || '');
                    }}
                  >
                    <Settings2 className="h-3 w-3" />
                    <span>指定自定义 .exe 路径</span>
                  </Button>
                </div>
              </div>
            ))}
          </div>
        </section>

        {/* Section 1.5: Kernel Fingerprint Health Check */}
        <section
          data-testid="kernel-health-panel"
          className="rounded-[12px] border border-hairline bg-canvas p-4 flex flex-col gap-2.5"
        >
          <div className="flex flex-wrap items-center justify-between gap-2">
            <div className="flex flex-wrap items-center gap-2">
              <ShieldCheck
                className={
                  activeChromium?.isFingerprintPatched
                    ? 'h-4 w-4 text-success'
                    : 'h-4 w-4 text-accent'
                }
              />
              <span className="text-[14px] font-semibold text-ink">内核指纹健康体检</span>
              <Badge variant={activeChromium?.isFingerprintPatched ? 'success' : 'accent'}>
                {activeChromium?.isFingerprintPatched
                  ? `C++ 底层指纹核激活 · ${activeChromium.version}`
                  : `CDP + Stealth 回退模式 · ${activeChromium?.detectedName || 'Chromium'} ${activeChromium?.version || ''}`}
              </Badge>
            </div>
            {activeFpKernel && (
              <span className="tabular-nums text-[11.5px] text-ink-muted">
                磁盘占用 {formatBytes(activeFpKernel.diskSizeBytes || 0)} · SHA-256{' '}
                {activeFpKernel.sha256 ? `${activeFpKernel.sha256.slice(0, 12)}…` : '已校验'}
              </span>
            )}
          </div>
          <p className="m-0 text-[12px] text-ink-secondary leading-relaxed">
            {activeChromium?.isFingerprintPatched
              ? '当前已命中真 C++ 指纹内核：Canvas、WebGL、Audio、ClientRects、Fonts、HardwareConcurrency、Timezone 与 Accept-Language 全部由 Blink/Skia 底层原生直出，自动停用冲突 JS 原型链覆写以保持环境一致性。'
              : activeFpKernel
                ? '当前已手动切换为本机浏览器（CDP + Stealth 注入模式）；本机已安装 C++ 指纹版 Fingerprint-Chromium，可在下方「多版本内核快速切换」中一键切回底层指纹核。'
                : '当前本机尚未安装 C++ 指纹版 Fingerprint-Chromium，系统正以持久 CDP + Stealth 注入模式运行本机浏览器。建议从下方目录一键下载安装 Fingerprint-Chromium 获得底层防关联能力。'}
          </p>
          <div className="flex flex-wrap gap-1.5">
            {[
              { label: '--fingerprint=<seed>', ok: Boolean(activeChromium?.isFingerprintPatched) },
              {
                label: '--fingerprint-platform / brand=Chrome',
                ok: Boolean(activeChromium?.isFingerprintPatched),
              },
              {
                label: '--fingerprint-hardware-concurrency',
                ok: Boolean(activeChromium?.isFingerprintPatched),
              },
              {
                label: '--timezone / --lang / --accept-lang',
                ok: Boolean(activeChromium?.isFingerprintPatched),
              },
              { label: '--disable-non-proxied-udp (WebRTC 防泄漏)', ok: true },
              {
                label: activeChromium?.isFingerprintPatched
                  ? '原生隐身（无 AutomationControlled 横幅）'
                  : '--disable-blink-features=AutomationControlled',
                ok: true,
              },
            ].map((item) => (
              <Badge key={item.label} variant={item.ok ? 'success' : 'default'}>
                {item.ok ? '✓ ' : '○ '}
                {item.label}
              </Badge>
            ))}
          </div>
        </section>

        {/* Section 2: Installed Managed & Switchable Local Kernels */}
        {(installed.length > 0 || activeChromium?.systemPath) && (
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
                        {k.sha256 && <Badge variant="accent">SHA-256 已校验</Badge>}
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
                    </div>
                    <div className="flex items-center gap-1.5 shrink-0">
                      {!isActive && (
                        <Button
                          size="xs"
                          variant="outline"
                          className="border-accent/35 text-accent hover:bg-accent-soft"
                          data-testid={`activate-kernel-${k.id}`}
                          onClick={async () => {
                            await api.setActiveKernel(k.family, k.id);
                            await refreshState();
                            toast.success(`已设为 ${k.family} 默认激活内核`);
                          }}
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
                                onClick={async () => {
                                  setRemoveConfirmId(null);
                                  await api.removeInstalledKernel(k.id);
                                  await refreshState();
                                  toast.success('已删除托管内核');
                                }}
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
                        onClick={async () => {
                          await api.setActiveKernel('chromium', SYSTEM_KERNEL_ID);
                          await refreshState();
                          toast.success(
                            `已切换默认 Chromium 为本机 ${activeChromium.systemName || 'Chrome'}`
                          );
                        }}
                      >
                        切换为默认
                      </Button>
                    )}
                </div>
              )}
            </div>
          </section>
        )}

        {/* Section 3: Online GitHub Releases Catalog */}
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
      </div>

      {/* Custom Exe Path Dialog */}
      <Dialog
        open={Boolean(pathModalFamily)}
        onOpenChange={(open) => {
          if (!open) setPathModalFamily(null);
        }}
        width={520}
        title={`自定义 ${pathModalFamily === 'camoucat' ? 'Camoucat' : 'Chromium'} 可执行文件路径`}
        footer={
          <>
            <Button variant="outline" onClick={() => setPathModalFamily(null)}>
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

      {/* Local ZIP Kernel Import Dialog */}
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
            <Button variant="outline" onClick={() => void handlePickZip()}>
              浏览
            </Button>
          </div>
        </div>
      </Dialog>
    </div>
  );
};
