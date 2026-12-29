import { IdleTabFreezeControls } from '../../components/IdleTabFreezeControls';
import { Select, Switch, toast } from '../../components/ui';
import type { SettingsSectionProps } from './types';

export function PerformanceCard({ prefs, savePreferences }: SettingsSectionProps) {
  return (
    <section className="rounded-[12px] border border-hairline bg-canvas px-4 py-3 flex flex-col gap-2">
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
  );
}
