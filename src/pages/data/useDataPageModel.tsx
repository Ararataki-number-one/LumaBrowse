import { useRequests } from '../../runtime/useRequests';
import { guardAction } from '../../runtime/actions';
import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { api, isTauriRuntime } from '../../api/client';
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
} from '../../api/types';
import { useFields } from '../../store/bootstrap/selectors';
import { useAppStore } from '../../store/useAppStore';
import { formatBytes } from '../../theme/tokens';

import { toast } from '../../components/ui';

import { singleFlight } from '../../store/bootstrap/coordinator';
const storageRead = singleFlight(api.analyzeStorageUsage);
const integrityRead = singleFlight(api.runIntegrityHealthCheck);
let checkRevision = 0;
export function invalidateChecks() {
  checkRevision++;
  storageRead.invalidate();
  integrityRead.invalidate();
}
export type DataTab = 'health' | 'backup' | 'migrate';

export type DataPageModel = ReturnType<typeof useDataPageModel>;
export function useDataPageModel() {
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

  const storageRequests = useRequests();
  const integrityRequests = useRequests();
  const settingsRequests = useRequests(importModalOpen);
  const restoreRequests = useRequests(backupProfileId, activeTab);
  const bundleRequests = useRequests();
  const committing = useRef(false);
  const bundleCommit = useRef(false);
  const defaultsChosen = useRef(false);
  const changeImportText = (text: string) => {
    settingsRequests.invalidate();
    setImportPreview([]);
    setImportText(text);
  };
  const updateBundleInput = (set: (value: string) => void) => (value: string) => {
    if (bundleCommit.current) return;
    bundleRequests.invalidate();
    setLpenvPreview(null);
    setLpenvPreviewBusy(false);
    setLpenvSelectedUuids([]);
    setLpenvImportReport(null);
    set(value);
  };

  const loadStorageUsage = useCallback(async () => {
    const current = storageRequests.begin();
    setStorageLoading(true);
    try {
      const ticket = checkRevision;
      const rep = await storageRead();
      if (ticket !== checkRevision || !current()) return;
      setStorageReport(rep || null);
    } catch (e) {
      if (current()) toast.error(String(e));
    } finally {
      if (current()) setStorageLoading(false);
    }
  }, [storageRequests]);

  const runIntegrityCheck = useCallback(async (silent = false) => {
    const current = integrityRequests.begin();
    setIntegrityChecking(true);
    try {
      const ticket = checkRevision;
      const rep = await integrityRead();
      if (ticket !== checkRevision || !current()) return;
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
      if (current() && !silent) toast.error(String(e));
    } finally {
      if (current()) setIntegrityChecking(false);
    }
  }, [integrityRequests]);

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
    if (!defaultsChosen.current && profiles.length) {
      defaultsChosen.current = true;
      const synced = profiles.filter((p) => p.syncToPhone).map((p) => p.id);
      setLpenvSelectedIds(synced.length ? synced : profiles.slice(0, 8).map((p) => p.id));
    } else if (defaultsChosen.current) {
      const active = new Set(profiles.map((p) => p.id));
      setLpenvSelectedIds((ids) => ids.some((id) => !active.has(id))
        ? ids.filter((id) => active.has(id)) : ids);
    }
  }, [profiles]);

  const handleExportLpenv = guardAction(async (explicitPath?: string) => {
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
  });

  const handlePickLpenvFile = guardAction(async () => {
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
      updateBundleInput(setLpenvImportPath)(picked);
    }
  });

  const handlePreviewLpenv = async () => {
    if (!lpenvImportPath.trim()) {
      toast.warning('请先选择或填写 .lpenv 文件路径');
      return;
    }
    if (!lpenvImportPass.trim() && !lpenvImportIdentity.trim()) {
      toast.warning('请输入解密口令或 X25519 私钥');
      return;
    }
    if (bundleCommit.current || lpenvPreviewBusy) return;
    const current = bundleRequests.begin();
    setLpenvPreview(null);
    setLpenvPreviewBusy(true);
    try {
      const rep = await api.syncPreviewLpenv(
        lpenvImportPath.trim(),
        lpenvImportPass.trim() || null,
        lpenvImportIdentity.trim() || null
      );
      if (!current()) return;
      setLpenvPreview(rep);
      setLpenvSelectedUuids(rep.environments.map((e) => e.syncUuid));
      setLpenvImportReport(null);
      toast.success(
        `已解密校验 ${rep.totalEnvironments} 个环境（新增 ${rep.newCount} · 更新 ${rep.updateCount}）`
      );
    } catch (e) {
      if (!current()) return;
      setLpenvPreview(null);
      toast.error(`解密预览失败：${String(e)}`);
    } finally {
      if (current()) setLpenvPreviewBusy(false);
    }
  };

  const handleCommitLpenvImport = async () => {
    if (!lpenvPreview || lpenvSelectedUuids.length === 0) {
      toast.warning('请至少勾选一个要导入的环境');
      return;
    }
    if (bundleCommit.current || lpenvPreviewBusy) return;
    bundleCommit.current = true;
    bundleRequests.invalidate();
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
      setLpenvPreview(null);
      setLpenvSelectedUuids([]);
      toast.error(`导入 .lpenv 失败，请重新预览。\n${String(e)}`);
    } finally {
      bundleCommit.current = false;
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
      toast.success('已完成 v1.2 数据迁移');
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
        title: '导出 lulu浏览器 配置（不含敏感凭据明文）',
        defaultPath: 'lumabrowse-settings.json',
      });
      if (!dest) return;
      const n = await api.exportSettingsJson(dest);
      if (n < profiles.length) toast.warning(`本次导出前 ${n} 个窗口，共 ${profiles.length} 个，未导出的配置仍保留在本机`);
      else toast.success(`已安全导出 ${n} 个窗口配置`);
    } catch (e) {
      toast.error(String(e));
    }
  };

  const handlePreviewSettingsImport = async () => {
    if (!importText.trim()) {
      toast.warning('请粘贴 JSON / CSV / TSV 文本');
      return;
    }
    if (committing.current) return;
    const current = settingsRequests.begin();
    try {
      setImportPreview([]);
      const parsed = await api.importSettingsPreview(importText.trim());
      if (!current()) return;
      setImportPreview(parsed || []);
      toast.success(`已解析 ${parsed?.length ?? 0} 条待导入窗口配置`);
    } catch (e) {
      if (current()) toast.error(String(e));
    }
  };

  const handleCommitSettingsImport = async () => {
    if (committing.current || !importPreview.length) return;
    committing.current = true;
    const current = settingsRequests.begin();
    try {
      const ids = await api.importSettingsCommit(importText.trim());
      invalidateChecks();
      if (current()) {
        setImportModalOpen(false);
        changeImportText('');
      }
      await refreshState();
      toast.success(`已导入 ${ids?.length ?? 0} 个浏览器窗口`);
    } catch (e) {
      toast.error(String(e));
    } finally {
      committing.current = false;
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
      const current = restoreRequests.begin();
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
      if (!current()) return;
      const preview = await api.previewProfileBackup(targetId, sel);
      if (!current()) return;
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
    setImportText: changeImportText,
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
    setLpenvImportPath: updateBundleInput(setLpenvImportPath),
    lpenvImportPathPopover,
    setLpenvImportPathPopover,
    lpenvImportPass,
    setLpenvImportPass: updateBundleInput(setLpenvImportPass),
    lpenvImportIdentity,
    setLpenvImportIdentity: updateBundleInput(setLpenvImportIdentity),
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
