import { useState } from 'react';
import { Compass } from 'lucide-react';
import type { CloseBehavior } from '../../api/types';
import { SegmentedTabs, Select, toast } from '../../components/ui';
import { loadDefaultStartChoice, saveDefaultStartPage, type StartPageChoice } from '../../store/useAppStore';
import type { SettingsSectionProps } from './types';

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

export function StartupCard({ prefs, savePreferences }: SettingsSectionProps) {
  const [defaultStartPage, setDefaultStartPage] = useState<StartPageChoice>(loadDefaultStartChoice);

  return (
    <section className="rounded-[12px] border border-hairline bg-canvas px-4 py-3 flex flex-col gap-2.5">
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
  );
}
