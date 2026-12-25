import React, { useState } from 'react';
import { Minimize2, Power, ShieldAlert } from 'lucide-react';
import { api } from '../api/client';
import { useAppStore } from '../store/useAppStore';
import { formatProfileCode } from '../theme/tokens';
import { Badge, Button, Checkbox, Dialog, toast } from './ui';

export const CloseGuardModal: React.FC = () => {
  const bootstrap = useAppStore((s) => s.bootstrap);
  const closeGuardOpen = useAppStore((s) => s.closeGuardOpen);
  const setCloseGuardOpen = useAppStore((s) => s.setCloseGuardOpen);
  const savePreferences = useAppStore((s) => s.savePreferences);
  const [remember, setRemember] = useState(false);
  const [busy, setBusy] = useState<'tray' | 'exit' | null>(null);

  const running = bootstrap?.running ?? [];
  const profileMap = new Map((bootstrap?.profiles ?? []).map((p) => [p.id, p]));
  const runningNames = running.slice(0, 4).map((r) => {
    const p = profileMap.get(r.profileId);
    return p ? `${formatProfileCode(p.id)} · ${p.config.name}` : `窗口 #${r.profileId}`;
  });

  const handleClose = () => {
    setCloseGuardOpen(false);
    setRemember(false);
  };

  const handleMinimizeToTray = async () => {
    setBusy('tray');
    try {
      if (remember) {
        await savePreferences({ closeBehavior: 'tray' });
      }
      await api.windowHideToTray();
      handleClose();
      toast.info('主控台已收起至系统托盘，隔离浏览器窗口继续运行');
    } catch (e) {
      toast.error(String(e));
    } finally {
      setBusy(null);
    }
  };

  const handleExitAll = async () => {
    setBusy('exit');
    try {
      if (remember) {
        await savePreferences({ closeBehavior: 'exit' });
      }
      handleClose();
      await api.windowClose();
    } catch (e) {
      toast.error(String(e));
      setBusy(null);
    }
  };

  return (
    <Dialog
      open={closeGuardOpen}
      onOpenChange={(open) => {
        if (!open) handleClose();
      }}
      width={480}
      data-testid="close-guard-modal"
      title={
        <span className="inline-flex items-center gap-2">
          <ShieldAlert className="h-4 w-4 text-warning" />
          <span>当前仍有 {running.length} 个隔离窗口正在运行</span>
        </span>
      }
    >
      <div className="flex flex-col gap-3.5">
        <div className="text-[13px] leading-relaxed text-ink-secondary">
          直接退出主控台将安全终止所有正在运行的独立 Chromium / Camoucat 隔离窗口与本地代理桥接。请选择本次关闭方式：
        </div>

        {runningNames.length > 0 && (
          <div className="flex flex-wrap gap-1.5 rounded-[9px] bg-subtle border border-hairline p-2.5">
            {runningNames.map((name) => (
              <Badge key={name} variant="success">
                {name}
              </Badge>
            ))}
            {running.length > 4 && <Badge>等共 {running.length} 个窗口</Badge>}
          </div>
        )}

        <label className="inline-flex items-center gap-2 cursor-pointer select-none">
          <Checkbox
            data-testid="close-guard-remember"
            checked={remember}
            onCheckedChange={setRemember}
          />
          <span className="text-[12.5px] text-ink-secondary">
            记住我的选择（可在「软件设置」随时更改关闭策略）
          </span>
        </label>

        <div className="flex flex-col gap-2 pt-1">
          <Button
            variant="primary"
            size="lg"
            className="w-full"
            loading={busy === 'tray'}
            data-testid="close-guard-tray-btn"
            onClick={() => void handleMinimizeToTray()}
          >
            <Minimize2 className="h-3.5 w-3.5" />
            <span>最小化到系统托盘继续运行（推荐）</span>
          </Button>
          <div className="flex items-center justify-between gap-2">
            <Button
              variant="danger-outline"
              size="md"
              loading={busy === 'exit'}
              data-testid="close-guard-exit-btn"
              onClick={() => void handleExitAll()}
            >
              <Power className="h-3.5 w-3.5" />
              <span>安全关闭全部窗口并退出</span>
            </Button>
            <Button
              variant="outline"
              size="md"
              data-testid="close-guard-cancel-btn"
              onClick={handleClose}
            >
              取消
            </Button>
          </div>
        </div>
      </div>
    </Dialog>
  );
};
