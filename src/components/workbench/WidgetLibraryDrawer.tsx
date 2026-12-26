import React, { useMemo } from 'react';
import {
  Blocks,
  Check,
  Clock,
  Cloud,
  Film,
  Grid,
  HardDrive,
  LayoutGrid,
  PackagePlus,
  Plus,
  Rocket,
  Smartphone,
  Sparkles,
  StickyNote,
  Wrench,
} from 'lucide-react';
import { cn } from '../../lib/cn';
import { useWorkbenchStore } from '../../store/useWorkbenchStore';
import { useWorkbenchCanvasStore } from '../../store/useWorkbenchCanvasStore';
import {
  WIDGET_CATALOG,
  WIDGET_SIZE_META,
  type CanvasTemplateId,
  type CanvasWallpaper,
  type WidgetType,
} from '../../types/workbenchCanvas';
import { Badge, Button, Separator, Sheet, toast } from '../ui';

export interface WidgetLibraryDrawerProps {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  onOpenCustomToolModal: () => void;
  onOpenImportPluginModal: () => void;
}

const WALLPAPER_OPTIONS: Array<{ id: CanvasWallpaper; label: string; desc: string }> = [
  { id: 'paper', label: '纯净纸面', desc: '零干扰极简背景' },
  { id: 'dots', label: '极细点阵', desc: '空间坐标微点阵' },
  { id: 'grid', label: '柔雾网格', desc: '建筑感模数网格' },
];

const TEMPLATE_OPTIONS: Array<{ id: CanvasTemplateId; label: string; desc: string }> = [
  { id: 'balanced', label: '默认全能桌面', desc: '视频 + 网盘 + 队列 + 便签 + 时钟' },
  { id: 'downloader-hub', label: '极简下载工作站', desc: '视频 + 网盘 + 宽幅全队列' },
  { id: 'notes-studio', label: '自由便签与效率墙', desc: '多便签 + 时钟 + 工具砖 + 隔离快启' },
];

function renderCatalogIcon(type: WidgetType) {
  switch (type) {
    case 'video-downloader':
      return <Film className="h-4 w-4 text-accent" />;
    case 'cloud-drive':
      return <Cloud className="h-4 w-4 text-success" />;
    case 'transfer-queue':
      return <HardDrive className="h-4 w-4 text-ink-secondary" />;
    case 'ai-quota': return <Wrench className="size-4 text-accent"/>;
    case 'phone-link':
      return <Smartphone className="h-4 w-4 text-success" />;
    case 'sticky-note':
      return <StickyNote className="h-4 w-4 text-warning" />;
    case 'web-tool':
      return <Wrench className="h-4 w-4 text-accent" />;
    case 'local-plugin':
      return <PackagePlus className="h-4 w-4 text-accent" />;
    case 'profile-launcher':
      return <Rocket className="h-4 w-4 text-success" />;
    case 'clock-actions':
      return <Clock className="h-4 w-4 text-ink-secondary" />;
  }
}

export const WidgetLibraryDrawer: React.FC<WidgetLibraryDrawerProps> = ({
  open,
  onOpenChange,
  onOpenCustomToolModal,
  onOpenImportPluginModal,
}) => {
  const layout = useWorkbenchCanvasStore((s) => s.layout);
  const addWidget = useWorkbenchCanvasStore((s) => s.addWidget);
  const setBoardWallpaper = useWorkbenchCanvasStore((s) => s.setBoardWallpaper);
  const applyTemplateToActiveBoard = useWorkbenchCanvasStore((s) => s.applyTemplateToActiveBoard);
  const overview = useWorkbenchStore((s) => s.overview);

  const activeBoard = useMemo(
    () => layout.boards.find((b) => b.id === layout.activeBoardId) ?? layout.boards[0],
    [layout.activeBoardId, layout.boards]
  );

  const existingTypes = useMemo(
    () => new Set((activeBoard?.widgets ?? []).map((w) => w.type)),
    [activeBoard?.widgets]
  );

  const customPlugins = useMemo(
    () => (overview?.plugins ?? []).filter((p) => !p.builtin && p.enabled),
    [overview?.plugins]
  );

  const handleAddFromCatalog = (type: WidgetType) => {
    if (type === 'web-tool') {
      onOpenChange(false);
      onOpenCustomToolModal();
      return;
    }
    if (type === 'local-plugin') {
      onOpenChange(false);
      onOpenImportPluginModal();
      return;
    }
    const meta = WIDGET_CATALOG.find((c) => c.type === type);
    if (!meta) return;
    if (!meta.allowMultiple && existingTypes.has(type)) {
      toast.info(`当前画布已包含「${meta.title}」小组件`);
      return;
    }
    addWidget({
      type,
      title: meta.title,
      size: meta.defaultSize,
      tone: meta.defaultTone,
      noteContent:
        type === 'sticky-note'
          ? '在此自由记录灵感、待办事项或网盘提取码...'
          : undefined,
    });
    toast.success(`已添加「${meta.title}」到画布「${activeBoard.name}」`);
  };

  return (
    <Sheet
      open={open}
      onOpenChange={onOpenChange}
      width={500}
      data-testid="wb-widget-library-drawer"
      title={
        <span className="inline-flex items-center gap-2">
          <Blocks className="h-4 w-4 text-accent" />
          <span>小组件与模块化桌面库</span>
        </span>
      }
      subtitle={`一切皆可模块化 — 当前画布「${activeBoard?.name ?? '主桌面'}」共 ${activeBoard?.widgets.length ?? 0} 个组件`}
      bodyClassName="px-4 py-3"
    >
      <div className="flex flex-col gap-3.5">
        {/* Section 1: Modular Widget Catalog */}
        <section className="flex flex-col gap-2">
          <div className="flex items-center justify-between">
            <span className="text-[12px] font-semibold text-ink">添加桌面小组件</span>
            <span className="text-[11px] text-ink-muted">支持 S / M / L / XL 自由缩放与拖拽排序</span>
          </div>

          <div className="grid grid-cols-1 gap-1.5">
            {WIDGET_CATALOG.map((entry) => {
              const alreadyAdded = !entry.allowMultiple && existingTypes.has(entry.type);
              const sizeMeta = WIDGET_SIZE_META[entry.defaultSize];
              return (
                <div
                  key={entry.type}
                  data-testid={`widget-catalog-${entry.type}`}
                  className={cn(
                    'flex items-center justify-between gap-2.5 rounded-[10px] border border-hairline bg-subtle/50 px-2.5 py-2',
                    'hover:border-strong hover:bg-subtle transition-colors'
                  )}
                >
                  <div className="flex items-center gap-2.5 min-w-0 flex-1">
                    <span className="inline-flex h-7 w-7 shrink-0 items-center justify-center rounded-[7px] bg-canvas border border-hairline">
                      {renderCatalogIcon(entry.type)}
                    </span>
                    <div className="min-w-0 flex-1">
                      <div className="flex items-center gap-1.5 flex-wrap">
                        <span className="text-[12.5px] font-semibold text-ink">{entry.title}</span>
                        <Badge variant="default">{sizeMeta.gridHint}</Badge>
                        <Badge variant="accent">{entry.badge}</Badge>
                      </div>
                      <p className="m-0 mt-0.5 text-[11px] text-ink-muted leading-snug truncate">
                        {entry.subtitle}
                      </p>
                    </div>
                  </div>
                  <Button
                    size="xs"
                    variant={alreadyAdded ? 'secondary' : 'outline'}
                    disabled={alreadyAdded}
                    data-testid={`add-widget-btn-${entry.type}`}
                    onClick={() => handleAddFromCatalog(entry.type)}
                  >
                    {alreadyAdded ? (
                      <>
                        <Check className="h-3 w-3 text-success" />
                        <span>已添加</span>
                      </>
                    ) : (
                      <>
                        <Plus className="h-3 w-3" />
                        <span>添加</span>
                      </>
                    )}
                  </Button>
                </div>
              );
            })}
          </div>
        </section>

        {/* Installed Custom Tools & Local Plugins quick-place */}
        {customPlugins.length > 0 && (
          <>
            <Separator />
            <section className="flex flex-col gap-2">
              <div className="text-[12px] font-semibold text-ink">
                已安装的自定义卡片 / 本地插件 ({customPlugins.length})
              </div>
              <div className="grid grid-cols-1 gap-1.5">
                {customPlugins.map((p) => (
                  <div
                    key={p.id}
                    className="flex items-center justify-between gap-2 rounded-[9px] border border-hairline bg-canvas px-3 py-2"
                  >
                    <div className="min-w-0 flex-1">
                      <div className="flex items-center gap-1.5">
                        <Sparkles className="h-3.5 w-3.5 text-accent shrink-0" />
                        <span className="truncate text-[12.5px] font-medium text-ink">
                          {p.name}
                        </span>
                        <Badge variant="default">v{p.version}</Badge>
                      </div>
                      <div className="truncate text-[11px] text-ink-muted mt-0.5">
                        {p.description || p.entryUrl || p.id}
                      </div>
                    </div>
                    <Button
                      size="xs"
                      variant="soft"
                      onClick={() => {
                        addWidget({
                          type: p.kind === 'local_manifest' ? 'local-plugin' : 'web-tool',
                          title: p.name,
                          size: 'S',
                          tone: p.kind === 'local_manifest' ? 'cobalt' : 'violet',
                          pluginId: p.id,
                          toolUrl: p.entryUrl,
                          toolIcon: p.icon,
                          toolDesc: p.description,
                          profileId: p.defaultProfileId,
                        });
                        toast.success(`已放置「${p.name}」到当前画布`);
                      }}
                    >
                      <Plus className="h-3 w-3" />
                      <span>放上桌面</span>
                    </Button>
                  </div>
                ))}
              </div>
            </section>
          </>
        )}

        <Separator />

        {/* Section 2: Canvas Surface Wallpaper */}
        <section className="flex flex-col gap-2">
          <div className="flex items-center gap-1.5 text-[12px] font-semibold text-ink">
            <Grid className="h-3.5 w-3.5 text-accent" />
            <span>画布桌面背景质感</span>
          </div>
          <div className="grid grid-cols-3 gap-2">
            {WALLPAPER_OPTIONS.map((wp) => {
              const active = activeBoard?.wallpaper === wp.id;
              return (
                <button
                  key={wp.id}
                  type="button"
                  data-testid={`wallpaper-opt-${wp.id}`}
                  onClick={() => {
                    if (activeBoard) setBoardWallpaper(activeBoard.id, wp.id);
                  }}
                  className={cn(
                    'flex flex-col gap-1 rounded-[9px] border p-2.5 text-left transition-colors cursor-pointer',
                    active
                      ? 'border-accent bg-accent-soft/65 text-ink'
                      : 'border-hairline bg-subtle/50 text-ink-secondary hover:border-strong hover:bg-subtle'
                  )}
                >
                  <span className="text-[12px] font-semibold text-ink">{wp.label}</span>
                  <span className="text-[10.5px] text-ink-muted">{wp.desc}</span>
                </button>
              );
            })}
          </div>
        </section>

        <Separator />

        {/* Section 3: One-click Layout Presets */}
        <section className="flex flex-col gap-2">
          <div className="flex items-center gap-1.5 text-[12px] font-semibold text-ink">
            <LayoutGrid className="h-3.5 w-3.5 text-accent" />
            <span>一键切换画布预设模板</span>
          </div>
          <div className="flex flex-col gap-1.5">
            {TEMPLATE_OPTIONS.map((tpl) => (
              <div
                key={tpl.id}
                className="flex items-center justify-between gap-3 rounded-[9px] border border-hairline bg-subtle/45 px-3 py-2"
              >
                <div className="min-w-0">
                  <div className="text-[12.5px] font-medium text-ink">{tpl.label}</div>
                  <div className="text-[11px] text-ink-muted">{tpl.desc}</div>
                </div>
                <Button
                  size="xs"
                  variant="outline"
                  data-testid={`apply-template-${tpl.id}`}
                  onClick={() => {
                    applyTemplateToActiveBoard(tpl.id);
                    toast.success(`已应用预设「${tpl.label}」`);
                  }}
                >
                  套用
                </Button>
              </div>
            ))}
          </div>
        </section>
      </div>
    </Sheet>
  );
};
