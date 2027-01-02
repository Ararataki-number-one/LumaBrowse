import { Gauge } from 'lucide-react';
import { IdleTabFreezeControls } from '../../components/IdleTabFreezeControls';
import { Select, Separator, Switch, toast } from '../../components/ui';
import type { SettingsSectionProps } from './types';

export function PerformanceCard({ prefs, savePreferences }: SettingsSectionProps) {
  return (
    <section className="flex flex-col gap-3">
      <div className="flex items-center gap-2">
        <Gauge className="h-4 w-4 text-accent" />
        <h2 className="m-0 text-[14.5px] font-semibold text-ink">性能与内存控制</h2>
      </div>
      <div className="flex flex-col">
        <div className="flex flex-wrap items-center justify-between gap-3 py-2.5">
          <div>
            <div className="text-[13px] font-medium text-ink">高内存智能自动休眠</div>
            <div className="text-[11.5px] text-ink-muted mt-0.5 leading-relaxed">
              系统内存紧张时，保存空闲窗口的全部标签页并释放内存。默认关闭。
            </div>
          </div>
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
        <Separator />
        <div className="py-3">
          <IdleTabFreezeControls scope="settings" />
        </div>
        <Separator />
        <div className="flex flex-wrap items-center justify-between gap-3 py-3">
          <div>
            <div className="text-[13px] font-medium text-ink">浏览器性能模式</div>
            <div className="text-[11.5px] text-ink-muted mt-0.5 leading-relaxed">
              推荐模式保留 V8 JIT 与 D3D11 硬件加速，启用原生内存节省器。
            </div>
          </div>
          <div style={{ width: 196 }}>
            <Select
              aria-label="内核省内存与流畅度模式"
              data-testid="settings-perf-mode-select"
              className="w-full"
              value={prefs.browserPerformanceMode ?? 'eco'}
              onValueChange={(v) => {
                const mode = v as 'balanced' | 'eco' | 'ultra';
                void savePreferences({ browserPerformanceMode: mode });
                toast.success(
                  `已切换内核模式为：${mode === 'ultra' ? '极致低内存' : mode === 'balanced' ? '原版满血' : '省内存流畅'}`
                );
              }}
              options={[
                { value: 'eco', label: '省内存流畅（推荐默认）' },
                { value: 'ultra', label: '极致低内存（8G/16G）' },
                { value: 'balanced', label: '原版满血（不限制）' },
              ]}
            />
          </div>
        </div>
      </div>
    </section>
  );
}
