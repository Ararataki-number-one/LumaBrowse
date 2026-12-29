import { SlidersHorizontal } from 'lucide-react';
import type { EngineFamily } from '../../api/types';
import { Select, Switch } from '../../components/ui';
import type { SettingsSectionProps } from './types';

export function DefaultEngineCard({ prefs, savePreferences }: SettingsSectionProps) {
  return (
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
  );
}
