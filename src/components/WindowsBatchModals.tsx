import { useRequests } from '../runtime/useRequests';
import React, { useMemo, useState } from 'react';
import { Globe, Plus, Search, SlidersHorizontal, X } from 'lucide-react';
import { api } from '../api/client';
import type { EngineFamily, ProjectSummary, RouteView, TagPatchMode } from '../api/types';
import { cn } from '../lib/cn';
import { Badge, Button, Checkbox, Dialog, Input, SegmentedTabs, Select, Switch, toast } from './ui';

type ProxyAssignStrategy = 'fastest_healthy' | 'round_robin' | 'random' | 'fixed';

interface AssignProxyModalProps {
  profileIds: number[];
  initialRouteIds: string[];
  isSingleRunning: boolean;
  routes: RouteView[];
  onClose: () => void;
  onSuccess: () => Promise<void>;
}

export const AssignProxyModal: React.FC<AssignProxyModalProps> = ({
  profileIds,
  initialRouteIds,
  isSingleRunning,
  routes,
  onClose,
  onSuccess,
}) => {
  const [selectedRouteIds, setSelectedRouteIds] = useState<string[]>(initialRouteIds);
  const [routeSearch, setRouteSearch] = useState('');
  const [assignStrategy, setAssignStrategy] = useState<ProxyAssignStrategy>(
    profileIds.length > 1 ? 'fastest_healthy' : 'round_robin'
  );
  const [distinctAssign, setDistinctAssign] = useState(true);
  const [syncGeoAssign, setSyncGeoAssign] = useState(true);
  const writes = useRequests();
  const [busy, setBusy] = useState(false);

  const healthyCount = routes.filter((r) => !r.lastError).length;
  const failedCount = routes.length - healthyCount;
  const isMulti = profileIds.length > 1 && assignStrategy !== 'fixed';

  const filteredRoutes = useMemo(() => {
    const q = routeSearch.trim().toLowerCase();
    if (!q) return routes;
    return routes.filter(
      (r) =>
        r.name.toLowerCase().includes(q) ||
        r.addressDisplay.toLowerCase().includes(q) ||
        r.countryCode.toLowerCase().includes(q)
    );
  }, [routes, routeSearch]);

  const toggleRoute = (id: string) => {
    if (!isMulti) {
      setSelectedRouteIds([id]);
      return;
    }
    setSelectedRouteIds((prev) =>
      prev.includes(id) ? prev.filter((x) => x !== id) : [...prev, id]
    );
  };

  const handleSubmit = async () => {
    if (profileIds.length === 0) return;
    const isFastest = profileIds.length > 1 && assignStrategy === 'fastest_healthy';
    if (!isFastest && selectedRouteIds.length === 0) {
      toast.warning('请选择至少一条代理线路');
      return;
    }
    if (busy) return;
    const current = writes.begin();
    setBusy(true);
    try {
      if (profileIds.length === 1 && isSingleRunning) {
        await api.hotSwapProxy(profileIds[0], selectedRouteIds[0], true);
        toast.success('运行中已零重启热切代理线路');
      } else {
        let orderedRoutes = [...selectedRouteIds];
        if (assignStrategy === 'fixed') {
          orderedRoutes = [selectedRouteIds[0]];
        } else if (assignStrategy === 'random' && orderedRoutes.length > 1) {
          for (let i = orderedRoutes.length - 1; i > 0; i--) {
            const j = Math.floor(Math.random() * (i + 1));
            [orderedRoutes[i], orderedRoutes[j]] = [orderedRoutes[j], orderedRoutes[i]];
          }
        }
        const n = await api.assignProxiesToProfiles(
          profileIds,
          orderedRoutes,
          distinctAssign && assignStrategy !== 'fixed' && profileIds.length > 1,
          syncGeoAssign,
          isFastest
        );
        toast.success(
          isFastest
            ? `已按最快健康择优策略为 ${n} 个窗口分配代理线路`
            : `已为 ${n} 个窗口分配代理线路`
        );
      }
      if (current()) onClose();
      await onSuccess();
    } catch (e) {
      toast.error(String(e));
    } finally {
      setBusy(false);
    }
  };

  return (
    <Dialog
      open
      onOpenChange={(open) => {
        if (!open) onClose();
      }}
      width={540}
      data-testid="assign-proxy-modal"
      title={
        <span className="inline-flex items-center gap-2">
          <Globe className="h-4 w-4 text-accent" />
          <span>
            {profileIds.length === 1
              ? `为窗口 #${profileIds[0]} 分配 / 热切代理`
              : `为已选 ${profileIds.length} 个窗口批量分配代理`}
          </span>
        </span>
      }
      footer={
        <>
          <Button variant="outline" onClick={onClose}>
            取消
          </Button>
          <Button
            variant="primary"
            data-testid="assign-proxy-submit-btn"
            loading={busy}
            onClick={() => void handleSubmit()}
          >
            确认分配
          </Button>
        </>
      }
    >
      <div className="flex flex-col gap-3">
        {profileIds.length > 1 && (
          <div className="flex flex-col gap-2">
            <div className="text-[12px] font-semibold text-ink-secondary">分配策略</div>
            <div data-testid="assign-strategy-group">
              <SegmentedTabs
                value={assignStrategy}
                onValueChange={(v) => setAssignStrategy(v as ProxyAssignStrategy)}
                items={[
                  { value: 'fastest_healthy', label: '智能最快可用' },
                  { value: 'round_robin', label: '顺序轮询' },
                  { value: 'random', label: '随机分配' },
                  { value: 'fixed', label: '固定单条' },
                ]}
              />
            </div>
            {assignStrategy === 'fastest_healthy' && (
              <div
                data-testid="assign-fastest-hint"
                className="rounded-[9px] bg-subtle border border-hairline px-3 py-2 text-[12px] leading-relaxed text-ink-secondary"
              >
                自动过滤异常/超时线路，优先按延迟升序分配未绑定健康节点；下方留空则从全部代理池自动择优（当前健康{' '}
                <strong className="text-success tabular-nums">{healthyCount}</strong> 条
                {failedCount > 0 ? (
                  <>
                    ，自动跳过 <strong className="text-danger tabular-nums">{failedCount}</strong> 条异常线路
                  </>
                ) : null}
                ）。
              </div>
            )}
          </div>
        )}

        <div
          data-testid="assign-proxy-select"
          className="rounded-[10px] border border-hairline bg-subtle/60 p-2 flex flex-col gap-2"
        >
          <Input
            size="sm"
            clearable
            leading={<Search className="h-3.5 w-3.5" />}
            placeholder={
              profileIds.length > 1 && assignStrategy === 'fastest_healthy'
                ? '可选：筛选候选线路子集（留空自动择优）...'
                : '搜索代理名称、地址或地区...'
            }
            value={routeSearch}
            onChange={(e) => setRouteSearch(e.target.value)}
          />
          <div className="max-h-[180px] overflow-y-auto flex flex-col gap-0.5">
            {filteredRoutes.length === 0 ? (
              <div className="py-5 text-center text-[12px] text-ink-muted">代理 IP 库为空</div>
            ) : (
              filteredRoutes.map((r) => {
                const checked = selectedRouteIds.includes(r.id);
                return (
                  <button
                    key={r.id}
                    type="button"
                    data-testid={`assign-route-opt-${r.id}`}
                    onClick={() => toggleRoute(r.id)}
                    className={cn(
                      'flex w-full items-center gap-2 rounded-[7px] px-2 py-1.5 text-left text-[12px] transition-colors cursor-pointer',
                      checked ? 'bg-accent-soft/70 text-ink' : 'hover:bg-hover text-ink'
                    )}
                  >
                    <Checkbox checked={checked} aria-label={r.name} />
                    <span className="font-medium truncate max-w-[140px]">{r.name}</span>
                    <span className="flex-1 truncate text-ink-muted tabular-nums">
                      {r.addressDisplay}
                    </span>
                    {r.lastError ? (
                      <Badge variant="danger">异常</Badge>
                    ) : r.lastLatencyMs !== null ? (
                      <Badge variant="success" className="tabular-nums">
                        {r.lastLatencyMs}ms
                      </Badge>
                    ) : null}
                    {r.countryCode && <Badge>{r.countryCode}</Badge>}
                  </button>
                );
              })
            )}
          </div>
        </div>

        {isMulti && (
          <div className="flex items-center justify-between gap-2 text-[12.5px]">
            <span className="text-ink-secondary">独享模式（每个窗口分配不同代理 IP）</span>
            <Switch
              size="sm"
              aria-label="独享模式"
              checked={distinctAssign}
              onCheckedChange={setDistinctAssign}
            />
          </div>
        )}
        <div className="flex items-center justify-between gap-2 text-[12.5px]">
          <span className="text-ink-secondary">按代理地区自动同步时区与语言指纹</span>
          <Switch
            size="sm"
            aria-label="自动同步时区语言"
            checked={syncGeoAssign}
            onCheckedChange={setSyncGeoAssign}
          />
        </div>
      </div>
    </Dialog>
  );
};

interface BatchEditModalProps {
  profileIds: number[];
  projects: ProjectSummary[];
  allTagOptions: string[];
  onClose: () => void;
  onSuccess: () => Promise<void>;
}

export const BatchEditModal: React.FC<BatchEditModalProps> = ({
  profileIds,
  projects,
  allTagOptions,
  onClose,
  onSuccess,
}) => {
  const [batchProject, setBatchProject] = useState<string | null>(null);
  const [batchTags, setBatchTags] = useState<string[]>([]);
  const [tagDraft, setTagDraft] = useState('');
  const [batchTagMode, setBatchTagMode] = useState<TagPatchMode>('append');
  const [batchRuntime, setBatchRuntime] = useState<EngineFamily | null>(null);
  const [batchReroll, setBatchReroll] = useState(false);
  const writes = useRequests();
  const [busy, setBusy] = useState(false);

  const addTag = (raw: string) => {
    const clean = raw.trim();
    if (!clean) return;
    setBatchTags((prev) => (prev.includes(clean) ? prev : [...prev, clean]));
    setTagDraft('');
  };

  const handleSubmit = async () => {
    if (profileIds.length === 0) return;
    if (busy) return;
    const current = writes.begin();
    setBusy(true);
    try {
      const n = await api.batchEditProfiles({
        ids: profileIds,
        group: batchProject ?? null,
        tags: batchTags.length > 0 ? batchTags : null,
        tagMode: batchTagMode,
        runtime: batchRuntime ?? null,
        rerollFingerprint: batchReroll,
      });
      if (current()) onClose();
      await onSuccess();
      toast.success(`已批量更新 ${n} 个窗口配置`);
    } catch (e) {
      toast.error(String(e));
    } finally {
      setBusy(false);
    }
  };

  return (
    <Dialog
      open
      onOpenChange={(open) => {
        if (!open) onClose();
      }}
      width={500}
      data-testid="batch-edit-modal"
      title={
        <span className="inline-flex items-center gap-2">
          <SlidersHorizontal className="h-4 w-4 text-accent" />
          <span>批量编辑 {profileIds.length} 个窗口</span>
        </span>
      }
      footer={
        <>
          <Button variant="outline" onClick={onClose}>
            取消
          </Button>
          <Button variant="primary" loading={busy} onClick={() => void handleSubmit()}>
            应用修改
          </Button>
        </>
      }
    >
      <div className="flex flex-col gap-3.5">
        <div>
          <div className="mb-1.5 text-[12px] font-medium text-ink-secondary">移动至项目</div>
          <Select
            allowClear
            className="w-full"
            data-testid="batch-project-select"
            placeholder="保持原项目不变"
            value={batchProject}
            onValueChange={setBatchProject}
            options={projects.map((pr) => ({
              value: pr.name,
              label: pr.label,
            }))}
          />
        </div>

        <div className="flex flex-col gap-2">
          <div className="text-[12px] font-medium text-ink-secondary">标签批量处理</div>
          <SegmentedTabs
            value={batchTagMode}
            onValueChange={(v) => setBatchTagMode(v as TagPatchMode)}
            items={[
              { value: 'append', label: '追加标签' },
              { value: 'replace', label: '覆盖替换' },
              { value: 'remove', label: '移除标签' },
            ]}
          />
          <div
            data-testid="batch-tags-select"
            className="flex flex-col gap-2 rounded-[9px] bg-subtle/70 border border-hairline p-2"
          >
            {batchTags.length > 0 && (
              <div className="flex flex-wrap gap-1">
                {batchTags.map((t) => (
                  <span
                    key={t}
                    className="inline-flex items-center gap-1 rounded-[6px] bg-accent-soft border border-accent/25 px-1.5 py-0.5 text-[11.5px] font-medium text-accent"
                  >
                    <span>{t}</span>
                    <button
                      type="button"
                      aria-label={`移除标签 ${t}`}
                      onClick={() => setBatchTags((prev) => prev.filter((x) => x !== t))}
                      className="hover:opacity-70 cursor-pointer"
                    >
                      <X className="h-2.5 w-2.5" />
                    </button>
                  </span>
                ))}
              </div>
            )}
            <div className="flex items-center gap-1.5">
              <Input
                size="sm"
                placeholder="输入新标签后按 Enter 添加"
                value={tagDraft}
                onChange={(e) => setTagDraft(e.target.value)}
                onKeyDown={(e) => {
                  if (e.key === 'Enter') {
                    e.preventDefault();
                    addTag(tagDraft);
                  }
                }}
              />
              <Button variant="secondary" size="sm" onClick={() => addTag(tagDraft)}>
                <Plus className="h-3.5 w-3.5" />
                <span>添加</span>
              </Button>
            </div>
            {allTagOptions.length > 0 && (
              <div className="flex flex-wrap gap-1">
                {allTagOptions.map((t) => {
                  const active = batchTags.includes(t);
                  return (
                    <button
                      key={t}
                      type="button"
                      onClick={() =>
                        setBatchTags((prev) =>
                          prev.includes(t) ? prev.filter((x) => x !== t) : [...prev, t]
                        )
                      }
                      className={cn(
                        'rounded-[6px] px-2 py-0.5 text-[11px] border transition-colors cursor-pointer',
                        active
                          ? 'bg-accent-soft border-accent/30 text-accent font-medium'
                          : 'bg-canvas border-hairline text-ink-secondary hover:bg-hover'
                      )}
                    >
                      {t}
                    </button>
                  );
                })}
              </div>
            )}
          </div>
        </div>

        <div>
          <div className="mb-1.5 text-[12px] font-medium text-ink-secondary">统一内核引擎</div>
          <Select
            allowClear
            className="w-full"
            placeholder="保持原内核不变"
            value={batchRuntime}
            onValueChange={(v) => setBatchRuntime((v as EngineFamily) || null)}
            options={[
              { value: 'chromium', label: 'Fingerprint-Chromium / Chromium 真实独立内核' },
              { value: 'camoucat', label: 'Camoucat (Gecko C++ 高风控内核)' },
              { value: 'servo', label: 'Servo (Rust 原生并行渲染内核 · 实验引擎)' },
            ]}
          />
        </div>

        <div className="flex items-center justify-between gap-2 text-[12.5px] pt-1">
          <span className="text-ink-secondary">同时重新随机化一套 OS 强一致指纹</span>
          <Switch
            size="sm"
            aria-label="重新随机化指纹"
            checked={batchReroll}
            onCheckedChange={setBatchReroll}
          />
        </div>
      </div>
    </Dialog>
  );
};
