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
    label: React.ReactNode,
    Panel: React.ComponentType<ProfileEditorPageModel>,
    badge?: React.ReactNode,
    testId?: string
  ) => {
    const Chevron = openSections[key] ? ChevronDown : ChevronRight;
    return (
      <section className="rounded-[12px] border border-hairline bg-canvas overflow-hidden">
        <button
          type="button"
          data-testid={testId}
          onClick={() => toggleSection(key)}
          className="flex w-full items-center justify-between gap-2 px-4 py-3 text-left hover:bg-subtle/60 transition-colors cursor-pointer"
        >
          <span className="inline-flex items-center gap-2 text-[13.5px] font-semibold text-ink">
            <Chevron className="h-4 w-4 text-ink-muted" />
            <span>{label}</span>
          </span>
          {badge}
        </button>
        {openSections[key] && (
          <React.Suspense fallback={null}>
            <Panel {...model} />
          </React.Suspense>
        )}
      </section>
    );
  };

  return (
    <>
      {section(
        'fp-46',
        `高级指纹配置（完整 46 项底层参数 · 当前 Seed ${fp.seed}）`,
        FingerprintSection,
        <Badge variant={fp.enabled ? 'success' : 'default'}>{fp.enabled ? '已启用' : '原生'}</Badge>,
        'fp-advanced-collapse'
      )}
      {section(
        'ext-startup',
        '扩展挂载与启动页',
        ExtensionsStartupSection,
        config.extensionIds.length > 0 && <Badge variant="accent">已选 {config.extensionIds.length} 个扩展</Badge>
      )}
      {section('prefs-window', '窗口尺寸、媒体与桥接偏好', WindowPreferencesSection)}
      {section(
        'network-rules',
        '窗口级规则引擎（独立 Hosts / 域名拦截 / HTTP Mock / 实时抓包）',
        NetworkRulesSection,
        <Badge variant={config.networkRules?.enabled ? 'accent' : 'default'}>
          {config.networkRules?.enabled ? '已启用' : '未开启'}
        </Badge>,
        'network-rules-collapse'
      )}
    </>
  );
}
