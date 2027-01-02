import React from 'react';
import { Keyboard, Settings } from 'lucide-react';
import { useAppStore } from '../store/useAppStore';
import { SHORTCUT_DEFINITIONS, resolveShortcuts } from '../utils/shortcuts';
import { Button, Dialog, Separator } from './ui';

const TABLE_KEYBOARD_TIPS = [
  { keys: '↑ / ↓', label: '在窗口行间移动键盘焦点高亮框' },
  { keys: 'Space', label: '勾选 / 取消勾选当前焦点窗口（批量选择）' },
  { keys: 'Enter', label: '打开或前置聚焦当前焦点窗口' },
  { keys: 'E', label: '进入当前焦点窗口的完整 46 项指纹编辑页' },
  { keys: 'Delete', label: '将当前焦点窗口移入回收站（弹窗二次确认）' },
  { keys: 'Esc', label: '清除键盘行焦点或关闭当前弹出层' },
];

export const ShortcutsHelpModal: React.FC = () => {
  const bootstrap = useAppStore((s) => s.bootstrap);
  const shortcutsHelpOpen = useAppStore((s) => s.shortcutsHelpOpen);
  const setShortcutsHelpOpen = useAppStore((s) => s.setShortcutsHelpOpen);
  const setPage = useAppStore((s) => s.setPage);
  const shortcuts = resolveShortcuts(bootstrap?.prefs.shortcuts);

  return (
    <Dialog
      open={shortcutsHelpOpen}
      onOpenChange={setShortcutsHelpOpen}
      width={600}
      data-testid="shortcuts-help-modal"
      title={
        <span className="inline-flex items-center gap-2">
          <Keyboard className="h-4 w-4 text-accent" />
          <span>键盘快捷键与表格全键盘操控速查卡</span>
        </span>
      }
      footer={
        <div className="flex w-full items-center justify-between">
          <Button
            variant="outline"
            size="sm"
            onClick={() => {
              setShortcutsHelpOpen(false);
              setPage('settings');
            }}
          >
            <Settings className="h-3.5 w-3.5" />
            <span>自定义全局快捷键</span>
          </Button>
          <Button variant="primary" size="md" onClick={() => setShortcutsHelpOpen(false)}>
            知道了
          </Button>
        </div>
      }
    >
      <div className="flex flex-col gap-3.5">
        <div>
          <div className="mb-2 text-[11.5px] font-semibold text-ink-muted">
            全局工作台快捷键（支持在「软件设置」自由录制自定义）
          </div>
          <div className="rounded-[10px] bg-subtle/60 px-3.5 py-1 flex flex-col">
            {SHORTCUT_DEFINITIONS.map((def, idx) => (
              <div key={def.id}>
                {idx > 0 && <Separator />}
                <div className="flex items-center justify-between gap-3 py-2.5">
                  <div className="min-w-0">
                    <div className="text-[12.5px] font-medium text-ink">{def.label}</div>
                    <div className="text-[11.5px] text-ink-muted">{def.desc}</div>
                  </div>
                  <kbd
                    data-testid={`help-shortcut-${def.id}`}
                    className="tabular-nums shrink-0 rounded-[6px] bg-canvas border border-strong px-2 py-0.5 font-mono text-[11.5px] font-semibold text-ink"
                  >
                    {shortcuts[def.id]}
                  </kbd>
                </div>
              </div>
            ))}
          </div>
        </div>

        <Separator />

        <div>
          <div className="mb-2 text-[11.5px] font-semibold text-ink-muted">
            浏览器窗口列表 · 全键盘操控（非输入聚焦状态下生效）
          </div>
          <div className="grid grid-cols-1 sm:grid-cols-2 gap-2">
            {TABLE_KEYBOARD_TIPS.map((tip) => (
              <div
                key={tip.keys}
                className="flex items-center justify-between gap-2 rounded-[10px] bg-subtle/60 px-3 py-2"
              >
                <span className="text-[12px] text-ink-secondary">{tip.label}</span>
                <kbd className="tabular-nums shrink-0 rounded-[5px] bg-canvas border border-strong px-1.5 py-0.5 font-mono text-[11px] font-semibold text-ink">
                  {tip.keys}
                </kbd>
              </div>
            ))}
          </div>
        </div>
      </div>
    </Dialog>
  );
};
