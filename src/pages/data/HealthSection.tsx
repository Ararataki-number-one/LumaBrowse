import {
  AlertTriangle,
  CheckCircle2,
  Database,
  FileSpreadsheet,
  FileText,
  HardDrive,
  RefreshCw,
  ShieldCheck,
  Sparkles,
  Wrench,
} from 'lucide-react';
import { cn } from '../../lib/cn';
import { formatBytes, formatProfileCode } from '../../theme/tokens';

import { Badge, Button, Tooltip } from '../../components/ui';

import { type DataPageModel } from './useDataPageModel';

export function HealthSection({ model }: { model: DataPageModel }) {
  const {
    activeTab,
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
  } = model;
  return (
    <>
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
                    DPAPI 实时解密：{integrityReport.dpapiHealthy} / {integrityReport.dpapiChecked} 正常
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
                    <Badge className="tabular-nums">总计 {formatBytes(storageReport.totalBytes)}</Badge>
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
    </>
  );
}
