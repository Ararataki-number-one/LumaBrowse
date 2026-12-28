import React, { useCallback, useEffect, useState } from 'react';
import {
  AlertTriangle,
  ArrowUpCircle,
  Check,
  CheckCircle2,
  Clock,
  Cpu,
  Download,
  FolderArchive,
  RefreshCw,
  Settings2,
  ShieldCheck,
  Trash2,
  Wrench,
  XCircle,
} from 'lucide-react';
import { api, isTauriRuntime } from '../api/client';
import type { CatalogKernel, EngineFamily, KernelMaintenanceReport } from '../api/types';
import { useAppStore } from '../store/useAppStore';
import { SYSTEM_KERNEL_ID, formatBytes, formatEta, formatTimestamp } from '../theme/tokens';
import { Badge, Button, Dialog, Input, Popover, Select, Switch, toast } from '../components/ui';

export const KernelsPage: React.FC = () => {
  const bootstrap = useAppStore((s) => s.bootstrap);
  const kernelDownloads = useAppStore((s) => s.kernelDownloads);
  const refreshState = useAppStore((s) => s.refreshState);

  const [catalog, setCatalog] = useState<CatalogKernel[]>([]);
  const [catalogLoading, setCatalogLoading] = useState(false);
  const [healthReport, setHealthReport] = useState<KernelMaintenanceReport | null>(null);
  const [maintenanceBusy, setMaintenanceBusy] = useState(false);
  const [repairBusy, setRepairBusy] = useState(false);
  const [savingSchedule, setSavingSchedule] = useState(false);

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

  const loadHealth = useCallback(async (force = false) => {
    try {
      const report = await api.inspectKernelsHealth(force);
      setHealthReport(report);
    } catch {
      // Ignore offline/mock transient errors
    }
  }, []);

  useEffect(() => {
    void loadCatalog(false);
    void loadHealth(false);
    let unlisten: (() => void) | undefined;
    void api
      .onKernelMaintenanceUpdated((report) => {
        setHealthReport(report);
      })
      .then((fn) => {
        unlisten = fn;
      });
    return () => {
      if (unlisten) unlisten();
    };
  }, [loadCatalog, loadHealth]);

  const detected = bootstrap?.detectedEngines ?? [];
  const installed = bootstrap?.installedKernels ?? [];
  const prefs = bootstrap?.prefs;
  const activeMap = prefs?.activeKernels ?? {};
  const activeChromium = detected.find((e) => e.family === 'chromium');
  const activeServo = detected.find((e) => e.family === 'servo');
  const activeFpKernel = installed.find((k) => k.family === 'chromium' && k.isFingerprintPatched);

  const handleUpdateSchedulePref = async (patch: {
    kernelAutoCheckUpdates?: boolean;
    kernelUpdateIntervalHours?: number;
    kernelAutoPullServo?: boolean;
  }) => {
    if (!prefs) return;
    setSavingSchedule(true);
    try {
      await api.savePrefs({ ...prefs, ...patch });
      await refreshState();
      toast.success('已保存内核定时更新策略');
    } catch (e) {
      toast.error(`保存定时策略失败：${String(e)}`);
    } finally {
      setSavingSchedule(false);
    }
  };

  const handleCheckUpdatesNow = async () => {
    setMaintenanceBusy(true);
    try {
      const report = await api.checkKernelUpdatesNow(prefs?.kernelAutoPullServo ?? false);
      setHealthReport(report);
      await loadCatalog(false);
      await refreshState();
      if (report.brokenCount > 0) {
        toast.warning(`巡检发现 ${report.brokenCount} 个受损内核，请点击「重装维修」或「清理修复异常」`);
      } else if (report.updatesAvailable > 0) {
        toast.info(`发现 ${report.updatesAvailable} 个上游内核新版，可在下方一键拉取升级`);
      } else {
        toast.success('内核巡检完成：全部已安装内核均为健康且最新状态');
      }
    } catch (e) {
      toast.error(`巡检更新失败：${String(e)}`);
    } finally {
      setMaintenanceBusy(false);
    }
  };

  const handleRepairStorage = async () => {
    setRepairBusy(true);
    try {
      const res = await api.repairKernelStorage();
      await refreshState();
      await loadHealth(false);
      toast.success(
        `维修完成：清理临时残留 ${res.removedOrphanEntries} 项、剔除损坏清单 ${res.prunedManifestEntries} 项、释放 ${formatBytes(res.reclaimedBytes)}`
      );
    } catch (e) {
      toast.error(`内核清理维修失败：${String(e)}`);
    } finally {
      setRepairBusy(false);
    }
  };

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
              优先使用 C++ 底层指纹版 Fingerprint-Chromium，其次无缝调用本机 Chrome / Edge / Brave（持久 CDP + 深度 Stealth 注入），并支持高风控 Camoucat (Gecko C++) 与 100% Rust 并行渲染引擎 Servo（全量 46 项指纹 --userscripts + 原生 prefs.json + 定时拉取更新与自检维修）。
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
                  {eng.family === 'servo' && <Badge variant="accent">Rust 原生内核</Badge>}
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

        {/* Section 1.2: Scheduled Kernel Update & Maintenance Repair Center */}
        <section
          data-testid="kernel-maintenance-panel"
          className="rounded-[12px] border border-hairline bg-canvas p-4 flex flex-col gap-3"
        >
          <div className="flex flex-wrap items-center justify-between gap-2">
            <div className="flex flex-wrap items-center gap-2">
              <Wrench className="h-4 w-4 text-accent" />
              <span className="text-[14px] font-semibold text-ink">
                内核定时拉取更新与健康维修中心
              </span>
              {healthReport && (
                <>
                  <Badge variant={healthReport.brokenCount > 0 ? 'danger' : 'success'}>
                    {healthReport.brokenCount > 0
                      ? `发现 ${healthReport.brokenCount} 个受损需维修`
                      : `健康 ${healthReport.healthyCount} / ${healthReport.totalInstalled}`}
                  </Badge>
                  {healthReport.updatesAvailable > 0 && (
                    <Badge variant="accent">可拉取 {healthReport.updatesAvailable} 个新版</Badge>
                  )}
                  {healthReport.orphanTempCount > 0 && (
                    <Badge variant="warning">
                      残留分片 {healthReport.orphanTempCount} 项 (
                      {formatBytes(healthReport.orphanTempBytes)})
                    </Badge>
                  )}
                </>
              )}
            </div>
            <div className="flex flex-wrap items-center gap-1.5">
              <Button
                size="xs"
                variant="outline"
                data-testid="kernel-inspect-health-btn"
                onClick={() => void loadHealth(false).then(() => toast.info('已完成本地内核 PE 文件头与清单体检'))}
              >
                <ShieldCheck className="h-3 w-3" />
                <span>深度体检</span>
              </Button>
              <Button
                size="xs"
                variant="outline"
                data-testid="kernel-check-updates-btn"
                loading={maintenanceBusy}
                onClick={() => void handleCheckUpdatesNow()}
              >
                <RefreshCw className="h-3 w-3" />
                <span>立即拉取检查更新</span>
              </Button>
              <Button
                size="xs"
                variant="outline"
                data-testid="kernel-repair-storage-btn"
                loading={repairBusy}
                onClick={() => void handleRepairStorage()}
              >
                <Wrench className="h-3 w-3" />
                <span>一键清理修复异常</span>
              </Button>
            </div>
          </div>

          <div className="flex flex-wrap items-center justify-between gap-3 rounded-[10px] border border-hairline bg-subtle/60 px-3.5 py-2.5">
            <div className="flex flex-wrap items-center gap-3">
              <label className="flex items-center gap-2 text-[12px] text-ink cursor-pointer">
                <Switch
                  size="sm"
                  aria-label="定时检查上游内核更新"
                  data-testid="kernel-auto-check-switch"
                  disabled={savingSchedule || !prefs}
                  checked={prefs?.kernelAutoCheckUpdates ?? true}
                  onCheckedChange={(v) => void handleUpdateSchedulePref({ kernelAutoCheckUpdates: v })}
                />
                <span>后台定时拉取上游内核更新</span>
              </label>

              <div className="flex items-center gap-1.5 text-[12px] text-ink-secondary">
                <Clock className="h-3.5 w-3.5 text-ink-muted" />
                <span>巡检周期</span>
                <div style={{ width: 112 }}>
                  <Select
                    size="sm"
                    aria-label="内核巡检周期"
                    data-testid="kernel-interval-select"
                    className="w-full"
                    disabled={savingSchedule || !prefs || !(prefs.kernelAutoCheckUpdates ?? true)}
                    value={String(prefs?.kernelUpdateIntervalHours ?? 24)}
                    onValueChange={(v) => {
                      const hrs = Number(v);
                      if (Number.isFinite(hrs) && hrs > 0) {
                        void handleUpdateSchedulePref({ kernelUpdateIntervalHours: hrs });
                      }
                    }}
                    options={[
                      { value: '6', label: '每 6 小时' },
                      { value: '12', label: '每 12 小时' },
                      { value: '24', label: '每 24 小时' },
                      { value: '72', label: '每 3 天' },
                      { value: '168', label: '每 7 天' },
                    ]}
                  />
                </div>
              </div>

              <label className="flex items-center gap-2 text-[12px] text-ink cursor-pointer">
                <Switch
                  size="sm"
                  aria-label="Servo (Rust) 发现新版时自动后台拉取更新"
                  data-testid="kernel-auto-pull-servo-switch"
                  disabled={savingSchedule || !prefs || !(prefs.kernelAutoCheckUpdates ?? true)}
                  checked={prefs?.kernelAutoPullServo ?? false}
                  onCheckedChange={(v) => void handleUpdateSchedulePref({ kernelAutoPullServo: v })}
                />
                <span>Servo (Rust) 发现新版自动静默拉取并切换（仅空闲时）</span>
              </label>
            </div>

            <span className="tabular-nums text-[11.5px] text-ink-muted">
              上次巡检：{formatTimestamp(prefs?.lastKernelCheckAt || healthReport?.checkedAt || 0)}
            </span>
          </div>

          {healthReport && healthReport.brokenActiveFamilies.length > 0 && (
            <div className="flex items-start gap-2 rounded-[8px] border border-danger/35 bg-danger-soft px-3 py-1.5 text-[12px] text-danger">
              <AlertTriangle className="h-3.5 w-3.5 mt-0.5 shrink-0" />
              <span>
                检测到默认激活内核指针失效（{healthReport.brokenActiveFamilies.join(', ')}
                ），建议点击「一键清理修复异常」自动回退至健康版本或点击下方「重装维修」。
              </span>
            </div>
          )}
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
              {
                label: 'Servo Rust 46 项指纹 (--userscripts + prefs.json + WebRTC/时区/地理)',
                ok: Boolean(activeServo?.available),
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
        title={`自定义 ${
          pathModalFamily === 'camoucat'
            ? 'Camoucat'
            : pathModalFamily === 'servo'
              ? 'Servo (Rust)'
              : 'Chromium'
        } 可执行文件路径`}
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
            <Button variant="outline" onClick={() => void handlePickZip()}>
              浏览
            </Button>
          </div>
        </div>
      </Dialog>
    </div>
  );
};
