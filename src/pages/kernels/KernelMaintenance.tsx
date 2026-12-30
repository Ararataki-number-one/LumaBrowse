import { useState } from 'react';
import { AlertTriangle, Clock, RefreshCw, ShieldCheck, Wrench } from 'lucide-react';
import { api } from '../../api/client';
import type { Preferences } from '../../api/types';
import { Badge, Button, Select, Switch, toast } from '../../components/ui';
import { useAppStore } from '../../store/useAppStore';
import { formatBytes, formatTimestamp } from '../../theme/tokens';
import type { KernelInventory } from './useKernelInventory';

interface KernelMaintenanceProps extends Pick<
  KernelInventory,
  'healthReport' | 'setHealthReport' | 'loadCatalog' | 'loadHealth'
> {
  prefs: Preferences | undefined;
}

export function KernelMaintenance({
  prefs,
  healthReport,
  setHealthReport,
  loadCatalog,
  loadHealth,
}: KernelMaintenanceProps) {
  const refreshState = useAppStore((s) => s.refreshState);
  const [maintenanceBusy, setMaintenanceBusy] = useState(false);
  const [repairBusy, setRepairBusy] = useState(false);
  const [savingSchedule, setSavingSchedule] = useState(false);

  const handleUpdateSchedulePref = async (patch: {
    kernelAutoCheckUpdates?: boolean;
    kernelUpdateIntervalHours?: number;
    kernelAutoPullServo?: boolean;
  }) => {
    if (!prefs) return;
    setSavingSchedule(true);
    try {
      await useAppStore.getState().savePreferences(patch);
      const saved = useAppStore.getState().bootstrap?.prefs;
      if (saved && Object.entries(patch).every(([key, value]) => Reflect.get(saved, key) === value))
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

  return (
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
  );
}
