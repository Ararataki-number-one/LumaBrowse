import { reportError } from '../runtime/actions';
import React, { useEffect, useMemo, useState } from 'react';
import {
  ArrowLeft,
  Blocks,
  Cloud,
  ExternalLink,
  Film,
  HardDrive,
  LayoutGrid,
  PackagePlus,
  Pencil,
  Plus,
  Search,
  Sparkles,
  Trash2,
} from 'lucide-react';
import { api } from '../api/client';
import type { WorkbenchPluginView } from '../api/types';
import { useAppStore } from '../store/useAppStore';
import {
  PLUGIN_CLOUD_DRIVE_HUB,
  PLUGIN_MEDIA_DOWNLOADER,
  useWorkbenchStore,
} from '../store/useWorkbenchStore';
import { useWorkbenchCanvasStore } from '../store/useWorkbenchCanvasStore';
import { CustomPluginModal } from '../components/workbench/CustomPluginModal';
import { ImportPluginModal } from '../components/workbench/ImportPluginModal';
import { TransferQueuePanel } from '../components/workbench/TransferQueuePanel';
import { Badge, Button, Input, SegmentedTabs, Switch, toast } from '../components/ui';

export const WorkbenchTransfersView: React.FC = () => {
  const overview = useWorkbenchStore((s) => s.overview);
  const loadOverview = useWorkbenchStore((s) => s.loadOverview);
  const setWorkbenchView = useAppStore((s) => s.setWorkbenchView);

  useEffect(() => {
    void loadOverview(Boolean(overview));
  }, [loadOverview]);

  return (
    <div
      data-testid="workbench-transfers-page"
      className="flex flex-1 min-h-0 flex-col overflow-y-auto px-5 py-4"
    >
      <div className="mx-auto flex w-full max-w-[1120px] flex-col gap-3.5 pb-6">
        <div className="flex items-center justify-between gap-2">
          <div className="flex items-center gap-2.5">
            <Button
              size="xs"
              variant="outline"
              onClick={() => setWorkbenchView('canvas')}
            >
              <ArrowLeft className="h-3.5 w-3.5" />
              <span>返回桌面画布</span>
            </Button>
            <div className="flex items-center gap-2">
              <span className="inline-flex h-7 w-7 items-center justify-center rounded-[8px] bg-accent-soft text-accent border border-accent/20">
                <HardDrive className="h-4 w-4" />
              </span>
              <div>
                <h1 className="m-0 text-[15px] font-semibold text-ink leading-tight">
                  统一传输队列
                </h1>
                <div className="text-[11.5px] text-ink-muted">
                  统一管理「视频下载」「网盘下载」与「手机隔空快传 / 代下」的实时进度、断点续传与下载历史
                </div>
              </div>
            </div>
          </div>
          <div className="flex items-center gap-1.5">
            <Button
              size="xs"
              variant="outline"
              onClick={() => setWorkbenchView('video-downloader')}
            >
              <Film className="h-3.5 w-3.5" />
              <span>视频下载</span>
            </Button>
            <Button
              size="xs"
              variant="outline"
              onClick={() => setWorkbenchView('cloud-drive')}
            >
              <Cloud className="h-3.5 w-3.5" />
              <span>网盘下载</span>
            </Button>
          </div>
        </div>

        <TransferQueuePanel defaultFilter="all" hideTitle />
      </div>
    </div>
  );
};

export const WorkbenchPluginsView: React.FC = () => {
  const overview = useWorkbenchStore((s) => s.overview);
  const loadOverview = useWorkbenchStore((s) => s.loadOverview);
  const setPluginEnabled = useWorkbenchStore((s) => s.setPluginEnabled);
  const removePlugin = useWorkbenchStore((s) => s.removePlugin);
  const addWidget = useWorkbenchCanvasStore((s) => s.addWidget);
  const setWorkbenchView = useAppStore((s) => s.setWorkbenchView);

  const [search, setSearch] = useState('');
  const [cat, setCat] = useState<'all' | 'media' | 'cloud' | 'tool'>('all');
  const [customModalOpen, setCustomModalOpen] = useState(false);
  const [editingPlugin, setEditingPlugin] = useState<WorkbenchPluginView | null>(null);
  const [importModalOpen, setImportModalOpen] = useState(false);

  useEffect(() => {
    void loadOverview(Boolean(overview));
  }, [loadOverview]);

  const plugins = overview?.plugins ?? [];
  const filtered = useMemo(() => {
    const q = search.trim().toLowerCase();
    return plugins.filter((p) => {
      if (cat !== 'all' && p.category !== cat) return false;
      if (q) {
        return [p.name, p.description, p.id, p.author, p.entryUrl]
          .join(' ')
          .toLowerCase()
          .includes(q);
      }
      return true;
    });
  }, [cat, plugins, search]);

  const builtins = filtered.filter((p) => p.builtin);
  const customs = filtered.filter((p) => !p.builtin);

  const handleOpenPlugin = async (p: WorkbenchPluginView) => {
    if (p.id === PLUGIN_MEDIA_DOWNLOADER) {
      setWorkbenchView('video-downloader');
      return;
    }
    if (p.id === PLUGIN_CLOUD_DRIVE_HUB) {
      setWorkbenchView('cloud-drive');
      return;
    }
    if (p.entryUrl) {
      try {
        await api.openWorkbenchPluginUrl(p.entryUrl, p.defaultProfileId || 0);
        toast.success(`已在隔离窗口打开「${p.name}」`);
      } catch (e) {
        toast.error(String(e));
      }
    } else {
      toast.info('该本地清单模块已加载，可点击「放上桌面」作为小组件展示');
    }
  };

  const handlePlaceOnCanvas = (p: WorkbenchPluginView) => {
    if (p.id === PLUGIN_MEDIA_DOWNLOADER) {
      addWidget({
        type: 'video-downloader',
        title: '视频下载',
        size: 'L',
        tone: 'cobalt',
      });
    } else if (p.id === PLUGIN_CLOUD_DRIVE_HUB) {
      addWidget({
        type: 'cloud-drive',
        title: '网盘下载',
        size: 'L',
        tone: 'emerald',
      });
    } else {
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
    }
    toast.success(`已将「${p.name}」放置到当前桌面画布`);
    setWorkbenchView('canvas');
  };

  return (
    <div
      data-testid="workbench-plugins-page"
      className="flex flex-1 min-h-0 flex-col overflow-y-auto px-5 py-4"
    >
      <div className="mx-auto flex w-full max-w-[1120px] flex-col gap-4 pb-6">
        <div className="flex flex-wrap items-center justify-between gap-2.5">
          <div className="flex items-center gap-2.5">
            <Button
              size="xs"
              variant="outline"
              onClick={() => setWorkbenchView('canvas')}
            >
              <ArrowLeft className="h-3.5 w-3.5" />
              <span>返回桌面画布</span>
            </Button>
            <div className="flex items-center gap-2">
              <span className="inline-flex h-7 w-7 items-center justify-center rounded-[8px] bg-accent-soft text-accent border border-accent/20">
                <Blocks className="h-4 w-4" />
              </span>
              <div>
                <h1 className="m-0 text-[15px] font-semibold text-ink leading-tight">
                  插件与模块管理
                </h1>
                <div className="text-[11.5px] text-ink-muted">
                  管理内置旗舰插件、导入本地 luma-plugin.json 清单与自定义工具卡片，一键放上桌面画布
                </div>
              </div>
            </div>
          </div>

          <div className="flex items-center gap-1.5">
            <Button
              size="sm"
              variant="outline"
              data-testid="plugins-import-local-btn"
              onClick={() => setImportModalOpen(true)}
            >
              <PackagePlus className="h-3.5 w-3.5" />
              <span>导入本地插件</span>
            </Button>
            <Button
              size="sm"
              variant="primary"
              data-testid="plugins-new-card-btn"
              onClick={() => {
                setEditingPlugin(null);
                setCustomModalOpen(true);
              }}
            >
              <Plus className="h-3.5 w-3.5" />
              <span>新建工具卡片</span>
            </Button>
          </div>
        </div>

        {/* Search & Category Filter */}
        <div className="flex flex-wrap items-center justify-between gap-2.5">
          <SegmentedTabs
            aria-label="模块分类筛选"
            value={cat}
            onValueChange={(v) => setCat(v as 'all' | 'media' | 'cloud' | 'tool')}
            items={[
              { value: 'all', label: '全部', badge: plugins.length },
              { value: 'media', label: '视频与媒体' },
              { value: 'cloud', label: '网盘与传输' },
              { value: 'tool', label: '自定义工具' },
            ]}
          />
          <Input
            size="sm"
            clearable
            leading={<Search className="h-3.5 w-3.5" />}
            containerClassName="w-[240px]"
            placeholder="搜索插件名称或说明..."
            value={search}
            onChange={(e) => setSearch(e.target.value)}
          />
        </div>

        {/* Flagship Built-ins */}
        {builtins.length > 0 && (
          <section className="flex flex-col gap-2.5">
            <h2 className="m-0 text-[12.5px] font-semibold text-ink-secondary">内置旗舰插件</h2>
            <div className="grid grid-cols-1 md:grid-cols-2 gap-3">
              {builtins.map((p) => {
                const isCloud = p.id === PLUGIN_CLOUD_DRIVE_HUB;
                return (
                  <div
                    key={p.id}
                    data-testid={`plugin-card-${p.id}`}
                    className="rounded-[12px] border border-hairline bg-canvas p-4 flex flex-col justify-between gap-3 hover:border-strong transition-colors"
                  >
                    <div className="flex items-start justify-between gap-3">
                      <div className="flex items-start gap-3 min-w-0">
                        <span
                          className={
                            isCloud
                              ? 'inline-flex h-10 w-10 shrink-0 items-center justify-center rounded-[10px] bg-success-soft text-success border border-success/25'
                              : 'inline-flex h-10 w-10 shrink-0 items-center justify-center rounded-[10px] bg-accent-soft text-accent border border-accent/25'
                          }
                        >
                          {isCloud ? <Cloud className="h-5 w-5" /> : <Film className="h-5 w-5" />}
                        </span>
                        <div className="min-w-0">
                          <div className="flex items-center gap-2 flex-wrap">
                            <span className="text-[14.5px] font-semibold text-ink">{p.name}</span>
                            <Badge variant="default">v{p.version}</Badge>
                            <Badge variant="accent">官方内置</Badge>
                          </div>
                          <p className="m-0 mt-1 text-[12px] text-ink-secondary leading-relaxed">
                            {p.description}
                          </p>
                        </div>
                      </div>
                      <Switch
                        size="sm"
                        aria-label={`启用${p.name}`}
                        checked={p.enabled}
                        onCheckedChange={(v) =>
                          void setPluginEnabled(p.id, v).catch((e) => toast.error(String(e)))
                        }
                      />
                    </div>

                    <div className="flex items-center justify-between gap-2 pt-2 border-t border-hairline">
                      <div className="flex items-center gap-1.5 flex-wrap">
                        {p.permissions.map((perm) => (
                          <Badge key={perm} variant="default">
                            {perm}
                          </Badge>
                        ))}
                      </div>
                      <div className="flex items-center gap-1.5 shrink-0">
                        <Button
                          size="xs"
                          variant="outline"
                          onClick={() => handlePlaceOnCanvas(p)}
                        >
                          <LayoutGrid className="h-3 w-3" />
                          <span>放上桌面</span>
                        </Button>
                        <Button
                          size="xs"
                          variant="primary"
                          disabled={!p.enabled}
                          onClick={() => void handleOpenPlugin(p)}
                        >
                          <span>打开</span>
                        </Button>
                      </div>
                    </div>
                  </div>
                );
              })}
            </div>
          </section>
        )}

        {/* Custom & Local Imported Plugins */}
        <section className="flex flex-col gap-2.5">
          <h2 className="m-0 text-[12.5px] font-semibold text-ink-secondary">
            自定义工具卡片与本地插件 ({customs.length})
          </h2>
          {customs.length === 0 ? (
            <div className="rounded-[12px] border border-dashed border-hairline bg-subtle/40 px-5 py-7 text-center flex flex-col items-center gap-2">
              <Sparkles className="h-5 w-5 text-ink-muted" />
              <div className="text-[13px] font-medium text-ink">
                还没有添加自定义工具卡片或本地插件
              </div>
              <div className="text-[11.5px] text-ink-muted">
                点击右上角「新建工具卡片」或「导入本地插件 (luma-plugin.json)」，将任何能力模块化放上桌面。
              </div>
            </div>
          ) : (
            <div className="grid grid-cols-1 md:grid-cols-2 lg:grid-cols-3 gap-3">
              {customs.map((p) => (
                <div
                  key={p.id}
                  data-testid={`plugin-card-${p.id}`}
                  className="rounded-[12px] border border-hairline bg-canvas p-3.5 flex flex-col justify-between gap-2.5"
                >
                  <div className="flex items-start justify-between gap-2">
                    <div className="min-w-0">
                      <div className="flex items-center gap-1.5">
                        <span className="truncate text-[13.5px] font-semibold text-ink">
                          {p.name}
                        </span>
                        <Badge variant="default">
                          {p.kind === 'local_manifest' ? '本地清单' : '网页卡片'}
                        </Badge>
                      </div>
                      <p className="m-0 mt-1 text-[11.5px] text-ink-muted line-clamp-2">
                        {p.description || p.entryUrl}
                      </p>
                    </div>
                    <Switch
                      size="sm"
                      aria-label={`启用${p.name}`}
                      checked={p.enabled}
                      onCheckedChange={(v) => void setPluginEnabled(p.id, v).catch(reportError)}
                    />
                  </div>
                  <div className="flex items-center justify-between gap-1.5 border-t border-hairline pt-2">
                    <div className="flex items-center gap-1">
                      <Button
                        size="xs"
                        variant="outline"
                        onClick={() => handlePlaceOnCanvas(p)}
                      >
                        放上桌面
                      </Button>
                      <Button
                        size="xs"
                        variant="soft"
                        disabled={!p.enabled}
                        onClick={() => void handleOpenPlugin(p)}
                      >
                        <ExternalLink className="h-3 w-3" />
                        <span>打开</span>
                      </Button>
                    </div>
                    <div className="flex items-center gap-0.5">
                      {p.kind === 'web_tool' && (
                        <Button
                          size="icon-xs"
                          variant="ghost"
                          aria-label="编辑卡片"
                          onClick={() => {
                            setEditingPlugin(p);
                            setCustomModalOpen(true);
                          }}
                        >
                          <Pencil className="h-3.5 w-3.5" />
                        </Button>
                      )}
                      <Button
                        size="icon-xs"
                        variant="ghost"
                        aria-label="删除插件"
                        onClick={() =>
                          void removePlugin(p.id).then(() =>
                            toast.info(`已移除「${p.name}」`)
                          ).catch(reportError)
                        }
                      >
                        <Trash2 className="h-3.5 w-3.5 text-danger" />
                      </Button>
                    </div>
                  </div>
                </div>
              ))}
            </div>
          )}
        </section>
      </div>

      <CustomPluginModal
        open={customModalOpen}
        onOpenChange={setCustomModalOpen}
        editing={editingPlugin}
        defaultAddToCanvas
      />
      <ImportPluginModal open={importModalOpen} onOpenChange={setImportModalOpen} />
    </div>
  );
};
