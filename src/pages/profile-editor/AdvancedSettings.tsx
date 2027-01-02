import { ChevronDown, ChevronRight } from 'lucide-react';
import React from 'react';
import { Badge } from '../../components/ui';

import { type ProfileEditorPageModel } from './useProfileEditorPageModel';

const FingerprintSection = React.lazy(() => import('../FingerprintSection'));
const ExtensionsStartupSection = React.lazy(() => import('../ExtensionsStartupSection'));
const WindowPreferencesSection = React.lazy(() => import('../WindowPreferencesSection'));
const NetworkRulesSection = React.lazy(() => import('../NetworkRulesSection'));

export function AdvancedSettings({ model }: { model: ProfileEditorPageModel }) {
  const { config, openSections, toggleSection, fp } = model;

  const section = (
    key: string,
    anchorId: string,
    title: string,
    desc: string,
    Panel: React.ComponentType<ProfileEditorPageModel>,
    badge?: React.ReactNode,
    testId?: string
  ) => {
    const open = Boolean(openSections[key]);
    const Chevron = open ? ChevronDown : ChevronRight;
    return (
      <section id={`ed-sec-${anchorId}`} className="border-t border-hairline pt-5 flex flex-col">
        <button
          type="button"
          data-testid={testId}
          onClick={() => toggleSection(key)}
          className="flex w-full items-center justify-between gap-3 rounded-[8px] px-2 py-2 -mx-2 text-left hover:bg-hover transition-colors cursor-pointer"
        >
          <div className="flex items-start gap-2 min-w-0">
            <Chevron className="mt-0.5 h-4 w-4 shrink-0 text-ink-muted" />
            <div className="min-w-0">
              <div className="text-[13.5px] font-semibold text-ink">{title}</div>
              <div className="text-[12px] text-ink-muted leading-relaxed">{desc}</div>
            </div>
          </div>
          {badge && <div className="shrink-0">{badge}</div>}
        </button>
        {open && (
          <React.Suspense
            fallback={
              <div className="py-4 text-[12px] text-ink-muted">正在载入配置模块…</div>
            }
          >
            <div className="pt-3">
              <Panel {...model} />
            </div>
          </React.Suspense>
        )}
      </section>
    );
  };

  return (
    <>
      {section(
        'fp-46',
        'fp-identity',
        '高级指纹参数（46 项底层配置）',
        `系统版本、User-Agent、时区语言、屏幕硬件、WebGL 与防追踪矩阵 · Seed ${fp.seed}`,
        FingerprintSection,
        <Badge variant={fp.enabled ? 'success' : 'default'}>{fp.enabled ? '已启用' : '原生'}</Badge>,
        'fp-advanced-collapse'
      )}
      {section(
        'ext-startup',
        'ext-startup',
        '扩展挂载与启动页',
        '为当前窗口挂载独立扩展、主页地址、默认搜索引擎与额外启动页',
        ExtensionsStartupSection,
        config.extensionIds.length > 0 ? (
          <Badge variant="accent">{config.extensionIds.length} 个扩展</Badge>
        ) : undefined
      )}
      {section(
        'prefs-window',
        'prefs-window',
        '窗口尺寸与行为偏好',
        '启动分辨率、屏幕位置、本地代理桥接、标签页恢复与省流静音',
        WindowPreferencesSection
      )}
      {section(
        'network-rules',
        'network-rules',
        '窗口级网络规则引擎',
        '独立 Hosts 映射、域名拦截、HTTP Mock 响应与实时抓包日志',
        NetworkRulesSection,
        <Badge variant={config.networkRules?.enabled ? 'accent' : 'default'}>
          {config.networkRules?.enabled ? '已启用' : '未开启'}
        </Badge>,
        'network-rules-collapse'
      )}
    </>
  );
}
