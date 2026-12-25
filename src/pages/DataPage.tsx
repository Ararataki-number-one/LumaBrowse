import React, { useCallback, useEffect, useState } from 'react';
import {
  Alert,
  App as AntApp,
  Button,
  Input,
  Modal,
  Popover,
  Select,
  Space,
  Switch,
  Table,
  Tag,
  Tooltip,
} from 'antd';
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
  ProfileStorageItem,
  StorageUsageReport,
} from '../api/types';
import { useAppStore } from '../store/useAppStore';
import { formatBytes, formatProfileCode } from '../theme/tokens';

export const DataPage: React.FC = () => {
  const { message } = AntApp.useApp();
  const { bootstrap, refreshState } = useAppStore();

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
      message.error(String(e));
    } finally {
      setStorageLoading(false);
    }
  }, [message]);

  const runIntegrityCheck = useCallback(
    async (silent = false) => {
      setIntegrityChecking(true);
      try {
        const rep = await api.runIntegrityHealthCheck();
        setIntegrityReport(rep || null);
        if (!silent && rep) {
          if (rep.healthy) {
            message.success(`完整性体检通过：redb 正常 · ${rep.dpapiHealthy}/${rep.dpapiChecked} 条 DPAPI 密文校验无损`);
          } else {
            message.warning(`检测到 ${rep.issues.length} 项数据一致性异常，可点击一键安全修复`);
          }
        }
      } catch (e) {
        if (!silent) message.error(String(e));
      } finally {
        setIntegrityChecking(false);
      }
    },
    [message]
  );

  const handleRepairIntegrity = async () => {
    setIntegrityRepairing(true);
    try {
      const res = await api.repairIntegrityIssues();
      if (res?.reportAfter) {
        setIntegrityReport(res.reportAfter);
      }
      await loadStorageUsage();
      await refreshState();
      message.success(
        `安全自愈完成：清理 ${res.removedMissingExtensions} 个缺失扩展、${res.cleanedDanglingRefs} 处悬挂引用、${res.removedOrphanDirs} 个孤立会话目录（释放 ${formatBytes(res.freedBytes)}）`
      );
    } catch (e) {
      message.error(String(e));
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
        message.success(
          `数据库紧缩完成：${formatBytes(rep.beforeBytes)} → ${formatBytes(rep.afterBytes)}（释放 ${formatBytes(rep.freedBytes)}）`
        );
      }
    } catch (e) {
      message.error(String(e));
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
        message.success(`已导出脱敏 ${format.toUpperCase()} 操作日志（已自动抹除凭据与 Token）`);
      } else {
        const content = await api.exportActivityLogs(format);
        if (navigator.clipboard && content) {
          await navigator.clipboard.writeText(content);
        }
        message.success(`已生成脱敏 ${format.toUpperCase()} 日志并复制到剪贴板`);
      }
    } catch (e) {
      message.error(String(e));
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
        message.success(
          `安全缓存瘦身完成：清理 ${res.cleanedProfiles} 个窗口，释放 ${formatBytes(res.freedBytes)}（Cookie 与登录态 100% 保留）`
        );
      } else if (res && res.skippedRunning > 0) {
        message.info(`跳过 ${res.skippedRunning} 个正在运行的窗口，无闲置缓存可清理`);
      } else {
        message.info('当前所有闲置窗口缓存均已处于精简状态');
      }
    } catch (e) {
      message.error(String(e));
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
      message.success('已完成 v1.2 数据无损迁移');
    } catch (e) {
      message.error(String(e));
    } finally {
      setMigrating(false);
    }
  };

  const handleExportSettings = async () => {
    try {
      if (!isTauriRuntime()) {
        message.info('桌面运行态下将弹出保存对话框导出脱敏配置文件');
        return;
      }
      const { save } = await import('@tauri-apps/plugin-dialog');
      const dest = await save({
        title: '导出 LumaBrowse v2 配置（不含敏感凭据明文）',
        defaultPath: 'lumabrowse-v2-settings.json',
      });
      if (!dest) return;
      const n = await api.exportSettingsJson(dest);
      message.success(`已安全导出 ${n} 个窗口配置`);
    } catch (e) {
      message.error(String(e));
    }
  };

  const handlePreviewSettingsImport = async () => {
    if (!importText.trim()) {
      message.warning('请粘贴 JSON / CSV / TSV 文本');
      return;
    }
    try {
      const parsed = await api.importSettingsPreview(importText.trim());
      setImportPreview(parsed || []);
      message.success(`已解析 ${parsed?.length ?? 0} 条待导入窗口配置`);
    } catch (e) {
      message.error(String(e));
    }
  };

  const handleCommitSettingsImport = async () => {
    try {
      const ids = await api.importSettingsCommit(importText.trim());
      setImportModalOpen(false);
      setImportText('');
      setImportPreview([]);
      await refreshState();
      message.success(`已导入 ${ids?.length ?? 0} 个浏览器窗口`);
    } catch (e) {
      message.error(String(e));
    }
  };

  const handleExportProfileBackup = async () => {
    if (!backupProfileId) {
      message.warning('请先选择目标窗口');
      return;
    }
    if (!isTauriRuntime()) {
      message.info('桌面运行态下将弹出保存对话框导出单窗口备份');
      return;
    }
    try {
      const { save } = await import('@tauri-apps/plugin-dialog');
      const dest = await save({
        title: '导出单窗口备份文件',
        defaultPath: `profile-${backupProfileId}.lumabak.json`,
      });
      if (!dest) return;
      await api.exportProfileBackup(backupProfileId, dest, encryptBackup);
      message.success(encryptBackup ? '已导出 DPAPI 加密单窗口备份' : '已导出单窗口配置备份');
    } catch (e) {
      message.error(String(e));
    }
  };

  const handlePreviewProfileRestore = async (explicitPath?: string) => {
    const targetId = backupProfileId || profiles[0]?.id;
    if (!targetId) {
      message.warning('请先选择目标窗口');
      return;
    }
    if (!explicitPath && !isTauriRuntime()) {
      message.info('桌面运行态下将弹出文件选择框进行备份差异预览');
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
      message.error(String(e));
    }
  };

  return (
    <div className="luma-page-scroll">
      <div className="luma-kpi-strip">
        <div className="luma-kpi-item">
          <span className="luma-kpi-label">持久化引擎</span>
          <span className="luma-kpi-value" style={{ fontSize: 16 }}>
            redb ACID + DPAPI
          </span>
        </div>
        <div className="luma-kpi-item">
          <span className="luma-kpi-label">DPAPI 保护代理</span>
          <span className="luma-kpi-value tabular-nums">{bootstrap?.dpapi.encryptedProxies ?? 0}</span>
        </div>
        <div className="luma-kpi-item">
          <span className="luma-kpi-label">DPAPI 保护账号</span>
          <span className="luma-kpi-value tabular-nums">{bootstrap?.dpapi.encryptedAccounts ?? 0}</span>
        </div>
        <div className="luma-kpi-item">
          <span className="luma-kpi-label">数据目录</span>
          <Button
            size="small"
            icon={<FolderOpen size={13} />}
            style={{ width: 'fit-content', marginTop: 2 }}
            onClick={() => void api.openDataDir()}
          >
            打开本地目录
          </Button>
        </div>
      </div>

      {/* Card -1: Data Integrity Health Check, Safe Auto-Repair & Sanitized Log Export */}
      <div
        className="luma-surface-card"
        data-testid="integrity-health-card"
        style={{ padding: '16px 18px', marginBottom: 14 }}
      >
        <div
          style={{
            display: 'flex',
            alignItems: 'center',
            justifyContent: 'space-between',
            flexWrap: 'wrap',
            gap: 10,
            marginBottom: 12,
          }}
        >
          <div>
            <div style={{ fontSize: 15, fontWeight: 650, display: 'flex', alignItems: 'center', gap: 8 }}>
              {integrityReport?.healthy === false ? (
                <AlertTriangle size={16} color="#d97706" />
              ) : (
                <ShieldCheck size={16} color="var(--luma-success)" />
              )}
              <span>数据完整性一键体检与安全自愈</span>
              {integrityReport && (
                <Tag
                  color={integrityReport.healthy ? 'green' : 'orange'}
                  data-testid="integrity-status-tag"
                  style={{ margin: 0, fontWeight: 600 }}
                >
                  {integrityReport.healthy
                    ? '全部健康 · 0 异常'
                    : `发现 ${integrityReport.issues.length} 项待修复`}
                </Tag>
              )}
            </div>
            <div style={{ fontSize: 12, color: 'var(--luma-text-muted)', marginTop: 3 }}>
              实时核验 redb 事务库、Windows DPAPI 密文可解密性、扩展物理目录、悬挂引用与孤立会话目录；修复过程严格保留现有加密账号与正常会话。
            </div>
          </div>
          <Space size={8} wrap>
            <Button
              icon={<RefreshCw size={13} />}
              data-testid="integrity-check-btn"
              loading={integrityChecking}
              onClick={() => void runIntegrityCheck(false)}
            >
              立即体检
            </Button>
            <Button
              icon={<Database size={13} />}
              data-testid="compact-database-btn"
              loading={compactingDb}
              onClick={() => void handleCompactDatabase()}
            >
              紧缩数据库
            </Button>
            {integrityReport && integrityReport.issues.some((i) => i.repairable) && (
              <Button
                type="primary"
                icon={<Wrench size={13} />}
                data-testid="integrity-repair-btn"
                loading={integrityRepairing}
                onClick={() => void handleRepairIntegrity()}
              >
                一键安全修复 ({integrityReport.issues.filter((i) => i.repairable).length})
              </Button>
            )}
            <Button
              icon={<FileText size={13} />}
              data-testid="export-logs-json-btn"
              loading={exportingLogs === 'json'}
              onClick={() => void handleExportActivityLogs('json')}
            >
              导出日志 JSON
            </Button>
            <Button
              icon={<FileSpreadsheet size={13} />}
              data-testid="export-logs-csv-btn"
              loading={exportingLogs === 'csv'}
              onClick={() => void handleExportActivityLogs('csv')}
            >
              导出日志 CSV
            </Button>
          </Space>
        </div>

        {integrityReport && (
          <div style={{ display: 'flex', flexDirection: 'column', gap: 10 }}>
            <div style={{ display: 'flex', flexWrap: 'wrap', gap: 8 }}>
              <Tag color={integrityReport.redbOk ? 'green' : 'red'} style={{ margin: 0 }}>
                redb 核心库：{integrityReport.redbOk ? 'ACID 校验正常' : '读取异常'}
              </Tag>
              <Tag
                color={integrityReport.dpapiCorrupted === 0 ? 'green' : 'red'}
                className="tabular-nums"
                data-testid="integrity-dpapi-badge"
                style={{ margin: 0 }}
              >
                DPAPI 实时解密：{integrityReport.dpapiHealthy} / {integrityReport.dpapiChecked} 正常
              </Tag>
              <Tag
                color={integrityReport.missingExtensionsCount === 0 ? 'green' : 'orange'}
                className="tabular-nums"
                style={{ margin: 0 }}
              >
                缺失扩展目录：{integrityReport.missingExtensionsCount}
              </Tag>
              <Tag
                color={integrityReport.danglingRefsCount === 0 ? 'green' : 'orange'}
                className="tabular-nums"
                style={{ margin: 0 }}
              >
                悬挂引用：{integrityReport.danglingRefsCount}
              </Tag>
              <Tag
                color={integrityReport.orphanSessionDirsCount === 0 ? 'green' : 'orange'}
                className="tabular-nums"
                style={{ margin: 0 }}
              >
                孤立会话目录：{integrityReport.orphanSessionDirsCount}
                {integrityReport.orphanSessionBytes > 0
                  ? ` (${formatBytes(integrityReport.orphanSessionBytes)})`
                  : ''}
              </Tag>
              {compactReport && (
                <Tag
                  color="cyan"
                  className="tabular-nums"
                  data-testid="compact-database-result"
                  data-before-bytes={compactReport.beforeBytes}
                  data-after-bytes={compactReport.afterBytes}
                  style={{ margin: 0, fontWeight: 600 }}
                >
                  redb 紧缩：{formatBytes(compactReport.beforeBytes)} →{' '}
                  {formatBytes(compactReport.afterBytes)}
                  {compactReport.freedBytes > 0
                    ? `（释放 ${formatBytes(compactReport.freedBytes)}）`
                    : '（已最紧凑）'}
                </Tag>
              )}
            </div>

            {integrityReport.healthy ? (
              <div
                className="luma-fp-audit-card ok"
                data-testid="integrity-healthy-banner"
                style={{ marginBottom: 0, display: 'flex', alignItems: 'center', gap: 8, fontSize: 12.5 }}
              >
                <CheckCircle2 size={15} color="#16a34a" style={{ flexShrink: 0 }} />
                <span>
                  全部本地数据完整健康，0 异常（已核验 {integrityReport.profilesCount} 个窗口、
                  {integrityReport.routesCount} 条代理、{integrityReport.accountsCount} 个账号与{' '}
                  {integrityReport.dpapiChecked} 条 DPAPI 密文）。
                </span>
              </div>
            ) : (
              <div
                data-testid="integrity-issues-list"
                style={{ display: 'flex', flexDirection: 'column', gap: 6 }}
              >
                {integrityReport.issues.map((iss) => (
                  <div
                    key={iss.id}
                    data-testid={`integrity-issue-${iss.category}`}
                    className="luma-subtle-box"
                    style={{
                      padding: '8px 11px',
                      display: 'flex',
                      alignItems: 'center',
                      justifyContent: 'space-between',
                      gap: 10,
                      borderLeft: `3px solid ${iss.severity === 'error' ? '#e11d48' : '#d97706'}`,
                    }}
                  >
                    <div style={{ minWidth: 0 }}>
                      <div style={{ fontSize: 12.5, fontWeight: 600 }}>{iss.title}</div>
                      <div style={{ fontSize: 11.5, color: 'var(--luma-text-muted)', wordBreak: 'break-all' }}>
                        {iss.detail}
                      </div>
                    </div>
                    <Tag color={iss.repairable ? 'blue' : 'red'} style={{ margin: 0, flexShrink: 0 }}>
                      {iss.repairable ? '可安全自愈' : '需人工核查'}
                    </Tag>
                  </div>
                ))}
              </div>
            )}
          </div>
        )}
      </div>

      {/* Card 0: Local Storage Breakdown & Non-Destructive Cache Pruner */}
      <div
        className="luma-surface-card"
        data-testid="storage-usage-card"
        style={{ padding: '16px 18px', marginBottom: 14 }}
      >
        <div
          style={{
            display: 'flex',
            alignItems: 'center',
            justifyContent: 'space-between',
            flexWrap: 'wrap',
            gap: 10,
            marginBottom: 12,
          }}
        >
          <div>
            <div style={{ fontSize: 15, fontWeight: 650, display: 'flex', alignItems: 'center', gap: 8 }}>
              <HardDrive size={16} color="var(--luma-accent)" />
              <span>本地磁盘占用透视与一键安全缓存瘦身</span>
              {storageReport && (
                <Tag className="tabular-nums" style={{ margin: 0, fontWeight: 600 }}>
                  总计 {formatBytes(storageReport.totalBytes)}
                </Tag>
              )}
            </div>
            <div style={{ fontSize: 12, color: 'var(--luma-text-muted)', marginTop: 3 }}>
              仅清除已关闭窗口的 Cache / Code Cache / GPUCache / ShaderCache / Crashpad，100% 保留 Cookies、LocalStorage、书签与登录态。
            </div>
          </div>
          <Space size={8} wrap>
            <Button
              icon={<RefreshCw size={13} />}
              data-testid="storage-refresh-btn"
              loading={storageLoading}
              onClick={() => void loadStorageUsage()}
            >
              刷新统计
            </Button>
            <Button
              type="primary"
              icon={<Sparkles size={13} />}
              data-testid="storage-prune-btn"
              loading={pruningAll}
              disabled={!storageReport || storageReport.prunableCacheBytes === 0}
              onClick={() => void handlePruneCaches()}
            >
              一键安全清理闲置缓存
              {storageReport && storageReport.prunableCacheBytes > 0
                ? ` (${formatBytes(storageReport.prunableCacheBytes)})`
                : ''}
            </Button>
          </Space>
        </div>

        {storageReport && (() => {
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
            <div style={{ display: 'flex', flexDirection: 'column', gap: 12 }}>
              <div
                style={{
                  height: 10,
                  borderRadius: 999,
                  overflow: 'hidden',
                  display: 'flex',
                  background: 'var(--luma-bg-subtle)',
                  border: '1px solid var(--luma-border)',
                }}
              >
                {segments.map((seg) => {
                  const pct = (seg.bytes / total) * 100;
                  if (pct <= 0) return null;
                  return (
                    <Tooltip key={seg.key} title={`${seg.label}：${formatBytes(seg.bytes)}`}>
                      <div
                        style={{
                          width: `${Math.max(pct, 1.2)}%`,
                          background: seg.color,
                          transition: 'width 240ms ease',
                        }}
                      />
                    </Tooltip>
                  );
                })}
              </div>

              <div
                style={{
                  display: 'flex',
                  alignItems: 'center',
                  gap: 14,
                  flexWrap: 'wrap',
                  fontSize: 12,
                }}
              >
                {segments.map((seg) => (
                  <span
                    key={seg.key}
                    data-testid={`storage-stat-${seg.key}`}
                    style={{ display: 'inline-flex', alignItems: 'center', gap: 6 }}
                  >
                    <span
                      style={{
                        width: 8,
                        height: 8,
                        borderRadius: '50%',
                        background: seg.color,
                        display: 'inline-block',
                      }}
                    />
                    <span style={{ color: 'var(--luma-text-secondary)' }}>{seg.label}</span>
                    <strong className="tabular-nums">{formatBytes(seg.bytes)}</strong>
                  </span>
                ))}
              </div>

              {storageReport.topProfiles.length > 0 && (
                <Table<ProfileStorageItem>
                  size="small"
                  rowKey="profileId"
                  pagination={false}
                  scroll={{ x: 'max-content' }}
                  dataSource={storageReport.topProfiles}
                  columns={[
                    {
                      title: '窗口',
                      key: 'name',
                      render: (_, item) => (
                        <Space size={6}>
                          <Tag className="tabular-nums" style={{ margin: 0, fontSize: 11 }}>
                            {formatProfileCode(item.profileId)}
                          </Tag>
                          <span style={{ fontWeight: 550 }}>{item.profileName}</span>
                          {item.running && (
                            <Tag color="green" style={{ margin: 0, fontSize: 11 }}>
                              运行中（自动跳过）
                            </Tag>
                          )}
                          {item.trashed && (
                            <Tag style={{ margin: 0, fontSize: 11 }}>已移入回收站</Tag>
                          )}
                        </Space>
                      ),
                    },
                    {
                      title: '登录态与配置',
                      dataIndex: 'stateBytes',
                      width: 120,
                      render: (v: number) => (
                        <span className="tabular-nums" style={{ color: 'var(--luma-text-secondary)' }}>
                          {formatBytes(v)}
                        </span>
                      ),
                    },
                    {
                      title: '可清理缓存',
                      dataIndex: 'cacheBytes',
                      width: 120,
                      render: (v: number) => (
                        <span
                          className="tabular-nums"
                          style={{
                            fontWeight: v > 0 ? 600 : 400,
                            color: v > 0 ? '#d97706' : 'var(--luma-text-muted)',
                          }}
                        >
                          {formatBytes(v)}
                        </span>
                      ),
                    },
                    {
                      title: '总占用',
                      dataIndex: 'totalBytes',
                      width: 108,
                      render: (v: number) => <span className="tabular-nums">{formatBytes(v)}</span>,
                    },
                    {
                      title: '操作',
                      key: 'op',
                      width: 88,
                      render: (_, item) => (
                        <Button
                          size="small"
                          type="link"
                          style={{ padding: 0 }}
                          data-testid={`prune-single-profile-btn-${item.profileId}`}
                          disabled={item.running || item.cacheBytes === 0}
                          loading={pruningId === item.profileId}
                          onClick={() => void handlePruneCaches([item.profileId])}
                        >
                          安全瘦身
                        </Button>
                      ),
                    },
                  ]}
                />
              )}
            </div>
          );
        })()}
      </div>

      {/* Card 1: v1.2 Migration */}
      <div className="luma-surface-card" style={{ padding: '16px 18px', marginBottom: 14 }}>
        <div
          style={{
            display: 'flex',
            alignItems: 'center',
            justifyContent: 'space-between',
            flexWrap: 'wrap',
            gap: 10,
          }}
        >
          <div>
            <div style={{ fontSize: 15, fontWeight: 650, display: 'flex', alignItems: 'center', gap: 8 }}>
              <ArrowRightLeft size={16} color="var(--luma-accent)" />
              <span>LumaBrowse v1.2 无损一键迁移</span>
            </div>
            <div style={{ fontSize: 12.5, color: 'var(--luma-text-muted)', marginTop: 3 }}>
              自动迁移旧版窗口、46 项指纹、代理库、账号与扩展，并将旧版 WebView2 运行时无缝升级为真实独立 Chromium 内核。
            </div>
          </div>
          <Space size={8}>
            <Button type="primary" loading={migrating} onClick={() => void handleMigrateV12(false)}>
              自动检测并迁移
            </Button>
            <Button loading={migrating} onClick={() => void handleMigrateV12(true)}>
              手动选择 v1.2 文件
            </Button>
            <Popover
              open={v12PathPopover}
              onOpenChange={setV12PathPopover}
              trigger="click"
              placement="bottomRight"
              content={
                <Space.Compact style={{ width: 340 }}>
                  <Input
                    size="small"
                    data-testid="v12-manual-path-input"
                    placeholder="粘贴 profiles.json 完整路径..."
                    value={v12ManualPath}
                    onChange={(e) => setV12ManualPath(e.target.value)}
                    onPressEnter={() =>
                      v12ManualPath.trim() && void handleMigrateV12(false, v12ManualPath.trim())
                    }
                  />
                  <Button
                    size="small"
                    type="primary"
                    data-testid="v12-manual-path-submit"
                    loading={migrating}
                    onClick={() =>
                      v12ManualPath.trim() && void handleMigrateV12(false, v12ManualPath.trim())
                    }
                  >
                    迁移
                  </Button>
                </Space.Compact>
              }
            >
              <Button data-testid="v12-path-popover-btn">指定路径</Button>
            </Popover>
          </Space>
        </div>

        {migrationReport && (
          <Alert
            type="success"
            showIcon
            data-testid="v12-migration-report"
            style={{ marginTop: 12, borderRadius: 8 }}
            message={`迁移完成：导入 ${migrationReport.importedProfiles} 个窗口、${migrationReport.importedRoutes} 条代理、${migrationReport.importedAccounts} 条账号、${migrationReport.importedExtensions} 个扩展`}
            description={`来源：${migrationReport.sourcePath}；其中 ${migrationReport.migratedWebview2Count} 个旧版 WebView2 窗口已自动升级为真实 Chromium 独立内核。`}
          />
        )}
      </div>

      {/* Card 2: Global JSON / CSV / TSV Export & Import */}
      <div className="luma-surface-card" style={{ padding: '16px 18px', marginBottom: 14 }}>
        <div
          style={{
            display: 'flex',
            alignItems: 'center',
            justifyContent: 'space-between',
            flexWrap: 'wrap',
            gap: 10,
          }}
        >
          <div>
            <div style={{ fontSize: 15, fontWeight: 650, display: 'flex', alignItems: 'center', gap: 8 }}>
              <Database size={16} color="var(--luma-accent)" />
              <span>全局配置导出与批量表格导入（JSON / CSV / TSV）</span>
            </div>
            <div style={{ fontSize: 12.5, color: 'var(--luma-text-muted)', marginTop: 3 }}>
              所有导出自动过滤代理与账号明文密钥；导入前提供字段解析预览，确保数据安全可控。
            </div>
          </div>
          <Space size={8}>
            <Button icon={<Download size={14} />} onClick={() => void handleExportSettings()}>
              导出脱敏 JSON
            </Button>
            <Button icon={<Upload size={14} />} onClick={() => setImportModalOpen(true)}>
              批量导入 (JSON / CSV / TSV)
            </Button>
          </Space>
        </div>
      </div>

      {/* Card 3: Per-Profile Encrypted Backup & Diff Restore */}
      <div className="luma-surface-card" style={{ padding: '16px 18px' }}>
        <div style={{ fontSize: 15, fontWeight: 650, display: 'flex', alignItems: 'center', gap: 8, marginBottom: 10 }}>
          <ShieldCheck size={16} color="var(--luma-success)" />
          <span>单窗口 DPAPI 加密备份与差异对比恢复</span>
        </div>
        <div style={{ display: 'flex', alignItems: 'center', gap: 10, flexWrap: 'wrap' }}>
          <Select
            style={{ width: 240 }}
            placeholder="选择目标窗口"
            value={backupProfileId}
            onChange={setBackupProfileId}
            options={profiles.map((p) => ({
              value: p.id,
              label: `${formatProfileCode(p.id)} · ${p.config.name}`,
            }))}
          />
          <Space size={6}>
            <Switch
              size="small"
              aria-label="DPAPI 加密导出"
              checked={encryptBackup}
              onChange={setEncryptBackup}
            />
            <span style={{ fontSize: 12.5 }}>DPAPI 加密导出</span>
          </Space>
          <Button icon={<Download size={14} />} onClick={() => void handleExportProfileBackup()}>
            导出窗口备份
          </Button>
          <Button icon={<Upload size={14} />} onClick={() => void handlePreviewProfileRestore()}>
            预览并恢复备份
          </Button>
          <Popover
            open={backupPathPopover}
            onOpenChange={setBackupPathPopover}
            trigger="click"
            placement="bottomRight"
            content={
              <Space.Compact style={{ width: 340 }}>
                <Input
                  size="small"
                  data-testid="backup-manual-path-input"
                  placeholder="粘贴 .lumabak.json 备份路径..."
                  value={backupManualPath}
                  onChange={(e) => setBackupManualPath(e.target.value)}
                  onPressEnter={() =>
                    backupManualPath.trim() && void handlePreviewProfileRestore(backupManualPath.trim())
                  }
                />
                <Button
                  size="small"
                  type="primary"
                  data-testid="backup-manual-path-submit"
                  onClick={() =>
                    backupManualPath.trim() && void handlePreviewProfileRestore(backupManualPath.trim())
                  }
                >
                  对比差异
                </Button>
              </Space.Compact>
            }
          >
            <Button data-testid="backup-path-popover-btn">按路径对比</Button>
          </Popover>
        </div>
      </div>

      <Modal
        title="批量导入窗口配置（JSON / CSV / TSV）"
        open={importModalOpen}
        onCancel={() => setImportModalOpen(false)}
        width={620}
        footer={[
          <Button key="cancel" onClick={() => setImportModalOpen(false)}>
            取消
          </Button>,
          <Button key="preview" onClick={() => void handlePreviewSettingsImport()}>
            解析预览
          </Button>,
          <Button
            key="commit"
            type="primary"
            disabled={importPreview.length === 0}
            onClick={() => void handleCommitSettingsImport()}
          >
            确认导入 ({importPreview.length})
          </Button>,
        ]}
      >
        <Space direction="vertical" style={{ width: '100%' }} size={10}>
          <Input.TextArea
            rows={7}
            placeholder="粘贴 LumaBrowse JSON 配置，或带表头的 CSV/TSV（如 name,group,proxy,note,tags）"
            value={importText}
            onChange={(e) => setImportText(e.target.value)}
          />
          {importPreview.length > 0 && (
            <div className="luma-subtle-box" style={{ padding: 10, maxHeight: 170, overflowY: 'auto' }}>
              {importPreview.map((item, idx) => (
                <div key={idx} style={{ fontSize: 12.5, padding: '3px 0' }}>
                  <Tag color="blue" style={{ marginRight: 6 }}>
                    {item.runtime}
                  </Tag>
                  <strong>{item.name}</strong> · {item.group || '默认项目'} · {item.note || '无备注'}
                </div>
              ))}
            </div>
          )}
        </Space>
      </Modal>

      <Modal
        title={`备份差异对比：${restorePreview?.preview.profileName || ''}`}
        open={Boolean(restorePreview)}
        onCancel={() => setRestorePreview(null)}
        onOk={async () => {
          if (!restorePreview) return;
          await api.restoreProfileBackup(restorePreview.profileId, restorePreview.path);
          setRestorePreview(null);
          await refreshState();
          message.success('已按备份文件恢复窗口配置');
        }}
        okText="确认覆盖恢复"
        width={640}
      >
        {restorePreview && (
          <div data-testid="backup-diff-modal">
            <Space style={{ marginBottom: 10 }}>
              <Tag color={restorePreview.preview.encrypted ? 'green' : 'default'} style={{ margin: 0 }}>
                {restorePreview.preview.encrypted ? 'DPAPI 硬件加密信封已解密校验' : '普通 JSON 备份'}
              </Tag>
              <Tag color="blue" style={{ margin: 0 }}>
                共检测到 {restorePreview.preview.changes.length} 项字段差异
              </Tag>
            </Space>
            <Table
              rowKey="field"
              size="small"
              pagination={false}
              dataSource={restorePreview.preview.changes}
              columns={[
                { title: '字段', dataIndex: 'label', width: 130 },
                { title: '当前值', dataIndex: 'before' },
                { title: '备份值', dataIndex: 'after' },
              ]}
            />
          </div>
        )}
      </Modal>
    </div>
  );
};
