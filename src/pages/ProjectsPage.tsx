import { useRequests } from '../runtime/useRequests';
import { guardAction } from '../runtime/actions';
import React, { useMemo, useState } from 'react';
import {
  AlertTriangle,
  ArrowUpRight,
  Check,
  Edit3,
  FolderKanban,
  LayoutGrid,
  Play,
  Plus,
  Square,
  Star,
  Trash2,
} from 'lucide-react';
import { api } from '../api/client';
import type { LayoutMode, ProjectSummary } from '../api/types';
import { cn } from '../lib/cn';
import { useAppStore } from '../store/useAppStore';
import { useBatchTaskStore } from '../store/useBatchTaskStore';
import { findRouteForProfile } from '../theme/tokens';
import { LumaEmptyState } from '../components/LumaEmptyState';
import { Badge, Button, Dialog, Input, Popover, Select, toast } from '../components/ui';

const LAYOUT_OPTIONS: Array<{ value: LayoutMode; label: string }> = [
  { value: 'grid', label: '智能网格' },
  { value: 'cascade', label: '层叠排列' },
  { value: 'split', label: '左右分屏' },
  { value: 'free', label: '自由位置' },
];

export const ProjectsPage: React.FC = () => {
  const bootstrap = useAppStore((s) => s.bootstrap);
  const setPage = useAppStore((s) => s.setPage);
  const setActiveProjectFilter = useAppStore((s) => s.setActiveProjectFilter);
  const refreshState = useAppStore((s) => s.refreshState);

  const [createOpen, setCreateOpen] = useState(false);
  const [newName, setNewName] = useState('');
  const [renameTarget, setRenameTarget] = useState<ProjectSummary | null>(null);
  const [renameVal, setRenameVal] = useState('');
  const [deleteConfirmName, setDeleteConfirmName] = useState<string | null>(null);

  const projects = bootstrap?.projects ?? [];
  const profiles = bootstrap?.profiles ?? [];
  const routes = bootstrap?.routes ?? [];

  const totalProfiles = projects.reduce((sum, p) => sum + p.count, 0);
  const totalRunning = projects.reduce((sum, p) => sum + p.running, 0);

  // Per-project broken proxy alert counts
  const proxyErrorByProject = useMemo(() => {
    const counts = new Map<string, number>();
    let totalErr = 0;
    for (const p of profiles) {
      if (p.trashed > 0 || p.archived || !p.proxyDisplay) continue;
      const route = findRouteForProfile(p, routes);
      if (route?.lastError) {
        const key = p.config.group || '';
        counts.set(key, (counts.get(key) ?? 0) + 1);
        totalErr += 1;
      }
    }
    return { counts, totalErr };
  }, [profiles, routes]);

  const creates = useRequests(createOpen, newName);
  const renames = useRequests(renameTarget?.name, renameVal);
  const handleCreate = async () => {
    const trimmed = newName.trim();
    if (!trimmed) {
      toast.warning('请输入项目名称');
      return;
    }
    try {
      const current = creates.begin();
      await api.saveProject(trimmed);
      if (current()) {
        setCreateOpen(false);
        setNewName('');
      }
      await refreshState();
      toast.success(`已创建项目「${trimmed}」`);
    } catch (e) {
      toast.error(String(e));
    }
  };

  const handleRename = async () => {
    if (!renameTarget) return;
    const trimmed = renameVal.trim();
    if (!trimmed) {
      toast.warning('请输入新的项目名称');
      return;
    }
    try {
      const current = renames.begin();
      await api.renameProject(renameTarget.name, trimmed);
      if (current()) setRenameTarget(null);
      await refreshState();
      toast.success(`已重命名为「${trimmed}」`);
    } catch (e) {
      toast.error(String(e));
    }
  };

  return (
    <div className="flex-1 min-h-0 overflow-y-auto px-5 py-4">
      <div className="flex flex-wrap items-center justify-between gap-3 mb-4">
        <p className="m-0 text-[12.5px] text-ink-secondary">
          按店铺、渠道或业务线组织独立窗口，实时透视异常代理告警并配置专属排列方式。
        </p>
        <Button variant="primary" size="sm" onClick={() => setCreateOpen(true)}>
          <Plus className="h-3.5 w-3.5" />
          <span>新建项目</span>
        </Button>
      </div>

      {/* KPI Strip */}
      <div className="grid grid-cols-2 sm:grid-cols-4 gap-3 mb-4">
        <div className="rounded-[10px] border border-hairline bg-subtle/50 px-3.5 py-2.5 flex flex-col gap-0.5">
          <span className="text-[11.5px] text-ink-muted">项目分组</span>
          <span className="text-[20px] font-bold text-ink tabular-nums leading-tight">
            {projects.length}
          </span>
        </div>
        <div className="rounded-[10px] border border-hairline bg-subtle/50 px-3.5 py-2.5 flex flex-col gap-0.5">
          <span className="text-[11.5px] text-ink-muted">托管浏览器窗口</span>
          <span className="text-[20px] font-bold text-ink tabular-nums leading-tight">
            {totalProfiles}
          </span>
        </div>
        <div className="rounded-[10px] border border-hairline bg-subtle/50 px-3.5 py-2.5 flex flex-col gap-0.5">
          <span className="text-[11.5px] text-ink-muted">当前运行窗口</span>
          <span className="text-[20px] font-bold text-success tabular-nums leading-tight">
            {totalRunning}
          </span>
        </div>
        <div className="rounded-[10px] border border-hairline bg-subtle/50 px-3.5 py-2.5 flex flex-col gap-0.5">
          <span className="text-[11.5px] text-ink-muted">代理异常窗口</span>
          <span
            data-testid="projects-total-proxy-err"
            className={cn(
              'text-[20px] font-bold tabular-nums leading-tight',
              proxyErrorByProject.totalErr > 0 ? 'text-danger' : 'text-ink-muted'
            )}
          >
            {proxyErrorByProject.totalErr}
          </span>
        </div>
      </div>

      {projects.length === 0 ? (
        <LumaEmptyState
          testId="projects-empty-state"
          icon={<FolderKanban className="h-5 w-5" />}
          title="尚未创建业务项目"
          description="按店铺、地区或业务线组织隔离浏览器窗口，并配置专属默认排列方式。"
          ctaLabel="新建项目"
          ctaIcon={<Plus className="h-3.5 w-3.5" />}
          onCta={() => setCreateOpen(true)}
        />
      ) : (
        <div className="grid grid-cols-1 md:grid-cols-2 xl:grid-cols-3 gap-3.5">
          {projects.map((pr) => {
            const errCnt = proxyErrorByProject.counts.get(pr.name || '') ?? 0;
            return (
              <div
                key={pr.name || '__default'}
                data-testid={`project-card-${pr.name || 'default'}`}
                className="rounded-[12px] border border-hairline bg-canvas p-4 flex flex-col gap-3 hover:border-strong transition-colors"
              >
                <div className="flex items-center justify-between gap-2">
                  <div className="flex items-center gap-2 min-w-0">
                    <FolderKanban className="h-4 w-4 text-accent shrink-0" />
                    <span className="truncate text-[14px] font-semibold text-ink">{pr.label}</span>
                    {pr.favorite && <Badge variant="warning">星标</Badge>}
                  </div>
                  <div className="flex items-center gap-0.5 shrink-0">
                    <button
                      type="button"
                      aria-label="收藏项目"
                      onClick={guardAction(async () => {
                        await api.toggleFavoriteProject(pr.name);
                        await refreshState();
                      })}
                      className={cn(
                        'inline-flex h-6 w-6 items-center justify-center rounded-[6px] hover:bg-hover cursor-pointer transition-colors',
                        pr.favorite ? 'text-warning' : 'text-ink-muted hover:text-warning'
                      )}
                    >
                      <Star className="h-3.5 w-3.5" fill={pr.favorite ? 'currentColor' : 'none'} />
                    </button>
                    {pr.name && (
                      <>
                        <Button
                          size="icon-xs"
                          variant="ghost"
                          aria-label={`重命名项目 ${pr.label}`}
                          onClick={() => {
                            setRenameTarget(pr);
                            setRenameVal(pr.name);
                          }}
                        >
                          <Edit3 className="h-3.5 w-3.5" />
                        </Button>
                        <Popover
                          open={deleteConfirmName === pr.name}
                          onOpenChange={(open) => setDeleteConfirmName(open ? pr.name : null)}
                          align="end"
                          trigger={
                            <Button
                              size="icon-xs"
                              variant="ghost"
                              className="text-ink-muted hover:bg-danger-soft hover:text-danger focus-visible:text-danger"
                              aria-label={`删除项目 ${pr.label}`}
                            >
                              <Trash2 className="h-3.5 w-3.5" />
                            </Button>
                          }
                          content={
                            <div className="w-[230px] flex flex-col gap-2">
                              <div className="text-[12.5px] font-semibold text-ink">
                                删除项目「{pr.label}」？
                              </div>
                              <div className="text-[11.5px] text-ink-secondary">
                                项目下的窗口不会被删除，将自动归入「默认项目」。
                              </div>
                              <div className="flex justify-end gap-1.5 pt-1">
                                <Button
                                  size="xs"
                                  variant="outline"
                                  onClick={() => setDeleteConfirmName(null)}
                                >
                                  取消
                                </Button>
                                <Button
                                  size="xs"
                                  variant="danger"
                                  onClick={guardAction(async () => {
                                    setDeleteConfirmName(null);
                                    await api.deleteProject(pr.name);
                                    await refreshState();
                                    toast.success(`已删除项目「${pr.label}」`);
                                  })}
                                >
                                  确认删除
                                </Button>
                              </div>
                            </div>
                          }
                        />
                      </>
                    )}
                  </div>
                </div>

                <div className="flex flex-wrap items-center gap-1.5">
                  <Badge className="tabular-nums">共 {pr.count} 个窗口</Badge>
                  <Badge variant={pr.running > 0 ? 'success' : 'default'} className="tabular-nums">
                    {pr.running} 运行中
                  </Badge>
                  {errCnt > 0 && (
                    <Badge
                      variant="danger"
                      data-testid={`project-proxy-err-badge-${pr.name || 'default'}`}
                      className="tabular-nums"
                    >
                      <AlertTriangle className="h-3 w-3" />
                      <span>{errCnt} 代理异常</span>
                    </Badge>
                  )}
                </div>

                <div className="flex items-center justify-between gap-2">
                  <span className="text-[12px] text-ink-muted">默认排列布局</span>
                  <Select
                    size="sm"
                    aria-label="默认排列布局"
                    className="w-[120px]"
                    value={pr.layout}
                    onValueChange={guardAction(async (layout) => {
                      if (!layout) return;
                      await api.setProjectLayout(pr.name, layout as LayoutMode);
                      await refreshState();
                      toast.success('已更新默认排列方式');
                    })}
                    options={LAYOUT_OPTIONS}
                  />
                </div>

                <div className="flex items-center justify-between gap-2 pt-2.5 border-t border-hairline">
                  <Button
                    size="xs"
                    variant="outline"
                    onClick={() => {
                      setActiveProjectFilter(pr.name);
                      setPage('windows');
                    }}
                  >
                    <ArrowUpRight className="h-3 w-3" />
                    <span>查看窗口</span>
                  </Button>
                  <div className="flex items-center gap-1.5">
                    {pr.running > 0 && (
                      <Button
                        size="xs"
                        variant="danger-outline"
                        onClick={async () => {
                          try {
                            const closed = await api.closeProjectProfiles(pr.name);
                            await refreshState();
                            toast.success(`已关闭「${pr.label}」下 ${closed} 个运行窗口`);
                          } catch (e) {
                            toast.error(String(e));
                          }
                        }}
                      >
                        <Square className="h-2.5 w-2.5" />
                        <span>全部关闭</span>
                      </Button>
                    )}
                    <Button
                      size="xs"
                      variant="outline"
                      disabled={pr.running === 0}
                      onClick={guardAction(async () => {
                        const n = await api.arrangeWindows(pr.layout, undefined, pr.name);
                        toast.success(`已按 ${pr.layout} 排列 ${n} 个窗口`);
                      })}
                    >
                      <LayoutGrid className="h-3 w-3" />
                      <span>排列</span>
                    </Button>
                    <Button
                      size="xs"
                      variant="soft"
                      disabled={pr.count === 0 || pr.running >= pr.count}
                      onClick={async () => {
                        const taskId = `project-open-${Date.now()}`;
                        const batch = useBatchTaskStore.getState();
                        batch.startTask({
                          id: taskId,
                          title: `启动项目「${pr.label}」`,
                          total: Math.max(1, pr.count),
                          cancellable: false,
                          detail: '批量拉起隔离浏览器并自动排布',
                        });
                        try {
                          const opened = await api.openProjectProfiles(pr.name);
                          batch.finishTask(taskId, {
                            ok: opened.length,
                            failed: Math.max(0, pr.count - opened.length),
                            detail: `已启动 ${opened.length} 个窗口`,
                          });
                          toast.success(`已为「${pr.label}」发起启动 ${opened.length} 个窗口`);
                        } catch (e) {
                          batch.finishTask(taskId, {
                            ok: 0,
                            failed: pr.count,
                            cancelled: true,
                            detail: String(e),
                          });
                          toast.error(String(e));
                        }
                      }}
                    >
                      {pr.count > 0 && pr.running >= pr.count ? (
                        <>
                          <Check className="h-3 w-3" />
                          <span>已全部运行</span>
                        </>
                      ) : (
                        <>
                          <Play className="h-3 w-3" />
                          <span>一键启动</span>
                        </>
                      )}
                    </Button>
                  </div>
                </div>
              </div>
            );
          })}
        </div>
      )}

      <Dialog
        open={createOpen}
        onOpenChange={setCreateOpen}
        width={420}
        title="新建项目分组"
        footer={
          <>
            <Button variant="outline" onClick={() => setCreateOpen(false)}>
              取消
            </Button>
            <Button variant="primary" onClick={() => void handleCreate()}>
              创建
            </Button>
          </>
        }
      >
        <Input
          autoFocus
          placeholder="例如：北美 TikTok 店铺组"
          value={newName}
          onChange={(e) => setNewName(e.target.value)}
          onKeyDown={(e) => {
            if (e.key === 'Enter') void handleCreate();
          }}
        />
      </Dialog>

      <Dialog
        open={Boolean(renameTarget)}
        onOpenChange={(open) => {
          if (!open) setRenameTarget(null);
        }}
        width={420}
        title={`重命名项目「${renameTarget?.label || ''}」`}
        footer={
          <>
            <Button variant="outline" onClick={() => setRenameTarget(null)}>
              取消
            </Button>
            <Button variant="primary" onClick={() => void handleRename()}>
              确认重命名
            </Button>
          </>
        }
      >
        <Input
          autoFocus
          value={renameVal}
          onChange={(e) => setRenameVal(e.target.value)}
          onKeyDown={(e) => {
            if (e.key === 'Enter') void handleRename();
          }}
        />
      </Dialog>
    </div>
  );
};
