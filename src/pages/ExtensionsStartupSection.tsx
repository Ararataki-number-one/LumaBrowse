import type { ProfileConfig } from '../api/types';

import { Checkbox, Input, Select, Textarea } from '../components/ui';
import type { ProfileEditorPageModel } from './profile-editor/useProfileEditorPageModel';

type Props = Pick<ProfileEditorPageModel, 'bootstrap' | 'config' | 'setConfig'>;
export default function ExtensionsStartupSection({ bootstrap, config, setConfig }: Props) {
  return (
    <div className="border-t border-hairline p-4 flex flex-col gap-3">
      <div className="flex flex-col gap-1.5">
        <span className="text-[12px] font-medium text-ink">从扩展库挂载扩展</span>
        {(bootstrap?.extensions?.length ?? 0) === 0 ? (
          <div className="rounded-[8px] bg-subtle border border-hairline px-3 py-2 text-[12px] text-ink-muted">
            扩展库暂无扩展，可在左侧「扩展库」导入 .crx 或解压目录
          </div>
        ) : (
          <div className="flex flex-wrap gap-2 rounded-[8px] bg-subtle border border-hairline p-2.5">
            {(bootstrap?.extensions ?? []).map((ext) => {
              const checked = config.extensionIds.includes(ext.id);
              return (
                <label
                  key={ext.id}
                  className="inline-flex items-center gap-1.5 rounded-[7px] bg-canvas border border-hairline px-2 py-1 text-[12px] cursor-pointer"
                >
                  <Checkbox
                    checked={checked}
                    onCheckedChange={(v) =>
                      setConfig((prev) => ({
                        ...prev,
                        extensionIds: v
                          ? [...prev.extensionIds, ext.id]
                          : prev.extensionIds.filter((id) => id !== ext.id),
                      }))
                    }
                  />
                  <span className="text-ink">
                    {ext.name} v{ext.version}
                  </span>
                </label>
              );
            })}
          </div>
        )}
      </div>
      <div className="grid grid-cols-1 sm:grid-cols-3 gap-2.5">
        <div className="sm:col-span-2 flex flex-col gap-1">
          <span className="text-[12px] font-medium text-ink">启动主页 URL</span>
          <Input
            placeholder="留空则打开空白页，例如 https://sellercentral.amazon.com"
            value={config.home}
            onChange={(e) => setConfig((prev) => ({ ...prev, home: e.target.value }))}
          />
        </div>
        <div className="flex flex-col gap-1">
          <span className="text-[12px] font-medium text-ink">默认搜索引擎</span>
          <Select
            className="w-full"
            value={config.engine}
            onValueChange={(v) => {
              if (v) setConfig((prev) => ({ ...prev, engine: v as ProfileConfig['engine'] }));
            }}
            options={[
              { value: 'google', label: 'Google' },
              { value: 'bing', label: 'Bing' },
              { value: 'duckduckgo', label: 'DuckDuckGo' },
              { value: 'baidu', label: 'Baidu' },
              { value: 'yahoo', label: 'Yahoo' },
            ]}
          />
        </div>
      </div>
      <div className="flex flex-col gap-1">
        <span className="text-[12px] font-medium text-ink">额外启动标签页（每行一个 URL）</span>
        <Textarea
          rows={3}
          placeholder="https://browserleaks.com/ip"
          value={config.pages.join('\n')}
          onChange={(e) =>
            setConfig((prev) => ({
              ...prev,
              pages: e.target.value
                .split('\n')
                .map((s) => s.trim())
                .filter(Boolean),
            }))
          }
        />
      </div>
    </div>
  );
}
