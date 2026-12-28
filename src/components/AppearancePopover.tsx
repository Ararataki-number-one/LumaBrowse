import React from 'react';
import { Check } from 'lucide-react';
import type { ThemeMode } from '../api/types';
import { cn } from '../lib/cn';
import { Separator, Switch } from './ui';

const THEME_SWATCHES: Array<{
  mode: ThemeMode;
  label: string;
  desc: string;
  shellBg: string;
  canvasBg: string;
  accentBg: string;
}> = [
  {
    mode: 'light',
    label: '纯净浅色',
    desc: '云母浅灰 + 纯白画布',
    shellBg: '#ECEFF3',
    canvasBg: '#FFFFFF',
    accentBg: '#2563EB',
  },
  {
    mode: 'dark',
    label: '曜石深色',
    desc: '深邃曜石 + 折射高光',
    shellBg: '#090B10',
    canvasBg: '#121620',
    accentBg: '#60A5FA',
  },
  {
    mode: 'warm',
    label: '暖砂纸感',
    desc: '温润米瓷 + 暖铜点缀',
    shellBg: '#EAE2D3',
    canvasBg: '#FBF8F2',
    accentBg: '#B45309',
  },
  {
    mode: 'system',
    label: '跟随系统',
    desc: '自动匹配 Windows 明暗',
    shellBg: 'linear-gradient(135deg, #ECEFF3 50%, #090B10 50%)',
    canvasBg: 'linear-gradient(135deg, #FFFFFF 50%, #121620 50%)',
    accentBg: '#64748B',
  },
];

interface AppearancePopoverProps {
  themePref: ThemeMode;
  reduceTransparency: boolean;
  onSelectTheme: (mode: ThemeMode) => void;
  onToggleReduceTransparency: (reduce: boolean) => void;
}

export const AppearancePopover: React.FC<AppearancePopoverProps> = ({
  themePref,
  reduceTransparency,
  onSelectTheme,
  onToggleReduceTransparency,
}) => (
  <div data-testid="appearance-popover" className="w-[264px] flex flex-col gap-3">
    <div>
      <div className="text-[12px] font-semibold text-ink">界面主题</div>
      <div className="text-[11px] text-ink-muted mt-0.5">
        基于 OKLCH 感知色域与 Win11 Mica Alt 云母材质
      </div>
    </div>

    <div className="grid grid-cols-2 gap-1.5">
      {THEME_SWATCHES.map((sw) => {
        const active = themePref === sw.mode;
        return (
          <button
            key={sw.mode}
            type="button"
            data-testid={`theme-opt-${sw.mode}`}
            onClick={() => onSelectTheme(sw.mode)}
            className={cn(
              'flex flex-col gap-1.5 rounded-[9px] border p-2 text-left transition-all cursor-pointer',
              active
                ? 'border-accent bg-accent-soft/60'
                : 'border-hairline bg-subtle/60 hover:border-strong hover:bg-hover/60'
            )}
          >
            <div className="flex items-center justify-between gap-1">
              <div
                className="flex h-5 w-9 overflow-hidden rounded-[5px] border border-strong/40"
                style={{ background: sw.shellBg }}
              >
                <div className="w-2.5 h-full" />
                <div
                  className="flex-1 mt-1 rounded-tl-[3px] relative"
                  style={{ background: sw.canvasBg }}
                >
                  <span
                    className="absolute bottom-1 right-1 h-1.5 w-1.5 rounded-full"
                    style={{ background: sw.accentBg }}
                  />
                </div>
              </div>
              {active && <Check className="h-3.5 w-3.5 text-accent shrink-0" />}
            </div>
            <div>
              <div className="text-[12px] font-semibold text-ink leading-tight">{sw.label}</div>
              <div className="text-[10.5px] text-ink-muted leading-tight mt-0.5 truncate">
                {sw.desc}
              </div>
            </div>
          </button>
        );
      })}
    </div>

    <Separator />

    <div className="flex items-center justify-between gap-3">
      <div className="min-w-0">
        <div className="text-[12px] font-medium text-ink">降低透明度（实色表面）</div>
        <div className="text-[11px] text-ink-muted leading-snug mt-0.5">
          关闭 Mica Alt 透明与毛玻璃，提升低光对比度
        </div>
      </div>
      <Switch
        size="sm"
        aria-label="降低透明度"
        data-testid="toggle-reduce-transparency"
        checked={reduceTransparency}
        onCheckedChange={onToggleReduceTransparency}
      />
    </div>
  </div>
);
