import { guardAction } from '../../runtime/actions';
import { Smartphone } from 'lucide-react';
import { api } from '../../api/client';

import { Button, toast } from '../../components/ui';

import { type WindowsPageModel } from './useWindowsPageModel';

export function Notices({ model }: { model: WindowsPageModel }) {
  const {
    bootstrap,
    refreshState,
    statusTab,
    handlePullFromPhoneAndOpen,
    handleDismissHandoff,
    handoffPendingProfiles,
  } = model;
  return (
    <>
      {/* Crash Recovery Banner */}
      {bootstrap?.recovery && bootstrap.recovery.windows.length > 0 && (
        <div
          data-testid="recovery-banner"
          className="flex flex-wrap items-center justify-between gap-2 rounded-[10px] border border-accent/30 bg-accent-soft/60 px-3.5 py-2 text-[12.5px] shrink-0"
        >
          <div className="min-w-0">
            <span className="font-semibold text-ink">
              检测到上次异常退出 · {bootstrap.recovery.windows.length} 个窗口待恢复：
            </span>
            <span className="text-ink-secondary ml-1">
              {bootstrap.recovery.windows
                .map((w) => `${w.name}${w.tabs.length > 0 ? ` (${w.tabs.length} 标签)` : ''}`)
                .join('、')}
            </span>
          </div>
          <div className="flex items-center gap-1.5 shrink-0">
            <Button
              size="xs"
              variant="primary"
              data-testid="recovery-restore-btn"
              onClick={guardAction(async () => {
                const ids = await api.restoreRecoverySession();
                await refreshState();
                if (ids.length < bootstrap.recovery!.windows.length)
                  toast.warning(`已恢复 ${ids.length} 个窗口，未完成的记录已保留`);
                else toast.success(`已恢复 ${ids.length} 个窗口会话及标签页`);
              })}
            >
              一键恢复会话
            </Button>
            <Button
              size="xs"
              variant="outline"
              data-testid="recovery-dismiss-btn"
              onClick={guardAction(async () => {
                await api.dismissRecovery();
                await refreshState();
                toast.info('已清理上次恢复快照');
              })}
            >
              忽略
            </Button>
          </div>
        </div>
      )}

      {/* Anti-Collision Phone Handoff Pull Banner (non-blocking amber alert) */}
      {handoffPendingProfiles.length > 0 && statusTab !== 'trash' && (
        <div
          data-testid="phone-handoff-banner"
          className="flex flex-wrap items-center justify-between gap-2 rounded-[10px] border border-warning/35 bg-warning-soft/75 px-3.5 py-2 text-[12.5px] shrink-0"
        >
          <div className="flex items-center gap-2 min-w-0">
            <Smartphone className="h-4 w-4 text-warning shrink-0" />
            <div className="min-w-0">
              <span className="font-semibold text-ink">
                「{handoffPendingProfiles[0].config.name}」
                {handoffPendingProfiles.length > 1 ? `等 ${handoffPendingProfiles.length} 个环境` : ''}
              </span>
              <span className="text-ink-secondary">
                刚在手机端使用，建议先拉取最新 Cookie 与标签后再打开，避免同 Cookie 撞号
              </span>
            </div>
          </div>
          <div className="flex items-center gap-1.5 shrink-0">
            <Button
              size="xs"
              variant="soft"
              data-testid="handoff-pull-open-btn"
              onClick={() => void handlePullFromPhoneAndOpen(handoffPendingProfiles[0])}
            >
              立即拉取并打开
            </Button>
            <Button
              size="xs"
              variant="outline"
              data-testid="handoff-dismiss-btn"
              onClick={() => void handleDismissHandoff(handoffPendingProfiles[0])}
            >
              忽略提醒
            </Button>
          </div>
        </div>
      )}
    </>
  );
}
