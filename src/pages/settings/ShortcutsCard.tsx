import { useEffect, useMemo, useState } from 'react';
import { AlertTriangle, HelpCircle, Keyboard, RotateCcw } from 'lucide-react';
import { Button, toast } from '../../components/ui';
import { cn } from '../../lib/cn';
import { useAppStore } from '../../store/useAppStore';
import {
  DEFAULT_SHORTCUTS,
  SHORTCUT_DEFINITIONS,
  recordShortcutFromEvent,
  resolveShortcuts,
  type ShortcutActionId,
} from '../../utils/shortcuts';
import type { SettingsSectionProps } from './types';

export function ShortcutsCard({ prefs, savePreferences }: SettingsSectionProps) {
  const setShortcutsHelpOpen = useAppStore((s) => s.setShortcutsHelpOpen);
  const [recordingId, setRecordingId] = useState<ShortcutActionId | null>(null);
  const [recorderError, setRecorderError] = useState<string>('');
  const shortcuts = useMemo(() => resolveShortcuts(prefs.shortcuts), [prefs.shortcuts]);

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

  const isDefaultShortcuts = SHORTCUT_DEFINITIONS.every(
    (d) => shortcuts[d.id].toLowerCase() === DEFAULT_SHORTCUTS[d.id].toLowerCase()
  );

  return (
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
  );
}
