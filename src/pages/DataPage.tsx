import { useFields } from '../store/bootstrap/selectors';
import React, { useCallback, useEffect, useMemo, useState } from 'react';
import {
  AlertTriangle,
  CheckCircle2,
  Database,
  FileSpreadsheet,
  FileText,
  FolderOpen,
  HardDrive,
  RefreshCw,
  ShieldCheck,
  Sparkles,
  Wrench,
} from 'lucide-react';
import { api, isTauriRuntime } from '../api/client';
import type {
  BackupPreview,
  CompactDatabaseReport,
  IntegrityHealthReport,
  LpenvExportReport,
  LpenvImportReport,
  LpenvPreviewReport,
  MigrationReport,
  ProfileConfig,
  StorageUsageReport,
} from '../api/types';
import { cn } from '../lib/cn';
import { useAppStore } from '../store/useAppStore';
import { formatBytes, formatProfileCode } from '../theme/tokens';

import { Badge, Button, Dialog, SegmentedTabs, Textarea, Tooltip, toast } from '../components/ui';

const MigrationPreview = React.lazy(() => import('./DataRows'));
import { singleFlight } from '../store/bootstrap/coordinator';
const storageRead = singleFlight(api.analyzeStorageUsage);
const integrityRead = singleFlight(api.runIntegrityHealthCheck);
let checkRevision = 0;
function invalidateChecks() {
  checkRevision++;
  storageRead.invalidate();
  integrityRead.invalidate();
}
type DataTab = 'health' | 'backup' | 'migrate';

const BackupSection = React.lazy(() => import('./BackupSection'));
const MigrationSection = React.lazy(() => import('./MigrationSection'));

export type DataPageModel = ReturnType<typeof useDataPageModel>;
function useDataPageModel() {
  const bootstrap = useFields('profiles', 'dpapi', 'routes');
  const refreshState = useAppStore((s) => s.refreshState);

  const [activeTab, setActiveTab] = useState<DataTab>('health');

  const [migrating, setMigrating] = useState(false);
  const [migrationReport, setMigrationReport] = useState<MigrationReport | null>(null);
  const [v12PathPopover, setV12PathPopover] = useState(false);
  const [v12ManualPath, setV12ManualPath] = useState('');
  const [backupPathPopover, setBackupPathPopover] = useState(false);
  const [backupManualPath, setBackupManualPath] = useState('');

  // Batch settings import
  const [importModalOpen, setImportModalOpen] = useState(false);
  const [importText, setImportText] = useState('');
  const [importPreview, setImportPreview] = useState<ProfileConfig[]>([]);

  // Per-profile backup/restore
  const [backupProfileId, setBackupProfileId] = useState<number | undefined>(
    bootstrap?.profiles[0]?.id
  );
  const [encryptBackup, setEncryptBackup] = useState(true);
  const [restorePreview, setRestorePreview] = useState<{
    profileId: number;
    path: string;
    preview: BackupPreview;
  } | null>(null);

  // Local storage usage analysis & non-destructive cache pruner
  const [storageReport, setStorageReport] = useState<StorageUsageReport | null>(null);
  const [storageLoading, setStorageLoading] = useState(false);
  const [pruningAll, setPruningAll] = useState(false);
  const [pruningId, setPruningId] = useState<number | null>(null);

  // Data integrity health check & safe self-repair + online redb compaction + sanitized log export
  const [integrityReport, setIntegrityReport] = useState<IntegrityHealthReport | null>(null);
  const [integrityChecking, setIntegrityChecking] = useState(false);
  const [integrityRepairing, setIntegrityRepairing] = useState(false);
  const [compactingDb, setCompactingDb] = useState(false);
  const [compactReport, setCompactReport] = useState<CompactDatabaseReport | null>(null);
  const [exportingLogs, setExportingLogs] = useState<string | null>(null);

  // Cross-platform .lpenv (age-encryption.org/v1) state
  const [lpenvMode, setLpenvMode] = useState<'export' | 'import'>('export');
  const [lpenvSelectedIds, setLpenvSelectedIds] = useState<number[]>([]);
  const [lpenvExportPass, setLpenvExportPass] = useState('');
  const [lpenvExportRecipient, setLpenvExportRecipient] = useState('');
  const [lpenvExportArmored, setLpenvExportArmored] = useState(false);
  const [lpenvExportBusy, setLpenvExportBusy] = useState(false);
  const [lpenvExportReport, setLpenvExportReport] = useState<LpenvExportReport | null>(null);
  const [lpenvExportPathPopover, setLpenvExportPathPopover] = useState(false);
  const [lpenvManualExportPath, setLpenvManualExportPath] = useState('');

  const [lpenvImportPath, setLpenvImportPath] = useState('');
  const [lpenvImportPathPopover, setLpenvImportPathPopover] = useState(false);
  const [lpenvImportPass, setLpenvImportPass] = useState('');
  const [lpenvImportIdentity, setLpenvImportIdentity] = useState('');
  const [lpenvPreviewBusy, setLpenvPreviewBusy] = useState(false);
  const [lpenvPreview, setLpenvPreview] = useState<LpenvPreviewReport | null>(null);
  const [lpenvSelectedUuids, setLpenvSelectedUuids] = useState<string[]>([]);
  const [lpenvImportBusy, setLpenvImportBusy] = useState(false);
  const [lpenvImportReport, setLpenvImportReport] = useState<LpenvImportReport | null>(null);

  const loadStorageUsage = useCallback(async () => {
    setStorageLoading(true);
    try {
      const ticket = checkRevision;
      const rep = await storageRead();
      if (ticket !== checkRevision) return;
      setStorageReport(rep || null);
    } catch (e) {
      toast.error(String(e));
    } finally {
      setStorageLoading(false);
    }
  }, []);

  const runIntegrityCheck = useCallback(async (silent = false) => {
    setIntegrityChecking(true);
    try {
      const ticket = checkRevision;
      const rep = await integrityRead();
      if (ticket !== checkRevision) return;
      setIntegrityReport(rep || null);
      if (!silent && rep) {
        if (rep.healthy) {
          toast.success(
            `完整性体检通过：redb 正常 · ${rep.dpapiHealthy}/${rep.dpapiChecked} 条 DPAPI 密文校验无损`
          );
        } else {
          toast.warning(`检测到 ${rep.issues.length} 项数据一致性异常，可点击一键安全修复`);
        }
      }
    } catch (e) {
      if (!silent) toast.error(String(e));
    } finally {
      setIntegrityChecking(false);
    }
  }, []);

  const handleRepairIntegrity = async () => {
    setIntegrityRepairing(true);
    try {
      const res = await api.repairIntegrityIssues();
      invalidateChecks();
      if (res?.reportAfter) {
        setIntegrityReport(res.reportAfter);
      }
      await loadStorageUsage();
      await refreshState();
      toast.success(
        `安全自愈完成：清理 ${res.removedMissingExtensions} 个缺失扩展、${
          res.cleanedDanglingRefs
        } 处悬挂引用、${res.removedOrphanDirs} 个孤立会话目录（释放 ${formatBytes(res.freedBytes)}）`
      );
    } catch (e) {
      toast.error(String(e));
    } finally {
      setIntegrityRepairing(false);
    }
  };

  const handleCompactDatabase = async () => {
    setCompactingDb(true);
    try {
      const rep = await api.compactDatabase();
      invalidateChecks();
      setCompactReport(rep || null);
      await loadStorageUsage();
      await runIntegrityCheck(true);
      await refreshState();
      if (rep) {
        toast.success(
          `数据库紧缩完成：${formatBytes(rep.beforeBytes)} → ${formatBytes(
            rep.afterBytes
          )}（释放 ${formatBytes(rep.freedBytes)}）`
        );
      }
    } catch (e) {
      toast.error(String(e));
    } finally {
      setCompactingDb(false);
    }
  };

  const handleExportActivityLogs = async (format: 'json' | 'csv') => {
    setExportingLogs(format);
    try {
      if (isTauriRuntime()) {
        const { save } = await import('@tauri-apps/plugin-dialog');
        const dest = await save({
          title: `导出脱敏操作日志 (${format.toUpperCase()})`,
          defaultPath: `lumabrowse-activity-logs.${format}`,
          filters: [{ name: format.toUpperCase(), extensions: [format] }],
        });
        if (!dest) return;
        await api.exportActivityLogs(format, dest);
        toast.success(`已导出脱敏 ${format.toUpperCase()} 操作日志（已自动抹除凭据与 Token）`);
      } else {
        const content = await api.exportActivityLogs(format);
        if (navigator.clipboard && content) {
          await navigator.clipboard.writeText(content);
        }
        toast.success(`已生成脱敏 ${format.toUpperCase()} 日志并复制到剪贴板`);
      }
    } catch (e) {
      toast.error(String(e));
    } finally {
      setExportingLogs(null);
    }
  };

  useEffect(() => {
    void loadStorageUsage();
    void runIntegrityCheck(true);
  }, [loadStorageUsage, runIntegrityCheck]);

  const handlePruneCaches = async (profileIds?: number[]) => {
    if (profileIds && profileIds.length === 1) {
      setPruningId(profileIds[0]);
    } else {
      setPruningAll(true);
    }
    try {
      const res = await api.pruneProfileCaches(profileIds);
      invalidateChecks();
      await loadStorageUsage();
      await refreshState();
      if (res && res.freedBytes > 0) {
        toast.success(
          `安全缓存瘦身完成：清理 ${res.cleanedProfiles} 个窗口，释放 ${formatBytes(
            res.freedBytes
          )}（Cookie 与登录态 100% 保留）`
        );
      } else if (res && res.skippedRunning > 0) {
        toast.info(`跳过 ${res.skippedRunning} 个正在运行的窗口，无闲置缓存可清理`);
      } else {
        toast.info('当前所有闲置窗口缓存均已处于精简状态');
      }
    } catch (e) {
      toast.error(String(e));
    } finally {
      setPruningAll(false);
      setPruningId(null);
    }
  };

  const profiles = useMemo(
    () => bootstrap?.profiles.filter((p) => p.trashed === 0 && !p.archived) ?? [],
    [bootstrap?.profiles]
  );

  // Initialize .lpenv default export selection to synced profiles (or all active profiles)
  useEffect(() => {
    if (profiles.length === 0) return;
    const synced = profiles.filter((p) => p.syncToPhone).map((p) => p.id);
    setLpenvSelectedIds((prev) =>
      prev.length ? prev : synced.length > 0 ? synced : profiles.slice(0, 8).map((p) => p.id)
    );
  }, [profiles]);

  const handleExportLpenv = async (explicitPath?: string) => {
    if (lpenvSelectedIds.length === 0) {
      toast.warning('请至少选择一个要导出的浏览器环境');
      return;
    }
    if (!lpenvExportPass.trim() && !lpenvExportRecipient.trim()) {
      toast.warning('请设置加密口令或填写对端 X25519 公钥（age1...）');
      return;
    }
    let outputPath = explicitPath?.trim() || '';
    if (!outputPath) {
      if (!isTauriRuntime()) {
        toast.info('桌面运行态下将弹出系统文件保存框导出 .lpenv 跨端加密包');
        return;
      }
      const { save } = await import('@tauri-apps/plugin-dialog');
      const picked = await save({
        title: '导出跨端加密包 (.lpenv · age v1)',
        defaultPath: 'lumapocket-envs.lpenv',
        filters: [{ name: 'LumaPocket Encrypted Bundle', extensions: ['lpenv'] }],
      });
      if (!picked) return;
      outputPath = picked;
    }

    setLpenvExportBusy(true);
    try {
      const report = await api.syncExportLpenv(
        lpenvSelectedIds,
        outputPath,
        lpenvExportPass.trim() || null,
        lpenvExportRecipient.trim() || null,
        lpenvExportArmored
      );
      setLpenvExportReport(report);
      setLpenvExportPathPopover(false);
      setLpenvExportPass('');
      toast.success(
        `已导出 ${report.environmentCount} 个环境至 .lpenv（age v1 · ${formatBytes(
          report.bytesWritten
        )}）`
      );
    } catch (e) {
      toast.error(`导出 .lpenv 失败：${String(e)}`);
    } finally {
      setLpenvExportBusy(false);
    }
  };

  const handlePickLpenvFile = async () => {
    if (!isTauriRuntime()) {
      toast.info('桌面运行态下将弹出系统文件选择框选取 .lpenv 加密包');
      return;
    }
    const { open } = await import('@tauri-apps/plugin-dialog');
    const picked = await open({
      title: '选择跨端加密包 (.lpenv)',
      filters: [{ name: 'LumaPocket Encrypted Bundle', extensions: ['lpenv', 'age'] }],
    });
    if (picked && !Array.isArray(picked)) {
      setLpenvImportPath(picked);
      setLpenvPreview(null);
      setLpenvImportReport(null);
    }
  };

  const handlePreviewLpenv = async () => {
    if (!lpenvImportPath.trim()) {
      toast.warning('请先选择或填写 .lpenv 文件路径');
      return;
    }
    if (!lpenvImportPass.trim() && !lpenvImportIdentity.trim()) {
      toast.warning('请输入解密口令或 X25519 私钥');
      return;
    }
    setLpenvPreviewBusy(true);
    try {
      const rep = await api.syncPreviewLpenv(
        lpenvImportPath.trim(),
        lpenvImportPass.trim() || null,
        lpenvImportIdentity.trim() || null
      );
      setLpenvPreview(rep);
      setLpenvSelectedUuids(rep.environments.map((e) => e.syncUuid));
      setLpenvImportReport(null);
      toast.success(
        `已解密校验 ${rep.totalEnvironments} 个环境（新增 ${rep.newCount} · 更新 ${rep.updateCount}）`
      );
    } catch (e) {
      setLpenvPreview(null);
      toast.error(`解密预览失败：${String(e)}`);
    } finally {
      setLpenvPreviewBusy(false);
    }
  };

  const handleCommitLpenvImport = async () => {
    if (!lpenvPreview || lpenvSelectedUuids.length === 0) {
      toast.warning('请至少勾选一个要导入的环境');
      return;
    }
    setLpenvImportBusy(true);
    try {
      const rep = await api.syncImportLpenv(
        lpenvImportPath.trim(),
        lpenvSelectedUuids,
        lpenvImportPass.trim() || null,
        lpenvImportIdentity.trim() || null
      );
      setLpenvImportReport(rep);
      invalidateChecks();
      setLpenvPreview(null);
      setLpenvImportPass('');
      setLpenvImportIdentity('');
      await refreshState();
      toast.success(
        `导入完成：新增 ${rep.createdProfiles} 个、更新 ${rep.updatedProfiles} 个环境（Cookie ${rep.cookiesStaged} 条 · 桌面 46 项指纹保持原样）`
      );
    } catch (e) {
      toast.error(`导入 .lpenv 失败：${String(e)}`);
    } finally {
      setLpenvImportBusy(false);
    }
  };

  const handleMigrateV12 = async (customPick = false, explicitPath?: string) => {
    setMigrating(true);
    try {
      let sourcePath: string | undefined = explicitPath;
      if (!sourcePath && customPick && isTauriRuntime()) {
        const { open } = await import('@tauri-apps/plugin-dialog');
        const sel = await open({
          title: '选择 LumaBrowse v1.2 profiles.json',
          filters: [{ name: 'JSON', extensions: ['json'] }],
        });
        if (!sel || Array.isArray(sel)) {
          setMigrating(false);
          return;
        }
        sourcePath = sel;
      }
      const report = await api.importV12Data(sourcePath);
      invalidateChecks();
      setMigrationReport(report || null);
      setV12PathPopover(false);
      await refreshState();
      toast.success('已完成 v1.2 数据无损迁移');
    } catch (e) {
      toast.error(String(e));
    } finally {
      setMigrating(false);
    }
  };

  const handleExportSettings = async () => {
    try {
      if (!isTauriRuntime()) {
        toast.info('桌面运行态下将弹出保存对话框导出脱敏配置文件');
        return;
      }
      const { save } = await import('@tauri-apps/plugin-dialog');
      const dest = await save({
        title: '导出 LumaBrowse v3 配置（不含敏感凭据明文）',
        defaultPath: 'lumabrowse-settings.json',
      });
      if (!dest) return;
      const n = await api.exportSettingsJson(dest);
      toast.success(`已安全导出 ${n} 个窗口配置`);
    } catch (e) {
      toast.error(String(e));
    }
  };

  const handlePreviewSettingsImport = async () => {
    if (!importText.trim()) {
      toast.warning('请粘贴 JSON / CSV / TSV 文本');
      return;
    }
    try {
      const parsed = await api.importSettingsPreview(importText.trim());
      setImportPreview(parsed || []);
      toast.success(`已解析 ${parsed?.length ?? 0} 条待导入窗口配置`);
    } catch (e) {
      toast.error(String(e));
    }
  };

  const handleCommitSettingsImport = async () => {
    try {
      const ids = await api.importSettingsCommit(importText.trim());
      invalidateChecks();
      setImportModalOpen(false);
      setImportText('');
      setImportPreview([]);
      await refreshState();
      toast.success(`已导入 ${ids?.length ?? 0} 个浏览器窗口`);
    } catch (e) {
      toast.error(String(e));
    }
  };

  const handleExportProfileBackup = async () => {
    const targetId = backupProfileId || profiles[0]?.id;
    if (!targetId) {
      toast.warning('请先选择目标窗口');
      return;
    }
    if (!isTauriRuntime()) {
      toast.info('桌面运行态下将弹出保存对话框导出单窗口备份');
      return;
    }
    try {
      const { save } = await import('@tauri-apps/plugin-dialog');
      const dest = await save({
        title: '导出单窗口备份文件',
        defaultPath: `profile-${targetId}.lumabak.json`,
      });
      if (!dest) return;
      await api.exportProfileBackup(targetId, dest, encryptBackup);
      toast.success(encryptBackup ? '已导出 DPAPI 加密单窗口备份' : '已导出单窗口配置备份');
    } catch (e) {
      toast.error(String(e));
    }
  };

  const handlePreviewProfileRestore = async (explicitPath?: string) => {
    const targetId = backupProfileId || profiles[0]?.id;
    if (!targetId) {
      toast.warning('请先选择目标窗口');
      return;
    }
    if (!explicitPath && !isTauriRuntime()) {
      toast.info('桌面运行态下将弹出文件选择框进行备份差异预览');
      return;
    }
    try {
      let sel = explicitPath;
      if (!sel) {
        const { open } = await import('@tauri-apps/plugin-dialog');
        const picked = await open({
          title: '选择窗口备份文件预览差异',
          filters: [{ name: 'Backup JSON', extensions: ['json'] }],
        });
        if (!picked || Array.isArray(picked)) return;
        sel = picked;
      }
      const preview = await api.previewProfileBackup(targetId, sel);
      setBackupPathPopover(false);
      setRestorePreview({ profileId: targetId, path: sel, preview });
    } catch (e) {
      toast.error(String(e));
    }
  };

  return {
    bootstrap,
    refreshState,
    activeTab,
    setActiveTab,
    importModalOpen,
    setImportModalOpen,
    importText,
    setImportText,
    importPreview,
    restorePreview,
    setRestorePreview,
    storageReport,
    storageLoading,
    pruningAll,
    pruningId,
    integrityReport,
    integrityChecking,
    integrityRepairing,
    compactingDb,
    compactReport,
    exportingLogs,
    loadStorageUsage,
    runIntegrityCheck,
    handleRepairIntegrity,
    handleCompactDatabase,
    handleExportActivityLogs,
    handlePruneCaches,
    handlePreviewSettingsImport,
    handleCommitSettingsImport,
    backupPathPopover,
    setBackupPathPopover,
    backupManualPath,
    setBackupManualPath,
    backupProfileId,
    setBackupProfileId,
    encryptBackup,
    setEncryptBackup,
    lpenvMode,
    setLpenvMode,
    lpenvSelectedIds,
    setLpenvSelectedIds,
    lpenvExportPass,
    setLpenvExportPass,
    lpenvExportRecipient,
    setLpenvExportRecipient,
    lpenvExportArmored,
    setLpenvExportArmored,
    lpenvExportBusy,
    lpenvExportReport,
    lpenvExportPathPopover,
    setLpenvExportPathPopover,
    lpenvManualExportPath,
    setLpenvManualExportPath,
    lpenvImportPath,
    setLpenvImportPath,
    lpenvImportPathPopover,
    setLpenvImportPathPopover,
    lpenvImportPass,
    setLpenvImportPass,
    lpenvImportIdentity,
    setLpenvImportIdentity,
    lpenvPreviewBusy,
    lpenvPreview,
    lpenvSelectedUuids,
    setLpenvSelectedUuids,
    lpenvImportBusy,
    lpenvImportReport,
    profiles,
    handleExportLpenv,
    handlePickLpenvFile,
    handlePreviewLpenv,
    handleCommitLpenvImport,
    handleExportProfileBackup,
    handlePreviewProfileRestore,
    migrating,
    migrationReport,
    v12PathPopover,
    setV12PathPopover,
    v12ManualPath,
    setV12ManualPath,
    handleMigrateV12,
    handleExportSettings,
  };
}

export const DataPage: React.FC = () => {
  const model = useDataPageModel();
  const {
    bootstrap,
    refreshState,
    activeTab,
    setActiveTab,
    importModalOpen,
    setImportModalOpen,
    importText,
    setImportText,
    importPreview,
    restorePreview,
    setRestorePreview,
    storageReport,
    storageLoading,
    pruningAll,
    pruningId,
    integrityReport,
    integrityChecking,
    integrityRepairing,
    compactingDb,
    compactReport,
    exportingLogs,
    loadStorageUsage,
    runIntegrityCheck,
    handleRepairIntegrity,
    handleCompactDatabase,
    handleExportActivityLogs,
    handlePruneCaches,
    handlePreviewSettingsImport,
    handleCommitSettingsImport,
  } = model;
  return (
    <div className="flex-1 min-h-0 overflow-y-auto px-5 py-4">
      <div className="mx-auto flex max-w-[1040px] flex-col gap-3.5 pb-6">
        {/* Top KPI Strip (Uniform pure-data KPI baseline, zero proxy-count contradictions) */}
        <div className="grid grid-cols-2 sm:grid-cols-4 gap-3">
          <div className="rounded-[10px] border border-hairline bg-subtle/50 px-3.5 py-2.5 flex flex-col justify-between gap-1">
            <span className="text-[11.5px] text-ink-muted">持久化引擎</span>
            <span className="text-[16px] font-bold text-ink leading-tight">redb ACID + DPAPI</span>
            <span className="text-[11px] text-ink-muted">本机硬件绑定加密</span>
          </div>
          <div className="rounded-[10px] border border-hairline bg-subtle/50 px-3.5 py-2.5 flex flex-col justify-between gap-1">
            <span className="text-[11.5px] text-ink-muted">代理 IP 线路</span>
            <span className="text-[20px] font-bold text-ink tabular-nums leading-tight">
              {bootstrap?.routes.length ?? 0}
            </span>
            <span className="text-[11px] text-ink-muted tabular-nums">
              含 {(bootstrap?.routes ?? []).filter((r) => r.hasAuth).length} 条 DPAPI 认证
            </span>
          </div>
          <div className="rounded-[10px] border border-hairline bg-subtle/50 px-3.5 py-2.5 flex flex-col justify-between gap-1">
            <span className="text-[11.5px] text-ink-muted">DPAPI 保护账号</span>
            <span className="text-[20px] font-bold text-ink tabular-nums leading-tight">
              {bootstrap?.dpapi.encryptedAccounts ?? 0}
            </span>
            <span className="text-[11px] text-ink-muted">账密与 2FA 零明文</span>
          </div>
          <div className="rounded-[10px] border border-hairline bg-subtle/50 px-3.5 py-2.5 flex flex-col justify-between gap-1">
            <span className="text-[11.5px] text-ink-muted">本地数据总占用</span>
            <span className="text-[20px] font-bold text-ink tabular-nums leading-tight">
              {storageReport ? formatBytes(storageReport.totalBytes) : '—'}
            </span>
            <span className="text-[11px] text-ink-muted tabular-nums">
              托管内核 {storageReport ? formatBytes(storageReport.kernelsBytes) : '—'}
            </span>
          </div>
        </div>

        {/* Edge 3-Tab Organization + Open Local Data Dir action */}
        <div className="flex flex-wrap items-center justify-between gap-2">
          <div data-testid="data-page-tabs">
            <SegmentedTabs
              aria-label="数据管理分类"
              value={activeTab}
              onValueChange={(v) => setActiveTab(v as DataTab)}
              items={[
                {
                  value: 'health',
                  label: '健康体检与瘦身',
                  badge:
                    integrityReport && !integrityReport.healthy
                      ? integrityReport.issues.length
                      : undefined,
                  'data-testid': 'data-tab-health',
                },
                {
                  value: 'backup',
                  label: '备份与迁移',
                  'data-testid': 'data-tab-backup',
                },
                {
                  value: 'migrate',
                  label: '旧版迁移与批量导入',
                  'data-testid': 'data-tab-migrate',
                },
              ]}
            />
          </div>
          <div className="flex items-center gap-2.5">
            <span className="hidden lg:inline text-[11.5px] text-ink-muted">
              Windows DPAPI 硬件绑定加密，零明文外泄
            </span>
            <Button size="xs" variant="outline" onClick={() => void api.openDataDir()}>
              <FolderOpen className="h-3.5 w-3.5" />
              <span>打开本地目录</span>
            </Button>
          </div>
        </div>

        {/* TAB 1: Health Check & Safe Storage Pruning (Default Landing Tab) */}
        {activeTab === 'health' && (
          <div className="flex flex-col gap-3.5">
            {/* Integrity Health Card */}
            <section
              data-testid="integrity-health-card"
              className="rounded-[12px] border border-hairline bg-canvas p-4 flex flex-col gap-3"
            >
              <div className="flex flex-col gap-1.5">
                <div className="flex flex-wrap items-center justify-between gap-2">
                  <div className="flex flex-wrap items-center gap-2 text-[14.5px] font-semibold text-ink">
                    {integrityReport?.healthy === false ? (
                      <AlertTriangle className="h-4 w-4 text-warning shrink-0" />
                    ) : (
                      <ShieldCheck className="h-4 w-4 text-success shrink-0" />
                    )}
                    <span>数据完整性一键体检与安全自愈</span>
                    {integrityReport && (
                      <Badge
                        variant={integrityReport.healthy ? 'success' : 'warning'}
                        data-testid="integrity-status-tag"
                      >
                        {integrityReport.healthy
                          ? '全部健康 · 0 异常'
                          : `发现 ${integrityReport.issues.length} 项待修复`}
                      </Badge>
                    )}
                  </div>

                  <div className="flex flex-wrap items-center gap-1.5 shrink-0">
                    <Button
                      size="sm"
                      variant="outline"
                      data-testid="integrity-check-btn"
                      loading={integrityChecking}
                      onClick={() => void runIntegrityCheck(false)}
                    >
                      <RefreshCw className="h-3.5 w-3.5" />
                      <span>立即体检</span>
                    </Button>
                    <Button
                      size="sm"
                      variant="outline"
                      data-testid="compact-database-btn"
                      loading={compactingDb}
                      onClick={() => void handleCompactDatabase()}
                    >
                      <Database className="h-3.5 w-3.5" />
                      <span>紧缩数据库</span>
                    </Button>
                    {integrityReport && integrityReport.issues.some((i) => i.repairable) && (
                      <Button
                        size="sm"
                        variant="primary"
                        data-testid="integrity-repair-btn"
                        loading={integrityRepairing}
                        onClick={() => void handleRepairIntegrity()}
                      >
                        <Wrench className="h-3.5 w-3.5" />
                        <span>
                          一键安全修复 ({integrityReport.issues.filter((i) => i.repairable).length})
                        </span>
                      </Button>
                    )}
                    <Button
                      size="sm"
                      variant="outline"
                      data-testid="export-logs-json-btn"
                      loading={exportingLogs === 'json'}
                      onClick={() => void handleExportActivityLogs('json')}
                    >
                      <FileText className="h-3.5 w-3.5" />
                      <span>日志 JSON</span>
                    </Button>
                    <Button
                      size="sm"
                      variant="outline"
                      data-testid="export-logs-csv-btn"
                      loading={exportingLogs === 'csv'}
                      onClick={() => void handleExportActivityLogs('csv')}
                    >
                      <FileSpreadsheet className="h-3.5 w-3.5" />
                      <span>日志 CSV</span>
                    </Button>
                  </div>
                </div>
                <p className="m-0 text-[12px] text-ink-muted leading-relaxed">
                  实时核验 redb 事务库、Windows DPAPI
                  密文可解密性、扩展物理目录、悬挂引用与孤立会话目录；修复过程严格保留现有加密账号与正常会话。
                </p>
              </div>

              {integrityReport && (
                <div className="flex flex-col gap-2.5">
                  <div className="flex flex-wrap gap-1.5">
                    <Badge variant={integrityReport.redbOk ? 'success' : 'danger'}>
                      redb 核心库：{integrityReport.redbOk ? 'ACID 校验正常' : '读取异常'}
                    </Badge>
                    <Badge
                      variant={integrityReport.dpapiCorrupted === 0 ? 'success' : 'danger'}
                      data-testid="integrity-dpapi-badge"
                      className="tabular-nums"
                    >
                      DPAPI 实时解密：{integrityReport.dpapiHealthy} / {integrityReport.dpapiChecked}{' '}
                      正常
                    </Badge>
                    <Badge
                      variant={integrityReport.missingExtensionsCount === 0 ? 'success' : 'warning'}
                      className="tabular-nums"
                    >
                      缺失扩展目录：{integrityReport.missingExtensionsCount}
                    </Badge>
                    <Badge
                      variant={integrityReport.danglingRefsCount === 0 ? 'success' : 'warning'}
                      className="tabular-nums"
                    >
                      悬挂引用：{integrityReport.danglingRefsCount}
                    </Badge>
                    <Badge
                      variant={integrityReport.orphanSessionDirsCount === 0 ? 'success' : 'warning'}
                      className="tabular-nums"
                    >
                      孤立会话目录：{integrityReport.orphanSessionDirsCount}
                      {integrityReport.orphanSessionBytes > 0
                        ? ` (${formatBytes(integrityReport.orphanSessionBytes)})`
                        : ''}
                    </Badge>
                    {compactReport && (
                      <Badge
                        variant="accent"
                        data-testid="compact-database-result"
                        data-before-bytes={compactReport.beforeBytes}
                        data-after-bytes={compactReport.afterBytes}
                        className="tabular-nums"
                      >
                        redb 紧缩：{formatBytes(compactReport.beforeBytes)} →{' '}
                        {formatBytes(compactReport.afterBytes)}
                        {compactReport.freedBytes > 0
                          ? `（释放 ${formatBytes(compactReport.freedBytes)}）`
                          : '（已最紧凑）'}
                      </Badge>
                    )}
                  </div>

                  {integrityReport.healthy ? (
                    <div
                      data-testid="integrity-healthy-banner"
                      className="flex items-center gap-2 rounded-[9px] border border-success/30 bg-success-soft px-3 py-2 text-[12.5px] text-ink"
                    >
                      <CheckCircle2 className="h-4 w-4 text-success shrink-0" />
                      <span>
                        全部本地数据完整健康，0 异常（已核验 {integrityReport.profilesCount} 个窗口、
                        {integrityReport.routesCount} 条代理、{integrityReport.accountsCount} 个账号与{' '}
                        {integrityReport.dpapiChecked} 条 DPAPI 密文）。
                      </span>
                    </div>
                  ) : (
                    <div data-testid="integrity-issues-list" className="flex flex-col gap-1.5">
                      {integrityReport.issues.map((iss) => (
                        <div
                          key={iss.id}
                          data-testid={`integrity-issue-${iss.category}`}
                          className={cn(
                            'flex items-center justify-between gap-3 rounded-[9px] bg-subtle border border-hairline border-l-[3px] px-3 py-2',
                            iss.severity === 'error' ? 'border-l-danger' : 'border-l-warning'
                          )}
                        >
                          <div className="min-w-0">
                            <div className="text-[12.5px] font-semibold text-ink">{iss.title}</div>
                            <div className="text-[11.5px] text-ink-muted break-words">{iss.detail}</div>
                          </div>
                          <Badge variant={iss.repairable ? 'accent' : 'danger'} className="shrink-0">
                            {iss.repairable ? '可安全自愈' : '需人工核查'}
                          </Badge>
                        </div>
                      ))}
                    </div>
                  )}
                </div>
              )}
            </section>

            {/* Storage Breakdown & Non-Destructive Cache Pruner */}
            <section
              data-testid="storage-usage-card"
              className="rounded-[12px] border border-hairline bg-canvas p-4 flex flex-col gap-3"
            >
              <div className="flex flex-wrap items-start justify-between gap-3">
                <div className="min-w-0 flex-1">
                  <div className="flex flex-wrap items-center gap-2 text-[14.5px] font-semibold text-ink">
                    <HardDrive className="h-4 w-4 text-accent shrink-0" />
                    <span>本地磁盘占用透视与一键安全缓存瘦身</span>
                    {storageReport && (
                      <Badge className="tabular-nums">
                        总计 {formatBytes(storageReport.totalBytes)}
                      </Badge>
                    )}
                  </div>
                  <p className="m-0 mt-1 text-[12px] text-ink-muted">
                    仅清除已关闭窗口的 Cache / Code Cache / GPUCache / ShaderCache / Crashpad，100% 保留
                    Cookies、LocalStorage、书签与登录态。
                  </p>
                </div>
                <div className="flex flex-wrap items-center gap-1.5 shrink-0">
                  <Button
                    size="sm"
                    variant="outline"
                    data-testid="storage-refresh-btn"
                    loading={storageLoading}
                    onClick={() => void loadStorageUsage()}
                  >
                    <RefreshCw className="h-3.5 w-3.5" />
                    <span>刷新统计</span>
                  </Button>
                  <Button
                    size="sm"
                    variant="primary"
                    data-testid="storage-prune-btn"
                    loading={pruningAll}
                    disabled={!storageReport || storageReport.prunableCacheBytes === 0}
                    onClick={() => void handlePruneCaches()}
                  >
                    <Sparkles className="h-3.5 w-3.5" />
                    <span>
                      一键安全清理闲置缓存
                      {storageReport && storageReport.prunableCacheBytes > 0
                        ? ` (${formatBytes(storageReport.prunableCacheBytes)})`
                        : ''}
                    </span>
                  </Button>
                </div>
              </div>

              {storageReport &&
                (() => {
                  const total = Math.max(1, storageReport.totalBytes);
                  const segments = [
                    {
                      key: 'kernels',
                      label: '托管内核',
                      bytes: storageReport.kernelsBytes,
                      color: '#3b82f6',
                    },
                    {
                      key: 'state',
                      label: '登录态与配置',
                      bytes: storageReport.profilesStateBytes,
                      color: '#10b981',
                    },
                    {
                      key: 'cache',
                      label: '可安全清理缓存',
                      bytes: storageReport.prunableCacheBytes,
                      color: '#f59e0b',
                    },
                    {
                      key: 'runningCache',
                      label: '运行中缓存',
                      bytes: storageReport.runningCacheBytes,
                      color: '#8b5cf6',
                    },
                    {
                      key: 'db',
                      label: '数据库与扩展',
                      bytes: storageReport.databaseBytes + storageReport.extensionsBytes,
                      color: '#64748b',
                    },
                  ];

                  return (
                    <div className="flex flex-col gap-3">
                      <div className="flex h-2.5 overflow-hidden rounded-full bg-subtle border border-hairline">
                        {segments.map((seg) => {
                          const pct = (seg.bytes / total) * 100;
                          if (pct <= 0) return null;
                          return (
                            <Tooltip key={seg.key} content={`${seg.label}：${formatBytes(seg.bytes)}`}>
                              <div
                                style={{
                                  width: `${Math.max(pct, 1.2)}%`,
                                  background: seg.color,
                                }}
                                className="h-full transition-[width] duration-200"
                              />
                            </Tooltip>
                          );
                        })}
                      </div>

                      <div className="flex flex-wrap items-center gap-4 text-[12px]">
                        {segments.map((seg) => (
                          <span
                            key={seg.key}
                            data-testid={`storage-stat-${seg.key}`}
                            className="inline-flex items-center gap-1.5"
                          >
                            <span
                              className="h-2 w-2 rounded-full shrink-0"
                              style={{ background: seg.color }}
                            />
                            <span className="text-ink-secondary">{seg.label}</span>
                            <strong className="tabular-nums text-ink font-semibold">
                              {formatBytes(seg.bytes)}
                            </strong>
                          </span>
                        ))}
                      </div>

                      {storageReport.topProfiles.length > 0 && (
                        <div className="overflow-x-auto rounded-[9px] border border-hairline">
                          <table className="w-full border-collapse text-left text-[12px]">
                            <thead className="bg-subtle border-b border-hairline text-[11.5px] text-ink-secondary">
                              <tr>
                                <th className="py-2 px-3 font-semibold">窗口</th>
                                <th className="py-2 px-3 font-semibold w-[124px]">登录态与配置</th>
                                <th className="py-2 px-3 font-semibold w-[184px]">缓存状态</th>
                                <th className="py-2 px-3 font-semibold w-[104px]">总占用</th>
                                <th className="py-2 px-3 font-semibold w-[96px]">操作</th>
                              </tr>
                            </thead>
                            <tbody className="divide-y divide-hairline">
                              {storageReport.topProfiles.map((item) => (
                                <tr key={item.profileId} className="hover:bg-subtle/60">
                                  <td className="py-2 px-3">
                                    <div className="flex items-center gap-1.5 flex-wrap">
                                      <Badge className="tabular-nums text-[10.5px]">
                                        {formatProfileCode(item.profileId)}
                                      </Badge>
                                      <span className="font-medium text-ink">{item.profileName}</span>
                                      {item.running && (
                                        <Badge variant="success" className="text-[10.5px]">
                                          运行中（自动跳过）
                                        </Badge>
                                      )}
                                      {item.trashed && (
                                        <Badge className="text-[10.5px]">已移入回收站</Badge>
                                      )}
                                    </div>
                                  </td>
                                  <td className="py-2 px-3 tabular-nums text-ink-secondary">
                                    {formatBytes(item.stateBytes)}
                                  </td>
                                  <td
                                    className={cn(
                                      'py-2 px-3 tabular-nums',
                                      item.running
                                        ? 'text-ink-muted'
                                        : item.cacheBytes > 0
                                          ? 'font-semibold text-warning'
                                          : 'text-ink-muted'
                                    )}
                                  >
                                    {item.running ? (
                                      <span className="inline-flex items-center gap-1.5">
                                        <span
                                          className="h-1.5 w-1.5 rounded-full shrink-0"
                                          style={{ background: '#8b5cf6' }}
                                        />
                                        <span>运行中锁定（{formatBytes(item.cacheBytes)}）</span>
                                      </span>
                                    ) : (
                                      formatBytes(item.cacheBytes)
                                    )}
                                  </td>
                                  <td className="py-2 px-3 tabular-nums text-ink">
                                    {formatBytes(item.totalBytes)}
                                  </td>
                                  <td className="py-2 px-3">
                                    <Button
                                      size="xs"
                                      variant="ghost"
                                      className="text-accent"
                                      data-testid={`prune-single-profile-btn-${item.profileId}`}
                                      disabled={item.running || item.cacheBytes === 0}
                                      loading={pruningId === item.profileId}
                                      onClick={() => void handlePruneCaches([item.profileId])}
                                    >
                                      安全瘦身
                                    </Button>
                                  </td>
                                </tr>
                              ))}
                            </tbody>
                          </table>
                        </div>
                      )}
                    </div>
                  );
                })()}
            </section>
          </div>
        )}

        {/* TAB 2: Backup, Cross-Platform .lpenv (age v1) & Diff Restore */}
        {activeTab === 'backup' && (
          <React.Suspense fallback={null}>
            <BackupSection {...model} />
          </React.Suspense>
        )}

        {/* TAB 3: Migration & Global Import/Export */}
        {activeTab === 'migrate' && (
          <React.Suspense fallback={null}>
            <MigrationSection {...model} />
          </React.Suspense>
        )}
      </div>

      {/* Batch Import Dialog */}
      <Dialog
        open={importModalOpen}
        onOpenChange={setImportModalOpen}
        width={620}
        title="批量导入窗口配置（JSON / CSV / TSV）"
        footer={
          <>
            <Button variant="outline" onClick={() => setImportModalOpen(false)}>
              取消
            </Button>
            <Button variant="outline" onClick={() => void handlePreviewSettingsImport()}>
              解析预览
            </Button>
            <Button
              variant="primary"
              disabled={importPreview.length === 0}
              onClick={() => void handleCommitSettingsImport()}
            >
              确认导入 ({importPreview.length})
            </Button>
          </>
        }
      >
        <div className="flex flex-col gap-3">
          <Textarea
            rows={7}
            placeholder="粘贴 LumaBrowse JSON 配置，或带表头的 CSV/TSV（如 name,group,proxy,note,tags）"
            value={importText}
            onChange={(e) => setImportText(e.target.value)}
          />
          {importPreview.length > 0 && (
            <React.Suspense fallback={null}>
              <MigrationPreview items={importPreview} />
            </React.Suspense>
          )}
        </div>
      </Dialog>

      {/* Restore Diff Preview Dialog */}
      <Dialog
        open={Boolean(restorePreview)}
        onOpenChange={(open) => {
          if (!open) setRestorePreview(null);
        }}
        width={640}
        title={`备份差异对比：${restorePreview?.preview.profileName || ''}`}
        footer={
          <>
            <Button variant="outline" onClick={() => setRestorePreview(null)}>
              取消
            </Button>
            <Button
              variant="primary"
              onClick={async () => {
                if (!restorePreview) return;
                await api.restoreProfileBackup(restorePreview.profileId, restorePreview.path);
                invalidateChecks();
                setRestorePreview(null);
                await refreshState();
                toast.success('已按备份文件恢复窗口配置');
              }}
            >
              确认覆盖恢复
            </Button>
          </>
        }
      >
        {restorePreview && (
          <div data-testid="backup-diff-modal" className="flex flex-col gap-3">
            <div className="flex flex-wrap items-center gap-2">
              <Badge variant={restorePreview.preview.encrypted ? 'success' : 'default'}>
                {restorePreview.preview.encrypted ? 'DPAPI 硬件加密信封已解密校验' : '普通 JSON 备份'}
              </Badge>
              <Badge variant="accent">
                共检测到 {restorePreview.preview.changes.length} 项字段差异
              </Badge>
            </div>
            <div className="overflow-x-auto rounded-[9px] border border-hairline">
              <table className="w-full border-collapse text-left text-[12px]">
                <thead className="bg-subtle border-b border-hairline text-[11.5px] text-ink-secondary">
                  <tr>
                    <th className="py-2 px-3 font-semibold w-[130px]">字段</th>
                    <th className="py-2 px-3 font-semibold">当前值</th>
                    <th className="py-2 px-3 font-semibold">备份值</th>
                  </tr>
                </thead>
                <tbody className="divide-y divide-hairline">
                  {restorePreview.preview.changes.map((ch) => (
                    <tr key={ch.field} className="hover:bg-subtle/60">
                      <td className="py-2 px-3 font-medium text-ink">{ch.label}</td>
                      <td className="py-2 px-3 text-ink-secondary break-words">{ch.before}</td>
                      <td className="py-2 px-3 text-ink break-words">{ch.after}</td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
          </div>
        )}
      </Dialog>
    </div>
  );
};
