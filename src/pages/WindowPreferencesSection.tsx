import type { ProfileConfig } from '../api/types';

import { Input, Select, Switch } from '../components/ui';
import type { ProfileEditorPageModel } from './profile-editor/useProfileEditorPageModel';

type Props = Pick<ProfileEditorPageModel, 'config' | 'setConfig'>;
export default function WindowPreferencesSection({ config, setConfig }: Props) {
  return (
    <div className="flex flex-col gap-4 pt-1">
      <div className="grid grid-cols-1 sm:grid-cols-3 gap-3">
        <div className="flex flex-col gap-1">
          <span className="text-[12px] font-medium text-ink-secondary">窗口宽度</span>
          <Input
            size="sm"
            type="number"
            min={640}
            max={3840}
            value={String(config.width)}
            onChange={(e) => setConfig((prev) => ({ ...prev, width: Number(e.target.value) || 1280 }))}
          />
        </div>
        <div className="flex flex-col gap-1">
          <span className="text-[12px] font-medium text-ink-secondary">窗口高度</span>
          <Input
            size="sm"
            type="number"
            min={480}
            max={2160}
            value={String(config.height)}
            onChange={(e) => setConfig((prev) => ({ ...prev, height: Number(e.target.value) || 840 }))}
          />
        </div>
        <div className="flex flex-col gap-1">
          <span className="text-[12px] font-medium text-ink-secondary">启动位置</span>
          <Select
            size="sm"
            className="w-full"
            value={config.placement}
            onValueChange={(v) => {
              if (v) {
                setConfig((prev) => ({
                  ...prev,
                  placement: v as ProfileConfig['placement'],
                }));
              }
            }}
            options={[
              { value: 'default', label: '默认位置' },
              { value: 'center', label: '屏幕居中' },
              { value: 'maximized', label: '启动最大化' },
              { value: 'left', label: '左侧半屏' },
              { value: 'right', label: '右侧半屏' },
            ]}
          />
        </div>
      </div>
      <div className="rounded-[10px] bg-subtle/60 px-3.5 py-3 grid grid-cols-1 sm:grid-cols-2 gap-3">
        <label className="inline-flex items-center gap-2 text-[12px] text-ink cursor-pointer">
          <Switch
            size="sm"
            checked={config.bridgeAlways}
            onCheckedChange={(v) => setConfig((prev) => ({ ...prev, bridgeAlways: v }))}
          />
          <span>始终启用本地代理桥接（支持热切代理）</span>
        </label>
        <label className="inline-flex items-center gap-2 text-[12px] text-ink cursor-pointer">
          <Switch
            size="sm"
            checked={config.restore}
            onCheckedChange={(v) => setConfig((prev) => ({ ...prev, restore: v }))}
          />
          <span>启动恢复上次标签页</span>
        </label>
        <label className="inline-flex items-center gap-2 text-[12px] text-ink cursor-pointer">
          <Switch
            size="sm"
            checked={config.mute}
            onCheckedChange={(v) => setConfig((prev) => ({ ...prev, mute: v }))}
          />
          <span>窗口静音</span>
        </label>
        <label className="inline-flex items-center gap-2 text-[12px] text-ink cursor-pointer">
          <Switch
            size="sm"
            checked={config.blockImages}
            onCheckedChange={(v) => setConfig((prev) => ({ ...prev, blockImages: v }))}
          />
          <span>省流模式（屏蔽图片）</span>
        </label>
      </div>
    </div>
  );
}
