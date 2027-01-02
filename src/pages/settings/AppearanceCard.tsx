import { useEffect, useState } from 'react';
import { Check, Palette } from 'lucide-react';
import type { ThemeMode } from '../../api/types';
import { Button, Input, Separator, Switch, toast } from '../../components/ui';
import { cn } from '../../lib/cn';
import { useAppStore } from '../../store/useAppStore';
import type { SettingsSectionProps } from './types';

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

export function AppearanceCard({ prefs, savePreferences }: SettingsSectionProps) {
  const reduceTransparency = useAppStore((s) => s.reduceTransparency);
  const setThemeMode = useAppStore((s) => s.setThemeMode);
  const setReduceTransparency = useAppStore((s) => s.setReduceTransparency);
  const [workspaceVal, setWorkspaceVal] = useState<string>(prefs.workspace ?? '');

  useEffect(() => {
    if (prefs.workspace !== undefined) setWorkspaceVal(prefs.workspace);
  }, [prefs.workspace]);

  return (
    <section
      data-testid="settings-appearance-card"
      className="flex flex-col gap-3.5"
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
                'flex flex-col gap-2 rounded-[10px] border p-3 text-left transition-colors cursor-pointer',
                active
                  ? 'border-accent bg-accent-soft'
                  : 'border-transparent bg-subtle/60 hover:bg-hover'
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
                <span
                  className={cn(
                    'inline-flex h-4 w-4 shrink-0 items-center justify-center rounded-full',
                    active ? 'bg-accent text-white' : 'border border-strong bg-canvas'
                  )}
                >
                  {active && <Check className="h-2.5 w-2.5" strokeWidth={3} />}
                </span>
              </div>
              <div className="text-[11px] text-ink-muted leading-snug">{card.desc}</div>
            </button>
          );
        })}
      </div>

      <div className="flex flex-col">
        <div className="flex items-center justify-between gap-4 py-2.5">
          <div>
            <div className="text-[13px] font-medium text-ink">降低透明度（实色表面）</div>
            <div className="text-[11.5px] text-ink-muted mt-0.5 leading-relaxed">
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
        <Separator />
        <div className="flex items-center justify-between gap-4 py-3">
          <div>
            <div className="text-[13px] font-medium text-ink">本地工作区名称</div>
            <div className="text-[11.5px] text-ink-muted mt-0.5 leading-relaxed">
              仅保存在本机，无云端账号强制绑定
            </div>
          </div>
          <Input
            size="sm"
            style={{ width: 220 }}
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
        <Separator />
        <div className="flex items-center justify-between gap-4 py-3">
          <div>
            <div className="text-[13px] font-medium text-ink">表格紧凑模式</div>
            <div className="text-[11.5px] text-ink-muted mt-0.5 leading-relaxed">
              适合同时管理大量窗口时提高单屏可见行数
            </div>
          </div>
          <Switch
            aria-label="表格紧凑模式"
            checked={prefs.compact}
            onCheckedChange={(v) => void savePreferences({ compact: v })}
          />
        </div>
        <Separator />
        <div className="flex items-center justify-between gap-4 py-3">
          <div>
            <div className="text-[13px] font-medium text-ink">隐藏窗口备注列</div>
            <div className="text-[11.5px] text-ink-muted mt-0.5 leading-relaxed">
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
  );
}
