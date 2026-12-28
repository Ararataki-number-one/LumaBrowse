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
  return (
    <>
      {/* Collapsible Section 1: Complete 46 Fingerprint Parameters */}
      <section className="rounded-[12px] border border-hairline bg-canvas overflow-hidden">
        <button
          type="button"
          data-testid="fp-advanced-collapse"
          onClick={() => toggleSection('fp-46')}
          className="flex w-full items-center justify-between gap-2 px-4 py-3 text-left hover:bg-subtle/60 transition-colors cursor-pointer"
        >
          <span className="inline-flex items-center gap-2 text-[13.5px] font-semibold text-ink">
            {openSections['fp-46'] ? (
              <ChevronDown className="h-4 w-4 text-ink-muted" />
            ) : (
              <ChevronRight className="h-4 w-4 text-ink-muted" />
            )}
            <span>高级指纹配置（完整 46 项底层参数 · 当前 Seed {fp.seed}）</span>
          </span>
          <Badge variant={fp.enabled ? 'success' : 'default'}>{fp.enabled ? '已启用' : '原生'}</Badge>
        </button>

        {openSections['fp-46'] && (
          <React.Suspense fallback={null}>
            <FingerprintSection {...model} />
          </React.Suspense>
        )}
      </section>

      {/* Collapsible Section 2: Extensions & Startup Pages */}
      <section className="rounded-[12px] border border-hairline bg-canvas overflow-hidden">
        <button
          type="button"
          onClick={() => toggleSection('ext-startup')}
          className="flex w-full items-center justify-between gap-2 px-4 py-3 text-left hover:bg-subtle/60 transition-colors cursor-pointer"
        >
          <span className="inline-flex items-center gap-2 text-[13.5px] font-semibold text-ink">
            {openSections['ext-startup'] ? (
              <ChevronDown className="h-4 w-4 text-ink-muted" />
            ) : (
              <ChevronRight className="h-4 w-4 text-ink-muted" />
            )}
            <span>扩展挂载与启动页</span>
          </span>
          {config.extensionIds.length > 0 && (
            <Badge variant="accent">已选 {config.extensionIds.length} 个扩展</Badge>
          )}
        </button>

        {openSections['ext-startup'] && (
          <React.Suspense fallback={null}>
            <ExtensionsStartupSection {...model} />
          </React.Suspense>
        )}
      </section>

      {/* Collapsible Section 3: Window Dimensions & Prefs */}
      <section className="rounded-[12px] border border-hairline bg-canvas overflow-hidden">
        <button
          type="button"
          onClick={() => toggleSection('prefs-window')}
          className="flex w-full items-center justify-between gap-2 px-4 py-3 text-left hover:bg-subtle/60 transition-colors cursor-pointer"
        >
          <span className="inline-flex items-center gap-2 text-[13.5px] font-semibold text-ink">
            {openSections['prefs-window'] ? (
              <ChevronDown className="h-4 w-4 text-ink-muted" />
            ) : (
              <ChevronRight className="h-4 w-4 text-ink-muted" />
            )}
            <span>窗口尺寸、媒体与桥接偏好</span>
          </span>
        </button>

        {openSections['prefs-window'] && (
          <React.Suspense fallback={null}>
            <WindowPreferencesSection {...model} />
          </React.Suspense>
        )}
      </section>

      {/* Collapsible Section 4: Per-Profile ProxyBridge Network Rules Engine */}
      <section className="rounded-[12px] border border-hairline bg-canvas overflow-hidden">
        <button
          type="button"
          data-testid="network-rules-collapse"
          onClick={() => toggleSection('network-rules')}
          className="flex w-full items-center justify-between gap-2 px-4 py-3 text-left hover:bg-subtle/60 transition-colors cursor-pointer"
        >
          <span className="inline-flex items-center gap-2 text-[13.5px] font-semibold text-ink">
            {openSections['network-rules'] ? (
              <ChevronDown className="h-4 w-4 text-ink-muted" />
            ) : (
              <ChevronRight className="h-4 w-4 text-ink-muted" />
            )}
            <span>窗口级规则引擎（独立 Hosts / 域名拦截 / HTTP Mock / 实时抓包）</span>
          </span>
          <Badge variant={config.networkRules?.enabled ? 'accent' : 'default'}>
            {config.networkRules?.enabled ? '已启用' : '未开启'}
          </Badge>
        </button>

        {openSections['network-rules'] && (
          <React.Suspense fallback={null}>
            <NetworkRulesSection {...model} />
          </React.Suspense>
        )}
      </section>
    </>
  );
}
