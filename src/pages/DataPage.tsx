import React, { useCallback, useEffect, useState } from 'react';
import {
  AlertTriangle,
  ArrowRightLeft,
  CheckCircle2,
  Database,
  Download,
  FileSpreadsheet,
  FileText,
  FolderOpen,
  HardDrive,
  RefreshCw,
  ShieldCheck,
  Sparkles,
  Upload,
  Wrench,
} from 'lucide-react';
import { api, isTauriRuntime } from '../api/client';
import type {
  BackupPreview,
  CompactDatabaseReport,
  IntegrityHealthReport,
  MigrationReport,
  ProfileConfig,
  StorageUsageReport,
} from '../api/types';
import { cn } from '../lib/cn';
import { useAppStore } from '../store/useAppStore';
import { formatBytes, formatProfileCode } from '../theme/tokens';
import {
  Badge,
  Button,
  Dialog,
  Input,
  Popover,
  SegmentedTabs,
  Select,
  Switch,
  Textarea,
  Tooltip,
  toast,
} from '../components/ui';

type DataTab = 'health' | 'backup' | 'migrate';

export const DataPage: React.FC = () => {
  const bootstrap = useAppStore((s) => s.bootstrap);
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

  const loadStorageUsage = useCallback(async () => {
    setStorageLoading(true);
    try {
      const rep = await api.analyzeStorageUsage();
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
      const rep = await api.runIntegrityHealthCheck();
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
      if (res?.reportAfter) {
        setIntegrityReport(res.reportAfter);
      }
      await loadStorageUsage();
      await refreshState();
      toast.success(
        `安全自愈完成：清理 ${res.removedMissingExtensions} 个缺失扩展、${res.cleanedDanglingRefs} 处悬挂引用、${res.removedOrphanDirs} 个孤立会话目录（释放 ${formatBytes(res.freedBytes)}）`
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
      setCompactReport(rep || null);
      await loadStorageUsage();
      await runIntegrityCheck(true);
      await refreshState();
      if (rep) {
        toast.success(
          `数据库紧缩完成：${formatBytes(rep.beforeBytes)} → ${formatBytes(rep.afterBytes)}（释放 ${formatBytes(rep.freedBytes)}）`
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
      await loadStorageUsage();
      await refreshState();
      if (res && res.freedBytes > 0) {
        toast.success(
          `安全缓存瘦身完成：清理 ${res.cleanedProfiles} 个窗口，释放 ${formatBytes(res.freedBytes)}（Cookie 与登录态 100% 保留）`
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

  const profiles = bootstrap?.profiles.filter((p) => p.trashed === 0) ?? [];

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

  return (
    <div className="flex-1 min-h-0 overflow-y-auto px-5 py-4">
      <div className="mx-auto flex max-w-[1040px] flex-col gap-3.5 pb-6">
        {/* Top KPI Strip (Uniform pure-data KPI baseline, zero proxy-count contradictions) */}
        <div className="grid grid-cols-2 sm:grid-cols-4 gap-3">
          <div className="rounded-[10px] border border-hairline bg-subtle/50 px-3.5 py-2.5 flex flex-col justify-between gap-1">
            <span className="text-[11.5px] text-ink-muted">持久化引擎</span>
            <span className="text-[16px] font-bold text-ink leading-tight">
              redb ACID + DPAPI
            </span>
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
                  label: '备份与恢复',
                  'data-testid': 'data-tab-backup',
                },
                {
                  value: 'migrate',
                  label: '迁移与导入导出',
                  'data-testid': 'data-tab-migrate',
                },
              ]}
            />
          </div>
          <div className="flex items-center gap-2.5">
            <span className="hidden lg:inline text-[11.5px] text-ink-muted">
              Windows DPAPI 硬件绑定加密，零明文外泄
            </span>
            <Button
              size="xs"
              variant="outline"
              onClick={() => void api.openDataDir()}
            >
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
                  实时核验 redb 事务库、Windows DPAPI 密文可解密性、扩展物理目录、悬挂引用与孤立会话目录；修复过程严格保留现有加密账号与正常会话。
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
                      DPAPI 实时解密：{integrityReport.dpapiHealthy} /{' '}
                      {integrityReport.dpapiChecked} 正常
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
                            <div className="text-[11.5px] text-ink-muted break-words">
                              {iss.detail}
                            </div>
                          </div>
                          <Badge
                            variant={iss.repairable ? 'accent' : 'danger'}
                            className="shrink-0"
                          >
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
                    仅清除已关闭窗口的 Cache / Code Cache / GPUCache / ShaderCache / Crashpad，100% 保留 Cookies、LocalStorage、书签与登录态。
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
                            <Tooltip
                              key={seg.key}
                              content={`${seg.label}：${formatBytes(seg.bytes)}`}
                            >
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
                                      <span className="font-medium text-ink">
                                        {item.profileName}
                                      </span>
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
                                        <span>
                                          运行中锁定（{formatBytes(item.cacheBytes)}）
                                        </span>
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

        {/* TAB 2: Backup & Diff Restore */}
        {activeTab === 'backup' && (
          <section className="rounded-[12px] border border-hairline bg-canvas p-4 flex flex-col gap-3.5">
            <div>
              <div className="flex items-center gap-2 text-[14.5px] font-semibold text-ink">
                <ShieldCheck className="h-4 w-4 text-success" />
                <span>单窗口 DPAPI 加密备份与差异对比恢复</span>
              </div>
              <p className="m-0 mt-1 text-[12px] text-ink-muted">
                支持以本机 Windows DPAPI 加密信封导出单窗口完整配置；恢复前自动逐字段展示差异，杜绝误覆盖。
              </p>
            </div>

            <div className="flex flex-wrap items-center gap-2.5">
              <Select
                aria-label="选择目标窗口"
                className="w-[244px]"
                placeholder="选择目标窗口"
                value={backupProfileId ? String(backupProfileId) : null}
                onValueChange={(v) => setBackupProfileId(v ? Number(v) : undefined)}
                options={profiles.map((p) => ({
                  value: String(p.id),
                  label: `${formatProfileCode(p.id)} · ${p.config.name}`,
                }))}
              />
              <label className="inline-flex items-center gap-2 text-[12.5px] text-ink-secondary cursor-pointer select-none">
                <Switch
                  size="sm"
                  aria-label="DPAPI 加密导出"
                  checked={encryptBackup}
                  onCheckedChange={setEncryptBackup}
                />
                <span>DPAPI 加密导出</span>
              </label>
              <Button size="sm" variant="primary" onClick={() => void handleExportProfileBackup()}>
                <Download className="h-3.5 w-3.5" />
                <span>导出窗口备份</span>
              </Button>
              <Button size="sm" variant="outline" onClick={() => void handlePreviewProfileRestore()}>
                <Upload className="h-3.5 w-3.5" />
                <span>预览并恢复备份</span>
              </Button>
              <Popover
                open={backupPathPopover}
                onOpenChange={setBackupPathPopover}
                align="end"
                trigger={
                  <Button size="sm" variant="outline" data-testid="backup-path-popover-btn">
                    按路径对比
                  </Button>
                }
                content={
                  <div className="flex items-center gap-1.5 w-[336px]">
                    <Input
                      size="sm"
                      containerClassName="flex-1"
                      data-testid="backup-manual-path-input"
                      placeholder="粘贴 .lumabak.json 备份路径..."
                      value={backupManualPath}
                      onChange={(e) => setBackupManualPath(e.target.value)}
                      onKeyDown={(e) => {
                        if (e.key === 'Enter' && backupManualPath.trim()) {
                          void handlePreviewProfileRestore(backupManualPath.trim());
                        }
                      }}
                    />
                    <Button
                      size="sm"
                      variant="primary"
                      data-testid="backup-manual-path-submit"
                      onClick={() =>
                        backupManualPath.trim() &&
                        void handlePreviewProfileRestore(backupManualPath.trim())
                      }
                    >
                      对比差异
                    </Button>
                  </div>
                }
              />
            </div>
          </section>
        )}

        {/* TAB 3: Migration & Global Import/Export */}
        {activeTab === 'migrate' && (
          <div className="flex flex-col gap-3.5">
            {/* v1.2 Migration */}
            <section className="rounded-[12px] border border-hairline bg-canvas p-4 flex flex-col gap-3">
              <div className="flex flex-wrap items-start justify-between gap-3">
                <div className="min-w-0 flex-1">
                  <div className="flex items-center gap-2 text-[14.5px] font-semibold text-ink">
                    <ArrowRightLeft className="h-4 w-4 text-accent" />
                    <span>LumaBrowse v1.2 无损一键迁移</span>
                  </div>
                  <p className="m-0 mt-1 text-[12px] text-ink-muted">
                    自动迁移旧版窗口、46 项指纹、代理库、账号与扩展，并将旧版 WebView2 运行时无缝升级为真实独立 Chromium 内核。
                  </p>
                </div>
                <div className="flex flex-wrap items-center gap-1.5 shrink-0">
                  <Button
                    size="sm"
                    variant="primary"
                    loading={migrating}
                    onClick={() => void handleMigrateV12(false)}
                  >
                    自动检测并迁移
                  </Button>
                  <Button
                    size="sm"
                    variant="outline"
                    loading={migrating}
                    onClick={() => void handleMigrateV12(true)}
                  >
                    手动选择 v1.2 文件
                  </Button>
                  <Popover
                    open={v12PathPopover}
                    onOpenChange={setV12PathPopover}
                    align="end"
                    trigger={
                      <Button size="sm" variant="outline" data-testid="v12-path-popover-btn">
                        指定路径
                      </Button>
                    }
                    content={
                      <div className="flex items-center gap-1.5 w-[336px]">
                        <Input
                          size="sm"
                          containerClassName="flex-1"
                          data-testid="v12-manual-path-input"
                          placeholder="粘贴 profiles.json 完整路径..."
                          value={v12ManualPath}
                          onChange={(e) => setV12ManualPath(e.target.value)}
                          onKeyDown={(e) => {
                            if (e.key === 'Enter' && v12ManualPath.trim()) {
                              void handleMigrateV12(false, v12ManualPath.trim());
                            }
                          }}
                        />
                        <Button
                          size="sm"
                          variant="primary"
                          data-testid="v12-manual-path-submit"
                          loading={migrating}
                          onClick={() =>
                            v12ManualPath.trim() && void handleMigrateV12(false, v12ManualPath.trim())
                          }
                        >
                          迁移
                        </Button>
                      </div>
                    }
                  />
                </div>
              </div>

              {migrationReport && (
                <div
                  data-testid="v12-migration-report"
                  className="rounded-[9px] border border-success/30 bg-success-soft px-3.5 py-2.5 text-[12.5px] text-ink"
                >
                  <div className="font-semibold">
                    迁移完成：导入 {migrationReport.importedProfiles} 个窗口、
                    {migrationReport.importedRoutes} 条代理、{migrationReport.importedAccounts} 条账号、
                    {migrationReport.importedExtensions} 个扩展
                  </div>
                  <div className="mt-0.5 text-[12px] text-ink-secondary">
                    来源：{migrationReport.sourcePath}；其中 {migrationReport.migratedWebview2Count}{' '}
                    个旧版 WebView2 窗口已自动升级为真实 Chromium 独立内核。
                  </div>
                </div>
              )}
            </section>

            {/* Global Export & Import */}
            <section className="rounded-[12px] border border-hairline bg-canvas p-4 flex flex-wrap items-center justify-between gap-3">
              <div className="min-w-0 flex-1">
                <div className="flex items-center gap-2 text-[14.5px] font-semibold text-ink">
                  <Database className="h-4 w-4 text-accent" />
                  <span>全局配置导出与批量表格导入（JSON / CSV / TSV）</span>
                </div>
                <p className="m-0 mt-1 text-[12px] text-ink-muted">
                  所有导出自动过滤代理与账号明文密钥；导入前提供字段解析预览，确保数据安全可控。
                </p>
              </div>
              <div className="flex items-center gap-1.5 shrink-0">
                <Button size="sm" variant="outline" onClick={() => void handleExportSettings()}>
                  <Download className="h-3.5 w-3.5" />
                  <span>导出脱敏 JSON</span>
                </Button>
                <Button size="sm" variant="primary" onClick={() => setImportModalOpen(true)}>
                  <Upload className="h-3.5 w-3.5" />
                  <span>批量导入 (JSON / CSV / TSV)</span>
                </Button>
              </div>
            </section>
          </div>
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
            <div className="max-h-[170px] overflow-y-auto rounded-[9px] bg-subtle border border-hairline p-2.5 flex flex-col gap-1">
              {importPreview.map((item, idx) => (
                <div key={idx} className="flex items-center gap-2 text-[12px]">
                  <Badge variant="accent">{item.runtime}</Badge>
                  <strong className="text-ink">{item.name}</strong>
                  <span className="text-ink-muted">
                    {item.group || '默认项目'} · {item.note || '无备注'}
                  </span>
                </div>
              ))}
            </div>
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
