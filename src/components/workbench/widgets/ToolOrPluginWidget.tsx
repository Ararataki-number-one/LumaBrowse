import React, { useMemo, useState } from 'react';
import { Blocks, Cloud, ExternalLink, Film, Globe, Sparkles, Terminal, Wrench } from 'lucide-react';
import { api } from '../../../api/client';
import { useAppStore } from '../../../store/useAppStore';
import { useWorkbenchStore } from '../../../store/useWorkbenchStore';
import { formatProfileCode } from '../../../theme/tokens';
import type { CanvasWidgetItem } from '../../../types/workbenchCanvas';
import { Button, toast } from '../../ui';

function renderToolIcon(name: string | undefined) {
  switch (name) {
    case 'globe':
      return <Globe className="h-4 w-4" />;
    case 'wrench':
      return <Wrench className="h-4 w-4" />;
    case 'terminal':
      return <Terminal className="h-4 w-4" />;
    case 'blocks':
      return <Blocks className="h-4 w-4" />;
    case 'video':
      return <Film className="h-4 w-4" />;
    case 'cloud':
      return <Cloud className="h-4 w-4" />;
    default:
      return <Sparkles className="h-4 w-4" />;
  }
}

export const ToolOrPluginWidget: React.FC<{ widget: CanvasWidgetItem }> = ({ widget }) => {
  const overview = useWorkbenchStore((s) => s.overview);
  const profiles = useAppStore((s) => s.bootstrap?.profiles ?? []);
  const [opening, setOpening] = useState(false);

  const plugin = useMemo(
    () => (widget.pluginId ? overview?.plugins.find((p) => p.id === widget.pluginId) : undefined),
    [overview?.plugins, widget.pluginId]
  );

  const url = plugin?.entryUrl || widget.toolUrl || '';
  const desc = plugin?.description || widget.toolDesc || '模块化效率卡片，支持隔离窗口直开';
  const targetProfileId = plugin?.defaultProfileId ?? widget.profileId ?? 0;
  const boundProfile = profiles.find((p) => p.id === targetProfileId && !p.archived && !p.trashed);
  const unavailable = Boolean((widget.pluginId && !plugin?.enabled) || (targetProfileId && !boundProfile));

  const handleOpen = async () => {
    if (unavailable) return;
    if (!url) {
      toast.info('该本地插件未声明外部网页入口');
      return;
    }
    setOpening(true);
    try {
      await api.openWorkbenchPluginUrl(url, targetProfileId);
      toast.success(`已在隔离环境中打开「${widget.title}」`);
    } catch (e) {
      toast.error(String(e));
    } finally {
      setOpening(false);
    }
  };

  return (
    <div className="flex flex-1 min-h-0 flex-col justify-between gap-2">
      <div className="flex flex-col gap-1.5">
        <div className="flex items-center gap-2">
          <span className="inline-flex h-8 w-8 shrink-0 items-center justify-center rounded-[8px] bg-accent-soft text-accent border border-accent/20">
            {renderToolIcon(plugin?.icon || widget.toolIcon)}
          </span>
          <div className="min-w-0 flex-1">
            <div className="truncate text-[12px] font-medium text-ink">
              {plugin ? `v${plugin.version}` : '自定义卡片'}
            </div>
            <div className="truncate text-[11px] text-ink-muted">
              {boundProfile
                ? `${formatProfileCode(boundProfile.id)} · ${boundProfile.config.name}`
                : '默认活动隔离窗'}
            </div>
          </div>
        </div>
        <p className="m-0 text-[11.5px] text-ink-secondary line-clamp-2 leading-snug">{desc}</p>
      </div>

      <Button
        size="xs"
        variant="soft"
        loading={opening}
        disabled={!url || unavailable}
        onClick={() => void handleOpen()}
        className="w-full justify-center"
      >
        <ExternalLink className="h-3 w-3" />
        <span>{unavailable ? '插件或绑定窗口不可用' : url ? '在隔离窗打开' : '本地清单模块'}</span>
      </Button>
    </div>
  );
};
