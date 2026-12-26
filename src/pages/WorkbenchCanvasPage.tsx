import React, { useEffect, useMemo, useState } from 'react';
import {
  ArrowLeft,
  ArrowRight,
  Blocks,
  Check,
  Clock,
  Cloud,
  Film,
  GripVertical,
  HardDrive,
  Maximize2,
  PackagePlus,
  Plus,
  Rocket,
  SlidersHorizontal,
  Smartphone,
  Sparkles,
  StickyNote,
  Trash2,
  Wrench,
} from 'lucide-react';
import { cn } from '../lib/cn';
import { useAppStore } from '../store/useAppStore';
import { useWorkbenchStore } from '../store/useWorkbenchStore';
import { useWorkbenchCanvasStore } from '../store/useWorkbenchCanvasStore';
import {
  WIDGET_SIZE_META,
  type CanvasWallpaper,
  type CanvasWidgetItem,
  type WidgetSize,
  type WidgetTone,
  type WidgetType,
} from '../types/workbenchCanvas';
import { BentoWidgetBody } from '../components/workbench/BentoWidgets';
import { CustomPluginModal } from '../components/workbench/CustomPluginModal';
import { ImportPluginModal } from '../components/workbench/ImportPluginModal';
import { WidgetLibraryDrawer } from '../components/workbench/WidgetLibraryDrawer';
import { Badge, Button, Tooltip, toast } from '../components/ui';

const SIZES: WidgetSize[] = ['S', 'M', 'L', 'XL'];

const TONE_SWATCHES: Array<{ id: WidgetTone; label: string; dotClass: string; surfaceClass: string }> = [
  {
    id: 'neutral',
    label: '纯净',
    dotClass: 'bg-ink-muted/60',
    surfaceClass: 'bg-canvas border-hairline',
  },
  {
    id: 'cobalt',
    label: '黛蓝',
    dotClass: 'bg-accent',
    surfaceClass:
      'bg-canvas border-accent/25 shadow-[inset_0_2px_0_var(--luma-accent)]',
  },
  {
    id: 'emerald',
    label: '松绿',
    dotClass: 'bg-success',
    surfaceClass:
      'bg-canvas border-success/25 shadow-[inset_0_2px_0_var(--luma-success)]',
  },
  {
    id: 'amber',
    label: '暖珀',
    dotClass: 'bg-warning',
    surfaceClass:
      'bg-warning-soft/35 border-warning/25 shadow-[inset_0_2px_0_var(--luma-warning)]',
  },
  {
    id: 'violet',
    label: '霞紫',
    dotClass: 'bg-indigo-500',
    surfaceClass:
      'bg-canvas border-indigo-500/25 shadow-[inset_0_2px_0_rgba(99,102,241,0.75)]',
  },
  {
    id: 'rose',
    label: '绯红',
    dotClass: 'bg-danger',
    surfaceClass:
      'bg-canvas border-danger/25 shadow-[inset_0_2px_0_var(--luma-danger)]',
  },
];

function wallpaperStyle(wp: CanvasWallpaper): React.CSSProperties | undefined {
  if (wp === 'dots') {
    return {
      backgroundImage:
        'radial-gradient(color-mix(in oklab, var(--luma-text-muted) 22%, transparent) 1px, transparent 1px)',
      backgroundSize: '18px 18px',
    };
  }
  if (wp === 'grid') {
    return {
      backgroundImage:
        'linear-gradient(to right, color-mix(in oklab, var(--luma-text-muted) 11%, transparent) 1px, transparent 1px), linear-gradient(to bottom, color-mix(in oklab, var(--luma-text-muted) 11%, transparent) 1px, transparent 1px)',
      backgroundSize: '28px 28px',
    };
  }
  return undefined;
}

function renderWidgetHeaderIcon(type: WidgetType) {
  switch (type) {
    case 'video-downloader':
      return <Film className="h-3.5 w-3.5 text-accent" />;
    case 'cloud-drive':
      return <Cloud className="h-3.5 w-3.5 text-success" />;
    case 'transfer-queue':
      return <HardDrive className="h-3.5 w-3.5 text-ink-secondary" />;
    case 'ai-quota': return <Wrench className="size-4 text-accent"/>;
    case 'phone-link':
      return <Smartphone className="h-3.5 w-3.5 text-success" />;
    case 'sticky-note':
      return <StickyNote className="h-3.5 w-3.5 text-warning" />;
    case 'web-tool':
      return <Wrench className="h-3.5 w-3.5 text-accent" />;
    case 'local-plugin':
      return <PackagePlus className="h-3.5 w-3.5 text-accent" />;
    case 'profile-launcher':
      return <Rocket className="h-3.5 w-3.5 text-success" />;
    case 'clock-actions':
      return <Clock className="h-3.5 w-3.5 text-ink-secondary" />;
  }
}

export const WorkbenchCanvasPage: React.FC = () => {
  const layout = useWorkbenchCanvasStore((s) => s.layout);
  const editMode = useWorkbenchCanvasStore((s) => s.editMode);
  const libraryDrawerOpen = useWorkbenchCanvasStore((s) => s.libraryDrawerOpen);
  const setEditMode = useWorkbenchCanvasStore((s) => s.setEditMode);
  const setLibraryDrawerOpen = useWorkbenchCanvasStore((s) => s.setLibraryDrawerOpen);
  const setActiveBoard = useWorkbenchCanvasStore((s) => s.setActiveBoard);
  const setBoardWallpaper = useWorkbenchCanvasStore((s) => s.setBoardWallpaper);
  const setWidgetSize = useWorkbenchCanvasStore((s) => s.setWidgetSize);
  const setWidgetTone = useWorkbenchCanvasStore((s) => s.setWidgetTone);
  const updateWidget = useWorkbenchCanvasStore((s) => s.updateWidget);
  const removeWidget = useWorkbenchCanvasStore((s) => s.removeWidget);
  const reorderWidgets = useWorkbenchCanvasStore((s) => s.reorderWidgets);
  const moveWidgetByOffset = useWorkbenchCanvasStore((s) => s.moveWidgetByOffset);

  const overview = useWorkbenchStore((s) => s.overview);
  const loadOverview = useWorkbenchStore((s) => s.loadOverview);
  const setWorkbenchView = useAppStore((s) => s.setWorkbenchView);
  const setWorkspaceSpace = useAppStore((s) => s.setSpace);
  const setPage = useAppStore((s) => s.setPage);

  const [dragId, setDragId] = useState<string | null>(null);
  const [overId, setOverId] = useState<string | null>(null);
  const [customModalOpen, setCustomModalOpen] = useState(false);
  const [importModalOpen, setImportModalOpen] = useState(false);

  useEffect(() => {
    if (!overview) {
      void loadOverview();
    }
  }, [loadOverview, overview]);

  const activeBoard = useMemo(
    () => layout.boards.find((b) => b.id === layout.activeBoardId) ?? layout.boards[0],
    [layout.activeBoardId, layout.boards]
  );

  const expandTarget = (type: WidgetType) => {
    if (type === 'video-downloader') return 'video-downloader' as const;
    if (type === 'cloud-drive') return 'cloud-drive' as const;
    if (type === 'transfer-queue') return 'transfers' as const;
    if(type==='ai-quota')return 'ai-quota' as const;
    if (type === 'phone-link') return 'phone-sync' as const;
    return null;
  };

  return (
    <div
      data-testid="workbench-canvas-page"
      data-edit-mode={editMode ? 'true' : 'false'}
      style={wallpaperStyle(activeBoard?.wallpaper ?? 'dots')}
      className="flex flex-1 min-h-0 flex-col overflow-hidden bg-subtle/25"
    >
      {/* Crisp Desktop Header Bar */}
      <div className="flex flex-wrap items-center justify-between gap-2.5 border-b border-hairline bg-canvas/90 px-5 py-3 shrink-0 backdrop-blur-[8px]">
        <div className="flex items-center gap-2.5 min-w-0 flex-wrap">
          <div className="flex items-center gap-2">
            <span className="inline-flex h-7 w-7 items-center justify-center rounded-[8px] bg-accent-soft text-accent border border-accent/20">
              <Blocks className="h-4 w-4" />
            </span>
            <div>
              <div className="flex items-center gap-2">
                <h1 className="m-0 text-[15px] font-semibold tracking-[-0.015em] text-ink leading-tight">
                  {activeBoard?.name ?? '主桌面'}
                </h1>
                <Badge variant="default" className="tabular-nums">
                  {activeBoard?.widgets.length ?? 0} 个模块
                </Badge>
                {editMode && <Badge variant="accent">布局编辑中</Badge>}
              </div>
              <div className="text-[11.5px] text-ink-muted leading-tight mt-0.5">
                自由组合、拖拽排序与缩放，打造专属个人效率桌面
              </div>
            </div>
          </div>

          {layout.boards.length > 1 && (
            <div className="hidden lg:flex items-center gap-1 ml-2 pl-2.5 border-l border-hairline">
              {layout.boards.map((b) => {
                const active = b.id === activeBoard?.id;
                return (
                  <button
                    key={b.id}
                    type="button"
                    data-testid={`board-tab-${b.id}`}
                    onClick={() => setActiveBoard(b.id)}
                    className={cn(
                      'rounded-[7px] px-2.5 py-1 text-[12px] font-medium transition-colors cursor-pointer',
                      active
                        ? 'bg-accent-soft text-accent'
                        : 'text-ink-secondary hover:bg-hover hover:text-ink'
                    )}
                  >
                    {b.name}
                  </button>
                );
              })}
            </div>
          )}
        </div>

        <div className="flex items-center gap-1.5 shrink-0 flex-wrap">
          {editMode && activeBoard && (
            <div className="hidden sm:inline-flex items-center gap-0.5 rounded-[8px] bg-subtle border border-hairline p-0.5 mr-1">
              {(['paper', 'dots', 'grid'] as CanvasWallpaper[]).map((wp) => (
                <button
                  key={wp}
                  type="button"
                  onClick={() => setBoardWallpaper(activeBoard.id, wp)}
                  className={cn(
                    'rounded-[6px] px-2 py-1 text-[11px] font-medium transition-colors cursor-pointer',
                    activeBoard.wallpaper === wp
                      ? 'bg-canvas text-ink shadow-[0_1px_2px_rgba(0,0,0,0.06)]'
                      : 'text-ink-muted hover:text-ink'
                  )}
                >
                  {wp === 'paper' ? '纸面' : wp === 'dots' ? '点阵' : '网格'}
                </button>
              ))}
            </div>
          )}

          <Button
            size="sm"
            variant="outline"
            data-testid="wb-import-plugin-btn"
            onClick={() => setImportModalOpen(true)}
          >
            <PackagePlus className="h-3.5 w-3.5" />
            <span className="hidden md:inline">导入插件</span>
          </Button>

          <Button
            size="sm"
            variant={editMode ? 'soft' : 'outline'}
            data-testid="wb-toggle-edit-btn"
            onClick={() => setEditMode(!editMode)}
          >
            {editMode ? (
              <>
                <Check className="h-3.5 w-3.5" />
                <span>完成布局</span>
              </>
            ) : (
              <>
                <SlidersHorizontal className="h-3.5 w-3.5" />
                <span>自定义布局</span>
              </>
            )}
          </Button>

          <Button
            size="sm"
            variant="primary"
            data-testid="wb-add-widget-btn"
            onClick={() => setLibraryDrawerOpen(true)}
          >
            <Plus className="h-3.5 w-3.5" />
            <span>添加小组件</span>
          </Button>
        </div>
      </div>

      {/* Bento Modular Desktop Grid */}
      <div className="flex-1 min-h-0 overflow-y-auto px-5 py-4">
        {!activeBoard || activeBoard.widgets.length === 0 ? (
          <div className="mx-auto my-12 max-w-md rounded-[14px] border border-dashed border-strong bg-canvas/90 p-8 text-center flex flex-col items-center gap-3">
            <span className="inline-flex h-11 w-11 items-center justify-center rounded-[12px] bg-accent-soft text-accent">
              <Sparkles className="h-5 w-5" />
            </span>
            <div className="text-[14.5px] font-semibold text-ink">空白画布 · 一切皆有可能</div>
            <p className="m-0 text-[12px] text-ink-muted leading-relaxed">
              你可以自由拼装视频下载、17 家网盘下载、实时传输队列、多张便利贴、自定义工具卡片与本地插件模块。
            </p>
            <Button variant="primary" size="sm" onClick={() => setLibraryDrawerOpen(true)}>
              <Plus className="h-3.5 w-3.5" />
              <span>打开小组件库</span>
            </Button>
          </div>
        ) : (
          <div
            data-testid="bento-grid"
            className="mx-auto grid max-w-[1440px] grid-cols-1 md:grid-cols-2 xl:grid-cols-4 auto-rows-[minmax(146px,auto)] grid-flow-dense gap-3.5 pb-6"
          >
            {activeBoard.widgets.map((widget: CanvasWidgetItem, idx: number) => {
              const sizeMeta = WIDGET_SIZE_META[widget.size] ?? WIDGET_SIZE_META.M;
              const toneMeta =
                TONE_SWATCHES.find((t) => t.id === widget.tone) ?? TONE_SWATCHES[0];
              const targetView = expandTarget(widget.type);
              const isDropTarget = overId === widget.id && dragId !== null && dragId !== widget.id;

              return (
                <article
                  key={widget.id}
                  data-testid={`bento-widget-${widget.id}`}
                  data-widget-type={widget.type}
                  data-widget-size={widget.size}
                  draggable={editMode}
                  onDragStart={(e) => {
                    if (!editMode) return;
                    setDragId(widget.id);
                    e.dataTransfer.effectAllowed = 'move';
                    e.dataTransfer.setData('text/plain', widget.id);
                  }}
                  onDragOver={(e) => {
                    if (!editMode || !dragId || dragId === widget.id) return;
                    e.preventDefault();
                    e.dataTransfer.dropEffect = 'move';
                    if (overId !== widget.id) setOverId(widget.id);
                  }}
                  onDragLeave={() => {
                    if (overId === widget.id) setOverId(null);
                  }}
                  onDrop={(e) => {
                    if (!editMode) return;
                    e.preventDefault();
                    const src = dragId || e.dataTransfer.getData('text/plain');
                    if (src && src !== widget.id) {
                      reorderWidgets(src, widget.id);
                    }
                    setDragId(null);
                    setOverId(null);
                  }}
                  onDragEnd={() => {
                    setDragId(null);
                    setOverId(null);
                  }}
                  className={cn(
                    'group relative flex flex-col rounded-[13px] border p-3.5 transition-[border-color,box-shadow,transform,opacity] duration-160',
                    toneMeta.surfaceClass,
                    sizeMeta.spanClass,
                    editMode && 'ring-1 ring-dashed ring-accent/45 hover:ring-accent',
                    dragId === widget.id && 'opacity-55 scale-[0.99]',
                    isDropTarget && 'ring-2 ring-accent shadow-[0_0_0_3px_var(--luma-accent-soft)]'
                  )}
                >
                  {/* Widget Header (2 clean rows in Edit Mode so S/1x1 titles NEVER clip) */}
                  {editMode ? (
                    <div className="flex flex-col gap-1.5 pb-2.5 shrink-0">
                      <div className="flex items-center gap-1.5 min-w-0">
                        <span
                          title="拖拽排序"
                          className="inline-flex h-5 w-5 shrink-0 items-center justify-center rounded text-ink-muted hover:text-ink cursor-grab active:cursor-grabbing"
                        >
                          <GripVertical className="h-3.5 w-3.5" />
                        </span>
                        <span className="inline-flex shrink-0 items-center">
                          {renderWidgetHeaderIcon(widget.type)}
                        </span>
                        <input
                          type="text"
                          data-testid={`widget-title-input-${widget.id}`}
                          value={widget.title}
                          onChange={(e) =>
                            updateWidget(widget.id, { title: e.target.value.slice(0, 28) })
                          }
                          aria-label="编辑小组件标题"
                          className="min-w-[116px] flex-1 rounded-[5px] border border-hairline bg-subtle/70 px-2 py-0.5 text-[12.5px] font-semibold text-ink outline-none focus:border-accent"
                        />
                        <button
                          type="button"
                          aria-label="移除小组件"
                          data-testid={`widget-remove-${widget.id}`}
                          onClick={() => {
                            removeWidget(widget.id);
                            toast.info(`已移除「${widget.title}」`);
                          }}
                          className="inline-flex h-6 w-6 shrink-0 items-center justify-center rounded-[5px] text-ink-muted hover:bg-danger-soft hover:text-danger cursor-pointer"
                        >
                          <Trash2 className="h-3.5 w-3.5" />
                        </button>
                      </div>

                      <div className="flex flex-wrap items-center justify-between gap-1.5 rounded-[7px] bg-subtle/60 px-2 py-1">
                        <div className="flex items-center gap-1">
                          <div
                            className="inline-flex items-center rounded-[6px] border border-hairline bg-canvas p-0.5"
                            role="group"
                            aria-label="切换尺寸"
                          >
                            {SIZES.map((sz) => (
                              <button
                                key={sz}
                                type="button"
                                data-testid={`widget-size-${widget.id}-${sz}`}
                                onClick={() => setWidgetSize(widget.id, sz)}
                                className={cn(
                                  'h-[18px] min-w-[20px] rounded-[4px] px-1 text-[10px] font-semibold cursor-pointer transition-colors',
                                  widget.size === sz
                                    ? 'bg-accent text-accent-fg'
                                    : 'text-ink-muted hover:text-ink'
                                )}
                              >
                                {sz}
                              </button>
                            ))}
                          </div>
                          <button
                            type="button"
                            aria-label="向前移动"
                            disabled={idx === 0}
                            onClick={() => moveWidgetByOffset(widget.id, -1)}
                            className="inline-flex h-5 w-5 items-center justify-center rounded-[5px] text-ink-muted hover:bg-hover hover:text-ink disabled:opacity-30 cursor-pointer"
                          >
                            <ArrowLeft className="h-3 w-3" />
                          </button>
                          <button
                            type="button"
                            aria-label="向后移动"
                            disabled={idx === activeBoard.widgets.length - 1}
                            onClick={() => moveWidgetByOffset(widget.id, 1)}
                            className="inline-flex h-5 w-5 items-center justify-center rounded-[5px] text-ink-muted hover:bg-hover hover:text-ink disabled:opacity-30 cursor-pointer"
                          >
                            <ArrowRight className="h-3 w-3" />
                          </button>
                        </div>

                        <div className="flex items-center gap-1.5">
                          {TONE_SWATCHES.map((sw) => (
                            <button
                              key={sw.id}
                              type="button"
                              title={sw.label}
                              aria-label={`切换到${sw.label}色`}
                              onClick={() => setWidgetTone(widget.id, sw.id)}
                              className={cn(
                                'h-3 w-3 rounded-full cursor-pointer transition-transform',
                                sw.dotClass,
                                widget.tone === sw.id
                                  ? 'ring-2 ring-offset-1 ring-accent scale-110'
                                  : 'opacity-65 hover:opacity-100'
                              )}
                            />
                          ))}
                        </div>
                      </div>
                    </div>
                  ) : (
                    <div className="flex items-center justify-between gap-2 pb-2 shrink-0">
                      <div className="flex items-center gap-1.5 min-w-0 flex-1">
                        <span className="inline-flex shrink-0 items-center">
                          {renderWidgetHeaderIcon(widget.type)}
                        </span>
                        <h2 className="m-0 truncate text-[13px] font-semibold tracking-[-0.01em] text-ink">
                          {widget.title}
                        </h2>
                      </div>
                      {targetView && (
                        <Tooltip content={targetView === 'phone-sync' ? '打开手机互联中心' : '展开完整专业面板'}>
                          <button
                            type="button"
                            data-testid={`widget-expand-${widget.id}`}
                            aria-label={`展开${widget.title}`}
                            onClick={() => {
                              if(targetView==='ai-quota'){setPage('ai-quota')}else if (targetView === 'phone-sync') {
                                setWorkspaceSpace('browser');
                                setPage('phone-sync');
                              } else {
                                setWorkbenchView(targetView);
                              }
                            }}
                            className="inline-flex h-6 w-6 shrink-0 items-center justify-center rounded-[6px] text-ink-muted hover:bg-hover hover:text-ink transition-colors cursor-pointer"
                          >
                            <Maximize2 className="h-3.5 w-3.5" />
                          </button>
                        </Tooltip>
                      )}
                    </div>
                  )}

                  {/* Widget Interactive Body */}
                  <div className="flex flex-1 min-h-0 flex-col">
                    <BentoWidgetBody
                      widget={widget}
                      onOpenImportModal={() => setImportModalOpen(true)}
                    />
                  </div>
                </article>
              );
            })}
          </div>
        )}
      </div>

      {/* Modular Widget Library Drawer + Custom Tool / Local Plugin Modals */}
      <WidgetLibraryDrawer
        open={libraryDrawerOpen}
        onOpenChange={setLibraryDrawerOpen}
        onOpenCustomToolModal={() => setCustomModalOpen(true)}
        onOpenImportPluginModal={() => setImportModalOpen(true)}
      />
      <CustomPluginModal
        open={customModalOpen}
        onOpenChange={setCustomModalOpen}
        defaultAddToCanvas
      />
      <ImportPluginModal open={importModalOpen} onOpenChange={setImportModalOpen} />
    </div>
  );
};
