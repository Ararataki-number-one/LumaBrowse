import { reportError } from '../../runtime/actions';
import { useState } from 'react';
import {
  AlertTriangle,
  ArrowUpCircle,
  CheckCircle2,
  Download,
  FolderOpen,
  RefreshCw,
  ShieldCheck,
  X,
} from 'lucide-react';
import { api } from '../../api/client';
import { Badge, Button, Checkbox, Switch, toast } from '../../components/ui';
import { useSyncUpdaterStore, type SyncUpdaterStoreState } from '../../store/useSyncUpdaterStore';
import { formatBytes, formatTimestamp } from '../../theme/tokens';
import type { SettingsSectionProps } from './types';

interface UpdateCardProps extends SettingsSectionProps {
  appVersion: string | undefined;
  runningCount: number;
  refreshUpdateStatus: SyncUpdaterStoreState['refreshUpdateStatus'];
}

export function UpdateCard({
  prefs,
  savePreferences,
  appVersion,
  runningCount,
  refreshUpdateStatus,
}: UpdateCardProps) {
  const [closeProfilesOnUpdate, setCloseProfilesOnUpdate] = useState(false);
  const [installingUpdate, setInstallingUpdate] = useState(false);

  const updateStatus = useSyncUpdaterStore((s) => s.updateStatus);
  const updateChecking = useSyncUpdaterStore((s) => s.updateChecking);
  const updateError = useSyncUpdaterStore((s) => s.updateError);
  const checkForUpdates = useSyncUpdaterStore((s) => s.checkForUpdates);
  const startUpdateDownload = useSyncUpdaterStore((s) => s.startUpdateDownload);
  const cancelUpdateDownload = useSyncUpdaterStore((s) => s.cancelUpdateDownload);
  const skipUpdateVersion = useSyncUpdaterStore((s) => s.skipUpdateVersion);

  const currentVersion = updateStatus?.currentVersion || appVersion || '3.2.0';
  const lastCheckedAt = updateStatus?.lastCheckedAt || prefs.lastUpdateCheckAt || 0;
  const availUpdate = updateStatus?.availableUpdate ?? null;
  const updateAvailable = Boolean(updateStatus?.updateAvailable && availUpdate);
  const dlState = updateStatus?.downloadState || 'idle';
  const dlProgress = updateStatus?.progress ?? null;
  const runningCountForUpdate = updateStatus?.runningProfilesCount ?? runningCount;
  const isDownloadingOrVerifying = dlState === 'downloading' || dlState === 'verifying';
  const isReadyToInstall = dlState === 'ready' && updateAvailable;
  const displayUpdateErr = updateError || updateStatus?.lastError || '';

  const handleCheckUpdateNow = async () => {
    try {
      const st = await checkForUpdates(false);
      if (st?.updateAvailable && st.availableUpdate) {
        toast.success(`检测到新版本 v${st.availableUpdate.version}`);
      } else {
        toast.success(`当前已是最新版本 v${currentVersion}`);
      }
    } catch (e) {
      toast.error(`检查更新失败：${String(e)}`);
    }
  };

  const handleDownloadUpdate = async () => {
    try {
      await startUpdateDownload();
      toast.info('已开始安全流式下载更新包');
    } catch (e) {
      toast.error(`启动下载失败：${String(e)}`);
    }
  };

  const handleInstallAndRestart = async () => {
    setInstallingUpdate(true);
    try {
      await api.updaterInstallAndRestart(closeProfilesOnUpdate);
      toast.success('正在启动便携原子替换并重启 lulu浏览器...');
    } catch (e) {
      setInstallingUpdate(false);
      toast.error(`启动安装失败：${String(e)}`);
    }
  };

  return (
    <section
      data-testid="settings-updater-card"
      className="rounded-[12px] border border-hairline bg-canvas px-4 py-3 flex flex-col gap-2.5"
    >
      <div className="flex flex-wrap items-center justify-between gap-2.5">
        <div className="flex items-center gap-2 min-w-0">
          <ArrowUpCircle className="h-4 w-4 text-accent shrink-0" />
          <h2 className="m-0 text-[14.5px] font-semibold text-ink">软件更新</h2>
          <Badge variant="default" className="font-mono tabular-nums">
            lulu浏览器 v{currentVersion}
          </Badge>
          {updateAvailable && availUpdate && (
            <Badge
              variant={isReadyToInstall ? 'success' : 'accent'}
              data-testid="updater-new-version-badge"
              className="tabular-nums"
            >
              {isReadyToInstall
                ? `v${availUpdate.version} 已校验就绪`
                : `新版本 v${availUpdate.version}`}
            </Badge>
          )}
        </div>

        <div className="flex items-center gap-2 shrink-0">
          <span className="text-[11.5px] text-ink-muted tabular-nums">
            {lastCheckedAt > 0 ? `上次检查：${formatTimestamp(lastCheckedAt)}` : '尚未检查'}
          </span>
          <Button
            size="sm"
            variant="outline"
            data-testid="updater-check-now-btn"
            loading={updateChecking}
            disabled={isDownloadingOrVerifying}
            onClick={() => void handleCheckUpdateNow()}
          >
            <RefreshCw className="h-3.5 w-3.5" />
            <span>立即检查更新</span>
          </Button>
        </div>
      </div>

      <div className="flex items-center justify-between gap-4 border-t border-hairline pt-2.5">
        <div>
          <div className="text-[13px] font-medium text-ink">启动时自动检查更新</div>
          <div className="text-[11.5px] text-ink-muted mt-0.5">
            启动 6 秒后在后台静默检查新版本，不阻塞冷启动；仅通过官方 HTTPS 白名单 + 双重 SHA-256 校验，绝不覆盖本地数据目录
          </div>
        </div>
        <Switch
          aria-label="启动时自动检查更新"
          data-testid="updater-auto-check-switch"
          checked={prefs.autoCheckUpdates !== false}
          onCheckedChange={(v) => {
            void savePreferences({ autoCheckUpdates: v }).then(() => refreshUpdateStatus());
          }}
        />
      </div>

      {displayUpdateErr && (
        <div
          data-testid="updater-error-banner"
          className="flex items-center gap-2 rounded-[9px] border border-danger/30 bg-danger-soft px-3 py-2 text-[12px] text-danger"
        >
          <AlertTriangle className="h-3.5 w-3.5 shrink-0" />
          <span className="break-words">{displayUpdateErr}</span>
        </div>
      )}

      {!updateAvailable && lastCheckedAt > 0 && !displayUpdateErr && (
        <div
          data-testid="updater-uptodate-banner"
          className="flex items-center gap-2 rounded-[9px] border border-success/25 bg-success-soft/75 px-3 py-2 text-[12px] text-ink"
        >
          <CheckCircle2 className="h-4 w-4 text-success shrink-0" />
          <span>当前已是最新版本（v{currentVersion} · Windows x64 便携版）。</span>
        </div>
      )}

      {updateAvailable && availUpdate && (
        <div
          data-testid="updater-available-panel"
          className="rounded-[10px] border border-hairline bg-subtle/60 p-3.5 flex flex-col gap-3"
        >
          <div className="flex flex-wrap items-center justify-between gap-2">
            <div className="flex flex-wrap items-center gap-2">
              <span className="text-[13.5px] font-semibold text-ink">
                lulu浏览器 v{availUpdate.version}
              </span>
              {availUpdate.sizeBytes > 0 && (
                <Badge className="tabular-nums">{formatBytes(availUpdate.sizeBytes)}</Badge>
              )}
              {availUpdate.publishedAt && (
                <span className="text-[11.5px] text-ink-muted tabular-nums">
                  {availUpdate.publishedAt.slice(0, 10)}
                </span>
              )}
              {updateStatus?.skippedVersion === availUpdate.version && (
                <Badge variant="default">已跳过提醒</Badge>
              )}
            </div>
            <Badge variant="success" className="text-[10.5px]">
              <ShieldCheck className="h-3 w-3" />
              <span>HTTPS 白名单 · 双重 SHA-256 校验</span>
            </Badge>
          </div>

          {availUpdate.notes && (
            <section data-testid="update-highlights" className="p5-readable max-h-[152px] overflow-y-auto rounded-[8px] border border-hairline bg-canvas px-4 py-3 text-xs text-ink-secondary leading-relaxed">
              <h3 className="font-semibold text-ink mb-1.5">本次更新亮点</h3>
              <ul className="list-disc pl-4 space-y-1 break-words">
                {availUpdate.notes
                  .split(/\r?\n/)
                  .map((line) => line.trim())
                  .filter((line) => line && !line.startsWith('#'))
                  .slice(0, 16)
                  .map((line, i) => (
                    <li key={i}>
                      {line.replace(/^[-*]\s+/, '').replace(/\[([^\]]+)\]\([^)]+\)/g, '$1').replace(/[\x60*]/g, '')}
                    </li>
                  ))}
              </ul>
            </section>
          )}
          <label className="p5-readable flex flex-wrap gap-2 items-center text-xs font-medium text-ink">
            <input
              type="checkbox"
              data-testid="install-on-exit"
              checked={!!updateStatus?.installOnExit}
              onChange={async (e) => {
                const enabled = e.target.checked;
                try {
                  await api.installOnExit(enabled);
                  await refreshUpdateStatus();
                  if (enabled && !isDownloadingOrVerifying && !isReadyToInstall) {
                    await handleDownloadUpdate();
                  }
                } catch {
                  toast.error('无法设置退出更新，请稍后重试');
                }
              }}
            />
            后台下载，退出软件时自动完成替换
            <span className="font-normal text-ink-secondary">仅本次运行有效 · 校验完成后生效 · 退出后不重启</span>
          </label>

          {/* Live Streaming Download & Verification Progress */}
          {isDownloadingOrVerifying && (
            <div data-testid="updater-progress-box" className="flex flex-col gap-2">
              <div className="flex flex-wrap items-center justify-between gap-2 text-[12px]">
                <span className="font-medium text-ink">
                  {dlState === 'verifying'
                    ? '正在校验整包 SHA-256 与内部 SHA256SUMS.txt 文件清单...'
                    : '正在安全流式下载便携更新包...'}
                </span>
                <span className="tabular-nums text-ink-secondary">
                  {dlProgress ? `${dlProgress.percent}%` : '0%'}
                  {dlProgress && dlProgress.speedBytesPerSec > 0
                    ? ` · ${formatBytes(dlProgress.speedBytesPerSec)}/s`
                    : ''}
                  {dlProgress && dlProgress.totalBytes
                    ? ` · ${formatBytes(dlProgress.downloadedBytes)} / ${formatBytes(dlProgress.totalBytes)}`
                    : ''}
                </span>
              </div>
              <div className="h-2 w-full overflow-hidden rounded-full bg-canvas border border-hairline">
                <div
                  className="h-full rounded-full bg-accent transition-[width] duration-150"
                  style={{ width: `${Math.max(4, dlProgress?.percent ?? 0)}%` }}
                />
              </div>
              <div className="flex justify-end">
                <Button
                  size="xs"
                  variant="outline"
                  data-testid="updater-cancel-btn"
                  onClick={() =>
                    void cancelUpdateDownload().then(() =>
                      toast.info('已取消下载并清理临时文件')
                    ).catch(reportError)
                  }
                >
                  <X className="h-3 w-3" />
                  <span>取消下载</span>
                </Button>
              </div>
            </div>
          )}

          {/* Ready to Install State (Verified!) */}
          {isReadyToInstall && (
            <div
              data-testid="updater-ready-panel"
              className="flex flex-col gap-2.5 border-t border-hairline pt-2.5"
            >
              <div className="flex flex-wrap items-center justify-between gap-2">
                <span className="inline-flex items-center gap-1.5 text-[12.5px] font-medium text-success">
                  <CheckCircle2 className="h-4 w-4 shrink-0" />
                  <span>
                    更新包已通过整包 SHA-256 与内部 SHA256SUMS.txt 双重完整性校验，支持异常自动回滚
                  </span>
                </span>
              </div>

              {!updateStatus?.installDirWritable && (
                <div className="rounded-[8px] border border-warning/35 bg-warning-soft px-3 py-2 text-[12px] text-ink">
                  当前程序所在目录无写入权限，请点击下方「打开安装包目录手动覆盖」完成便携升级（本地数据目录 100% 保留）。
                </div>
              )}

              <div className="flex flex-wrap items-center justify-between gap-2.5">
                <label className="inline-flex items-center gap-2 text-[12px] text-ink-secondary cursor-pointer select-none">
                  <Checkbox
                    checked={closeProfilesOnUpdate}
                    onCheckedChange={setCloseProfilesOnUpdate}
                  />
                  <span>
                    同时关闭运行中的隔离浏览器窗口
                    {runningCountForUpdate > 0
                      ? `（当前 ${runningCountForUpdate} 个运行中，不勾选则保留继续运行）`
                      : '（不勾选则保留已打开隔离窗口继续运行）'}
                  </span>
                </label>

                <div className="flex items-center gap-1.5 shrink-0">
                  <Button
                    size="sm"
                    variant={updateStatus?.installDirWritable ? 'outline' : 'soft'}
                    data-testid="updater-open-staged-btn"
                    onClick={() => void api.updaterOpenStagedDir().catch(reportError)}
                  >
                    <FolderOpen className="h-3.5 w-3.5" />
                    <span>
                      {updateStatus?.installDirWritable
                        ? '打开安装包目录'
                        : '打开安装包目录手动覆盖'}
                    </span>
                  </Button>
                  {updateStatus?.installDirWritable && (
                    <Button
                      size="sm"
                      variant="primary"
                      data-testid="updater-install-btn"
                      loading={installingUpdate}
                      onClick={() => void handleInstallAndRestart()}
                    >
                      <ArrowUpCircle className="h-3.5 w-3.5" />
                      <span>立即重启并安装</span>
                    </Button>
                  )}
                </div>
              </div>
            </div>
          )}

          {/* Idle / Error Actions */}
          {!isDownloadingOrVerifying && !isReadyToInstall && (
            <div className="flex flex-wrap items-center justify-end gap-2">
              <Button
                size="sm"
                variant="outline"
                data-testid="updater-skip-btn"
                onClick={() =>
                  void skipUpdateVersion(availUpdate.version).then(() =>
                    toast.info(`已跳过 v${availUpdate.version} 更新提醒`)
                  ).catch(reportError)
                }
              >
                跳过此版本
              </Button>
              <Button
                size="sm"
                variant="primary"
                data-testid="updater-download-btn"
                onClick={() => void handleDownloadUpdate()}
              >
                <Download className="h-3.5 w-3.5" />
                <span>下载更新</span>
              </Button>
            </div>
          )}
        </div>
      )}
    </section>
  );
}
