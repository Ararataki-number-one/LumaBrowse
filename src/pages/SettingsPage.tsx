import React, { useEffect, useMemo, useState } from 'react';
import {
  AlertTriangle,
  ArrowUpCircle,
  Check,
  CheckCircle2,
  ChevronLeft,
  ChevronRight,
  Compass,
  Download,
  FolderOpen,
  HelpCircle,
  Keyboard,
  Palette,
  RefreshCw,
  RotateCcw,
  ShieldCheck,
  SlidersHorizontal,
  Trash2,
  X,
} from 'lucide-react';
import { api } from '../api/client';
import { IdleTabFreezeControls } from '../components/IdleTabFreezeControls';
import type { CloseBehavior, EngineFamily, ThemeMode } from '../api/types';
import { cn } from '../lib/cn';
import {
  loadDefaultStartChoice,
  saveDefaultStartPage,
  useAppStore,
  type StartPageChoice,
} from '../store/useAppStore';
import { useSyncUpdaterStore } from '../store/useSyncUpdaterStore';
import { formatBytes, formatTimestamp } from '../theme/tokens';
import {
  DEFAULT_SHORTCUTS,
  SHORTCUT_DEFINITIONS,
  recordShortcutFromEvent,
  resolveShortcuts,
  type ShortcutActionId,
} from '../utils/shortcuts';
import {
  Badge,
  Button,
  Checkbox,
  Input,
  SegmentedTabs,
  Select,
  Switch,
  toast,
} from '../components/ui';

const BIG_THEME_CARDS: Array<{
  mode: ThemeMode;
  title: string;
  desc: string;
  shellBg: string;
  canvasBg: string;
  accentBg: string;
  barBg: string;
}> = [
  {
    mode: 'light',
    title: '纯净浅色',
    desc: '云母浅灰壳体 + 纯白工作画布 + 黛蓝主控',
    shellBg: '#ECEFF4',
    canvasBg: '#FFFFFF',
    accentBg: '#2563EB',
    barBg: '#E2E8F0',
  },
  {
    mode: 'dark',
    title: '曜石深色',
    desc: '深邃曜石底色 + 抬升画布 + 顶边折射高光',
    shellBg: '#090B10',
    canvasBg: '#121620',
    accentBg: '#60A5FA',
    barBg: '#1E2534',
  },
  {
    mode: 'warm',
    title: '暖砂纸感',
    desc: '低蓝光米瓷纸感 + 暖铜点缀 + 苔绿健康态',
    shellBg: '#EAE2D3',
    canvasBg: '#FBF8F2',
    accentBg: '#B45309',
    barBg: '#E5DBC8',
  },
];

const START_PAGE_OPTIONS: Array<{ value: StartPageChoice; label: string }> = [
  { value: 'windows', label: '浏览器窗口（默认）' },
  { value: 'control-hub', label: '群控与监控墙' },
  { value: 'workbench', label: '个人工作台（模块化桌面）' },
  { value: 'projects', label: '项目管理' },
  { value: 'proxies', label: '代理 IP' },
  { value: 'accounts', label: '平台账号' },
  { value: 'extensions', label: '扩展库' },
  { value: 'phone-sync', label: '手机互联' },
  { value: 'kernels', label: '内核中心' },
  { value: 'data', label: '数据管理' },
  { value: 'api', label: 'API & AI MCP' },
];

export const SettingsPage: React.FC = () => {
  const bootstrap = useAppStore((s) => s.bootstrap);
  const reduceTransparency = useAppStore((s) => s.reduceTransparency);
  const setThemeMode = useAppStore((s) => s.setThemeMode);
  const setReduceTransparency = useAppStore((s) => s.setReduceTransparency);
  const savePreferences = useAppStore((s) => s.savePreferences);
  const setShortcutsHelpOpen = useAppStore((s) => s.setShortcutsHelpOpen);
  const refreshState = useAppStore((s) => s.refreshState);

  const [recordingId, setRecordingId] = useState<ShortcutActionId | null>(null);
  const [recorderError, setRecorderError] = useState<string>('');
  const [defaultStartPage, setDefaultStartPage] = useState<StartPageChoice>(loadDefaultStartChoice);
  const [workspaceVal, setWorkspaceVal] = useState<string>(bootstrap?.prefs.workspace ?? '');
  const [logPage, setLogPage] = useState(1);
  const [closeProfilesOnUpdate, setCloseProfilesOnUpdate] = useState(false);
  const [installingUpdate, setInstallingUpdate] = useState(false);

  const updateStatus = useSyncUpdaterStore((s) => s.updateStatus);
  const updateChecking = useSyncUpdaterStore((s) => s.updateChecking);
  const updateError = useSyncUpdaterStore((s) => s.updateError);
  const refreshUpdateStatus = useSyncUpdaterStore((s) => s.refreshUpdateStatus);
  const checkForUpdates = useSyncUpdaterStore((s) => s.checkForUpdates);
  const startUpdateDownload = useSyncUpdaterStore((s) => s.startUpdateDownload);
  const cancelUpdateDownload = useSyncUpdaterStore((s) => s.cancelUpdateDownload);
  const skipUpdateVersion = useSyncUpdaterStore((s) => s.skipUpdateVersion);

  useEffect(() => {
    void refreshUpdateStatus();
  }, [refreshUpdateStatus]);

  const prefs = bootstrap?.prefs;
  const activities = bootstrap?.activities ?? [];

  useEffect(() => {
    if (prefs?.workspace !== undefined) setWorkspaceVal(prefs.workspace);
  }, [prefs?.workspace]);

  const shortcuts = useMemo(() => resolveShortcuts(prefs?.shortcuts), [prefs?.shortcuts]);

  useEffect(() => {
    if (!recordingId) {
      delete document.body.dataset.lumaRecordingShortcut;
      return;
    }
    document.body.dataset.lumaRecordingShortcut = '1';

    const onKeyDown = (e: KeyboardEvent) => {
      e.preventDefault();
      e.stopPropagation();

      if (e.key === 'Escape' && !e.ctrlKey && !e.altKey && !e.shiftKey && !e.metaKey) {
        setRecordingId(null);
        setRecorderError('');
        return;
      }

      const result = recordShortcutFromEvent(e);
      if (result.ignore) return;
      if (result.error || !result.combo) {
        const msg = result.error || '无效的快捷键组合';
        setRecorderError(msg);
        toast.warning(msg);
        return;
      }

      const nextCombo = result.combo;
      const conflictDef = SHORTCUT_DEFINITIONS.find(
        (d) =>
          d.id !== recordingId && shortcuts[d.id].toLowerCase() === nextCombo.toLowerCase()
      );
      if (conflictDef) {
        const msg = `快捷键冲突：${nextCombo} 已被「${conflictDef.label}」占用，请改用其他组合键`;
        setRecorderError(msg);
        toast.error(msg);
        return;
      }

      const nextMap = { ...shortcuts, [recordingId]: nextCombo };
      const targetDef = SHORTCUT_DEFINITIONS.find((d) => d.id === recordingId);
      setRecordingId(null);
      setRecorderError('');
      void savePreferences({ shortcuts: nextMap }).then(() => {
        toast.success(`已将「${targetDef?.label || recordingId}」快捷键更新为 ${nextCombo}`);
      });
    };

    window.addEventListener('keydown', onKeyDown, true);
    return () => {
      window.removeEventListener('keydown', onKeyDown, true);
      delete document.body.dataset.lumaRecordingShortcut;
    };
  }, [recordingId, savePreferences, shortcuts]);

  if (!prefs) return null;

  const isDefaultShortcuts = SHORTCUT_DEFINITIONS.every(
    (d) => shortcuts[d.id].toLowerCase() === DEFAULT_SHORTCUTS[d.id].toLowerCase()
  );

  const logPageSize = 8;
  const maxLogPage = Math.max(1, Math.ceil(activities.length / logPageSize));
  const safeLogPage = Math.min(logPage, maxLogPage);
  const pagedLogs = activities.slice((safeLogPage - 1) * logPageSize, safeLogPage * logPageSize);

  const currentVersion = updateStatus?.currentVersion || bootstrap?.version || '3.2.0';
  const lastCheckedAt = updateStatus?.lastCheckedAt || prefs.lastUpdateCheckAt || 0;
  const availUpdate = updateStatus?.availableUpdate ?? null;
  const updateAvailable = Boolean(updateStatus?.updateAvailable && availUpdate);
  const dlState = updateStatus?.downloadState || 'idle';
  const dlProgress = updateStatus?.progress ?? null;
  const runningCountForUpdate =
    updateStatus?.runningProfilesCount ?? bootstrap?.running.length ?? 0;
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
    <div className="flex-1 min-h-0 overflow-y-auto px-5 py-4">
      <div className="mx-auto flex max-w-[880px] flex-col gap-3.5 pb-6">
        {/* Card 0: Edge-Style Portable In-App Software Updater */}
        <section
          data-testid="settings-updater-card"
          className="rounded-[12px] border border-hairline bg-canvas p-4 flex flex-col gap-3.5"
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

          <div className="flex items-center justify-between gap-4 border-t border-hairline pt-3">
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
                    {availUpdate.notes.split(/\r?\n/).map(line=>line.trim()).filter(line=>line&&!line.startsWith('#')).slice(0,16).map((line,i)=><li key={i}>{line.replace(/^[-*]\s+/,'').replace(/\[([^\]]+)\]\([^)]+\)/g,'$1').replace(/[\x60*]/g,'')}</li>)}
                  </ul>
                </section>
              )}
              <label className="p5-readable flex flex-wrap gap-2 items-center text-xs font-medium text-ink">
                <input type="checkbox" data-testid="install-on-exit" checked={!!updateStatus?.installOnExit}
                onChange={async e=>{const enabled=e.target.checked;try{
                  await api.installOnExit(enabled);await refreshUpdateStatus();
                  if(enabled&&!isDownloadingOrVerifying&&!isReadyToInstall)await handleDownloadUpdate()
                }catch{toast.error('无法设置退出更新，请稍后重试')}}}/>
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
                        )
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
                        onClick={() => void api.updaterOpenStagedDir()}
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
                      )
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

        <section className="rounded-[12px] border border-hairline bg-canvas p-4 flex flex-col gap-3">
          <div className="flex flex-wrap items-center justify-between gap-3">
            <div>
              <div className="text-[13px] font-medium text-ink">高内存智能自动休眠</div>
              <div className="text-[11.5px] text-ink-muted mt-0.5">
                系统内存紧张时，保存空闲窗口的全部标签页并释放内存。默认关闭。
              </div>
            </div>
            <div className="flex items-center gap-2">
              <Switch
                aria-label="高内存智能自动休眠"
                data-testid="settings-auto-hibernate-switch"
                checked={Boolean(prefs.autoHibernateEnabled)}
                onCheckedChange={(v) => {
                  void savePreferences({ autoHibernateEnabled: v });
                  toast.success(v ? '已开启智能内存自动休眠' : '已关闭智能内存自动休眠');
                }}
              />
            </div>
          </div>
          <div className="border-t border-hairline" />
          <IdleTabFreezeControls scope="settings" />
          <div className="border-t border-hairline" />
          <div className="flex flex-wrap items-center justify-between gap-3">
            <div>
              <div className="text-[13px] font-medium text-ink">浏览器性能模式</div>
              <div className="text-[11.5px] text-ink-muted mt-0.5">
                推荐模式保留 V8 JIT 与 D3D11 硬件加速，启用原生内存节省器。
              </div>
            </div>
            <div style={{ width: 186 }}>
              <Select
                aria-label="内核省内存与流畅度模式"
                data-testid="settings-perf-mode-select"
                className="w-full"
                value={prefs.browserPerformanceMode ?? 'eco'}
                onValueChange={(v) => {
                  const mode = v as 'balanced' | 'eco' | 'ultra';
                  void savePreferences({ browserPerformanceMode: mode });
                  toast.success(`已切换内核模式为：${mode === 'ultra' ? '极致低内存' : mode === 'balanced' ? '原版满血' : '省内存流畅'}`);
                }}
                options={[
                  { value: 'eco', label: '省内存流畅（推荐默认）' },
                  { value: 'ultra', label: '极致低内存（8G/16G）' },
                  { value: 'balanced', label: '原版满血（不限制）' },
                ]}
              />
            </div>
          </div>
        </section>

        {/* Card 1: Edge-Style Appearance & 3 Big Theme Swatches */}
        <section
          data-testid="settings-appearance-card"
          className="rounded-[12px] border border-hairline bg-canvas p-4 flex flex-col gap-4"
        >
          <div className="flex items-center justify-between gap-2 flex-wrap">
            <div className="flex items-center gap-2">
              <Palette className="h-4 w-4 text-accent" />
              <h2 className="m-0 text-[14.5px] font-semibold text-ink">外观主题与桌面材质</h2>
            </div>
            <Button
              size="xs"
              variant={prefs.theme === 'system' ? 'accent' : 'outline'}
              data-testid="settings-theme-system"
              onClick={() => void setThemeMode('system')}
            >
              {prefs.theme === 'system' && <Check className="h-3 w-3" />}
              <span>跟随 Windows 系统</span>
            </Button>
          </div>

          <div className="grid grid-cols-1 sm:grid-cols-3 gap-2.5">
            {BIG_THEME_CARDS.map((card) => {
              const active = prefs.theme === card.mode;
              return (
                <button
                  key={card.mode}
                  type="button"
                  data-testid={`settings-theme-card-${card.mode}`}
                  onClick={() => void setThemeMode(card.mode)}
                  className={cn(
                    'flex flex-col gap-2 rounded-[10px] border p-3 text-left transition-all cursor-pointer',
                    active
                      ? 'border-accent bg-accent-soft/55 shadow-[0_1px_4px_rgba(0,0,0,0.05)]'
                      : 'border-hairline bg-subtle/50 hover:border-strong hover:bg-hover/50'
                  )}
                >
                  {/* Mini desktop frame preview */}
                  <div
                    className="flex h-[54px] w-full overflow-hidden rounded-[7px] border border-strong/35 p-1 gap-1"
                    style={{ background: card.shellBg }}
                  >
                    <div className="w-[26%] flex flex-col gap-1 py-0.5 px-0.5">
                      <div
                        className="h-2 w-full rounded-[3px]"
                        style={{ background: card.accentBg }}
                      />
                      <div
                        className="h-1.5 w-4/5 rounded-[2px] opacity-65"
                        style={{ background: card.barBg }}
                      />
                      <div
                        className="h-1.5 w-3/5 rounded-[2px] opacity-45"
                        style={{ background: card.barBg }}
                      />
                    </div>
                    <div
                      className="flex-1 rounded-[5px] p-1.5 flex flex-col gap-1 border border-black/5"
                      style={{ background: card.canvasBg }}
                    >
                      <div className="flex items-center justify-between">
                        <div
                          className="h-1.5 w-10 rounded-full"
                          style={{ background: card.barBg }}
                        />
                        <div
                          className="h-2 w-2 rounded-full"
                          style={{ background: card.accentBg }}
                        />
                      </div>
                      <div
                        className="h-1.5 w-full rounded-full opacity-55"
                        style={{ background: card.barBg }}
                      />
                      <div
                        className="h-1.5 w-3/4 rounded-full opacity-40"
                        style={{ background: card.barBg }}
                      />
                    </div>
                  </div>
                  <div className="flex items-center justify-between gap-1">
                    <span className="text-[13px] font-semibold text-ink">{card.title}</span>
                    {active && <Badge variant="accent">当前</Badge>}
                  </div>
                  <div className="text-[11px] text-ink-muted leading-snug">{card.desc}</div>
                </button>
              );
            })}
          </div>

          <div className="divide-y divide-hairline border-t border-hairline">
            <div className="flex items-center justify-between gap-4 py-2.5">
              <div>
                <div className="text-[13px] font-medium text-ink">降低透明度（实色表面）</div>
                <div className="text-[11.5px] text-ink-muted mt-0.5">
                  关闭 Windows 11 Mica Alt 云母透明与毛玻璃，提升暗光与高对比阅读体验
                </div>
              </div>
              <Switch
                aria-label="降低透明度"
                data-testid="settings-reduce-transparency"
                checked={reduceTransparency}
                onCheckedChange={(v) => void setReduceTransparency(v)}
              />
            </div>

            <div className="flex items-center justify-between gap-4 py-2.5">
              <div>
                <div className="text-[13px] font-medium text-ink">本地工作区名称</div>
                <div className="text-[11.5px] text-ink-muted mt-0.5">
                  仅保存在本机，无云端账号强制绑定
                </div>
              </div>
              <Input
                size="sm"
                containerClassName="w-[220px]"
                className="w-[220px]"
                value={workspaceVal}
                onChange={(e) => setWorkspaceVal(e.target.value)}
                onBlur={() => {
                  const val = workspaceVal.trim();
                  if (val && val !== prefs.workspace) {
                    void savePreferences({ workspace: val });
                    toast.success('已更新工作区名称');
                  }
                }}
              />
            </div>

            <div className="flex items-center justify-between gap-4 py-2.5">
              <div>
                <div className="text-[13px] font-medium text-ink">表格紧凑模式</div>
                <div className="text-[11.5px] text-ink-muted mt-0.5">
                  适合同时管理大量窗口时提高单屏可见行数
                </div>
              </div>
              <Switch
                aria-label="表格紧凑模式"
                checked={prefs.compact}
                onCheckedChange={(v) => void savePreferences({ compact: v })}
              />
            </div>

            <div className="flex items-center justify-between gap-4 pt-2.5">
              <div>
                <div className="text-[13px] font-medium text-ink">隐藏窗口备注列</div>
                <div className="text-[11.5px] text-ink-muted mt-0.5">
                  录屏或共享屏幕时可一键隐藏敏感备注文本
                </div>
              </div>
              <Switch
                aria-label="隐藏窗口备注列"
                checked={prefs.hideNotes}
                onCheckedChange={(v) => void savePreferences({ hideNotes: v })}
              />
            </div>
          </div>
        </section>

        {/* Card 2: Startup Default Page & Close Guard */}
        <section className="rounded-[12px] border border-hairline bg-canvas p-4 flex flex-col gap-3">
          <div className="flex items-center gap-2">
            <Compass className="h-4 w-4 text-accent" />
            <h2 className="m-0 text-[14.5px] font-semibold text-ink">启动页与主窗口护栏</h2>
          </div>

          <div className="divide-y divide-hairline">
            <div className="flex flex-wrap items-center justify-between gap-3 pb-3">
              <div>
                <div className="text-[13px] font-medium text-ink">启动时默认打开页面</div>
                <div className="text-[11.5px] text-ink-muted mt-0.5">
                  自定义每次冷启动进入 lulu浏览器 后首先呈现的工作台页面
                </div>
              </div>
              <Select
                aria-label="启动时默认打开页面"
                data-testid="default-start-page-select"
                className="w-[210px]"
                value={defaultStartPage}
                onValueChange={(v) => {
                  if (!v) return;
                  const next = v as StartPageChoice;
                  setDefaultStartPage(next);
                  saveDefaultStartPage(next);
                  const label =
                    START_PAGE_OPTIONS.find((o) => o.value === next)?.label ?? next;
                  toast.success(`下次启动将默认打开「${label}」`);
                }}
                options={START_PAGE_OPTIONS}
              />
            </div>

            <div className="flex flex-wrap items-center justify-between gap-3 pt-3">
              <div>
                <div className="text-[13px] font-medium text-ink">
                  点击右上角 × 关闭主控台时
                </div>
                <div className="text-[11.5px] text-ink-muted mt-0.5">
                  保护正在运行的独立隔离浏览器窗口，防止误触主窗导致多开店铺会话中断
                </div>
              </div>
              <div data-testid="close-behavior-group">
                <SegmentedTabs
                  aria-label="关闭主窗口策略"
                  value={prefs.closeBehavior || 'ask'}
                  onValueChange={(v) => {
                    void savePreferences({ closeBehavior: v as CloseBehavior });
                    toast.success('已更新主窗口关闭行为策略');
                  }}
                  items={[
                    { value: 'ask', label: '有运行窗口时询问' },
                    { value: 'tray', label: '最小化到托盘' },
                    { value: 'exit', label: '直接退出' },
                  ]}
                />
              </div>
            </div>
          </div>
        </section>

        {/* Card 3: Default Engine & Proxy Preflight */}
        <section className="rounded-[12px] border border-hairline bg-canvas p-4 flex flex-col gap-3">
          <div className="flex items-center gap-2">
            <SlidersHorizontal className="h-4 w-4 text-accent" />
            <h2 className="m-0 text-[14.5px] font-semibold text-ink">默认内核与启动策略</h2>
          </div>

          <div className="divide-y divide-hairline">
            <div className="flex flex-wrap items-center justify-between gap-3 pb-3">
              <div>
                <div className="text-[13px] font-medium text-ink">新建窗口默认内核</div>
                <div className="text-[11.5px] text-ink-muted mt-0.5">
                  100% 真实独立外部内核进程，绝不使用 WebView2 假浏览壳
                </div>
              </div>
              <Select
                aria-label="新建窗口默认内核"
                className="w-[244px]"
                value={prefs.defaultEngine}
                onValueChange={(v) => {
                  if (v) void savePreferences({ defaultEngine: v as EngineFamily });
                }}
                options={[
                  { value: 'chromium', label: 'Fingerprint-Chromium / Chrome' },
                  { value: 'camoucat', label: 'Camoucat (Gecko C++ 高风控)' },
                  { value: 'servo', label: 'Servo (Rust 并行内核 · 实验)' },
                ]}
              />
            </div>

            <div className="flex items-center justify-between gap-4 py-3">
              <div>
                <div className="text-[13px] font-medium text-ink">
                  打开隔离窗口时自动显示环境体检首页（工作台）
                </div>
                <div className="text-[11.5px] text-ink-muted mt-0.5">
                  启动隔离浏览器时自动在首个标签页展示窗口信息、实时出口 IP 风险与本地浏览器指纹体检
                </div>
              </div>
              <Switch
                aria-label="打开隔离窗口时自动显示环境体检首页（工作台）"
                data-testid="settings-startup-dashboard-switch"
                checked={prefs.showStartupDashboard !== false}
                onCheckedChange={(v) => void savePreferences({ showStartupDashboard: v })}
              />
            </div>

            <div className="flex items-center justify-between gap-4 pt-3">
              <div>
                <div className="text-[13px] font-medium text-ink">打开窗口前先检测代理连通性</div>
                <div className="text-[11.5px] text-ink-muted mt-0.5">
                  若绑定代理不可达则提前拦截启动，防止意外暴露或登录失败
                </div>
              </div>
              <Switch
                aria-label="打开窗口前先检测代理连通性"
                checked={prefs.checkProxyBeforeOpen}
                onCheckedChange={(v) => void savePreferences({ checkProxyBeforeOpen: v })}
              />
            </div>
          </div>
        </section>

        {/* Card 4: Custom Global Shortcuts Recorder */}
        <section
          data-testid="shortcuts-settings-card"
          className="rounded-[12px] border border-hairline bg-canvas p-4 flex flex-col gap-3"
        >
          <div className="flex flex-wrap items-center justify-between gap-2">
            <div className="flex items-center gap-2">
              <Keyboard className="h-4 w-4 text-accent" />
              <h2 className="m-0 text-[14.5px] font-semibold text-ink">自定义全局快捷键</h2>
            </div>
            <div className="flex items-center gap-1.5">
              <Button size="xs" variant="outline" onClick={() => setShortcutsHelpOpen(true)}>
                <HelpCircle className="h-3 w-3" />
                <span>打开速查卡</span>
              </Button>
              <Button
                size="xs"
                variant="outline"
                data-testid="reset-shortcuts-btn"
                disabled={isDefaultShortcuts}
                onClick={() => {
                  setRecordingId(null);
                  setRecorderError('');
                  void savePreferences({ shortcuts: { ...DEFAULT_SHORTCUTS } });
                  toast.success('已恢复全部默认快捷键');
                }}
              >
                <RotateCcw className="h-3 w-3" />
                <span>恢复默认快捷键</span>
              </Button>
            </div>
          </div>

          <p className="m-0 text-[12px] text-ink-muted">
            点击任意快捷键槽位后按下新组合键即可实时录制，内置冲突校验与防单键误触保护，持久化保存跨重启生效。
          </p>

          {recorderError && (
            <div
              data-testid="shortcut-recorder-error"
              className="flex items-center justify-between gap-2 rounded-[9px] border border-warning/35 bg-warning-soft px-3 py-2 text-[12px] text-warning"
            >
              <span className="inline-flex items-center gap-1.5">
                <AlertTriangle className="h-3.5 w-3.5 shrink-0" />
                <span>{recorderError}</span>
              </span>
              <button
                type="button"
                onClick={() => setRecorderError('')}
                className="text-[11px] underline cursor-pointer"
              >
                关闭
              </button>
            </div>
          )}

          <div className="flex flex-col gap-1.5">
            {SHORTCUT_DEFINITIONS.map((def) => {
              const isRec = recordingId === def.id;
              return (
                <div
                  key={def.id}
                  className="flex items-center justify-between gap-3 rounded-[9px] bg-subtle border border-hairline px-3 py-2"
                >
                  <div className="min-w-0">
                    <div className="text-[12.5px] font-medium text-ink">{def.label}</div>
                    <div className="text-[11.5px] text-ink-muted">{def.desc}</div>
                  </div>
                  <button
                    type="button"
                    data-testid={`shortcut-slot-${def.id}`}
                    data-recording={isRec ? 'true' : 'false'}
                    onClick={() => {
                      setRecorderError('');
                      setRecordingId((cur) => (cur === def.id ? null : def.id));
                    }}
                    className={cn(
                      'shrink-0 rounded-[7px] border px-2.5 py-1 font-mono text-[11.5px] font-medium transition-colors cursor-pointer',
                      isRec
                        ? 'border-accent bg-accent-soft text-accent'
                        : 'border-strong bg-canvas text-ink hover:border-accent'
                    )}
                  >
                    {isRec ? '请按下新组合键 (Esc 取消)...' : shortcuts[def.id]}
                  </button>
                </div>
              );
            })}
          </div>
        </section>

        {/* Card 5: Activity Log History (Lightweight Semantic Table) */}
        <section className="rounded-[12px] border border-hairline bg-canvas p-4 flex flex-col gap-3">
          <div className="flex items-center justify-between gap-2">
            <h2 className="m-0 text-[14.5px] font-semibold text-ink">
              最近操作与系统日志 ({activities.length})
            </h2>
            <Button
              size="xs"
              variant="outline"
              disabled={activities.length === 0}
              onClick={async () => {
                await api.clearActivities();
                await refreshState();
                toast.success('已清空系统日志');
              }}
            >
              <Trash2 className="h-3 w-3" />
              <span>清空日志</span>
            </Button>
          </div>

          <div className="overflow-hidden rounded-[9px] border border-hairline">
            <table className="w-full border-collapse text-left text-[12px]">
              <thead className="bg-subtle border-b border-hairline text-[11.5px] text-ink-secondary">
                <tr>
                  <th className="py-2 px-3 font-semibold w-[156px]">时间</th>
                  <th className="py-2 px-3 font-semibold w-[82px]">级别</th>
                  <th className="py-2 px-3 font-semibold">事件内容</th>
                </tr>
              </thead>
              <tbody className="divide-y divide-hairline">
                {pagedLogs.length === 0 ? (
                  <tr>
                    <td colSpan={3} className="py-6 text-center text-ink-muted">
                      暂无操作日志
                    </td>
                  </tr>
                ) : (
                  pagedLogs.map((item) => (
                    <tr key={item.id} className="hover:bg-subtle/60">
                      <td className="py-2 px-3 tabular-nums text-ink-secondary whitespace-nowrap">
                        {formatTimestamp(item.at)}
                      </td>
                      <td className="py-2 px-3">
                        <Badge
                          variant={
                            item.level === 'error'
                              ? 'danger'
                              : item.level === 'warn'
                                ? 'warning'
                                : item.level === 'success'
                                  ? 'success'
                                  : 'accent'
                          }
                        >
                          {item.level}
                        </Badge>
                      </td>
                      <td className="py-2 px-3 text-ink break-words">{item.message}</td>
                    </tr>
                  ))
                )}
              </tbody>
            </table>
          </div>

          {activities.length > logPageSize && (
            <div className="flex items-center justify-end gap-1.5 text-[11.5px] text-ink-secondary tabular-nums">
              <Button
                size="icon-xs"
                variant="outline"
                aria-label="上一页日志"
                disabled={safeLogPage <= 1}
                onClick={() => setLogPage((p) => Math.max(1, p - 1))}
              >
                <ChevronLeft className="h-3.5 w-3.5" />
              </Button>
              <span className="px-1.5">
                {safeLogPage} / {maxLogPage}
              </span>
              <Button
                size="icon-xs"
                variant="outline"
                aria-label="下一页日志"
                disabled={safeLogPage >= maxLogPage}
                onClick={() => setLogPage((p) => Math.min(maxLogPage, p + 1))}
              >
                <ChevronRight className="h-3.5 w-3.5" />
              </Button>
            </div>
          )}
        </section>
      </div>
    </div>
  );
};
