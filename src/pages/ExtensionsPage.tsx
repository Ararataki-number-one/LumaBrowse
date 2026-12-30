import { useRequests } from '../runtime/useRequests';
import { guardAction } from '../runtime/actions';
import React, { useDeferredValue, useMemo, useState } from 'react';
import { FolderOpen, Layers, PackagePlus, Puzzle, Search, Trash2 } from 'lucide-react';
import { api, isTauriRuntime } from '../api/client';
import type { ExtensionEntry } from '../api/types';
import { useAppStore } from '../store/useAppStore';
import { formatProfileCode } from '../theme/tokens';
import { LumaEmptyState } from '../components/LumaEmptyState';
import {
  Badge,
  Button,
  Checkbox,
  Dialog,
  Input,
  Popover,
  Select,
  Tooltip,
  toast,
} from '../components/ui';

export const ExtensionsPage: React.FC = () => {
  const bootstrap = useAppStore((s) => s.bootstrap);
  const refreshState = useAppStore((s) => s.refreshState);

  const [search, setSearch] = useState('');
  const [groupFilter, setGroupFilter] = useState<string>('');
  const [manualOpen, setManualOpen] = useState(false);
  const [manualMode, setManualMode] = useState<'folder' | 'crx'>('folder');
  const [manualPath, setManualPath] = useState('');
  const [manualGroup, setManualGroup] = useState('');
  const [busy, setBusy] = useState(false);
  const [deleteConfirmId, setDeleteConfirmId] = useState<string | null>(null);

  // Batch mount to profiles modal
  const [mountExt, setMountExt] = useState<ExtensionEntry | null>(null);
  const [mountProfileIds, setMountProfileIds] = useState<number[]>([]);
  const [mountBusy, setMountBusy] = useState(false);

  const extensions = bootstrap?.extensions ?? [];
  const profiles = bootstrap?.profiles ?? [];
  const activeProfiles = useMemo(
    () => profiles.filter((p) => p.trashed === 0 && !p.archived),
    [profiles]
  );

  const mountedByExtId = useMemo(() => {
    const map = new Map<string, typeof activeProfiles>();
    for (const p of activeProfiles) {
      for (const eid of p.config.extensionIds) {
        let list = map.get(eid);
        if (!list) {
          list = [];
          map.set(eid, list);
        }
        list.push(p);
      }
    }
    return map;
  }, [activeProfiles]);

  const openMountModal = (ext: ExtensionEntry) => {
    const currentlyMounted = activeProfiles
      .filter((p) => p.config.extensionIds.includes(ext.id))
      .map((p) => p.id);
    setMountExt(ext);
    setMountProfileIds(currentlyMounted);
  };

  const mounts = useRequests(mountExt?.id, mountProfileIds);
  const handleConfirmMount = async () => {
    if (!mountExt || mountBusy) return;
    const current = mounts.begin();
    setMountBusy(true);
    try {
      const changed = await api.attachExtensionToProfiles(mountExt.id, mountProfileIds, true);
      if (current()) setMountExt(null);
      await refreshState();
      toast.success(`已更新扩展「${mountExt.name}」的窗口挂载（变更 ${changed} 项）`);
    } catch (e) {
      toast.error(String(e));
    } finally {
      setMountBusy(false);
    }
  };

  const groups = useMemo(() => {
    const s = new Set<string>();
    for (const e of extensions) {
      if (e.group) s.add(e.group);
    }
    return Array.from(s);
  }, [extensions]);

  const deferredSearch = useDeferredValue(search);
  const filtered = useMemo(() => {
    const q = deferredSearch.trim().toLowerCase();
    return extensions.filter((e) => {
      if (groupFilter && e.group !== groupFilter) return false;
      if (q) {
        return [e.name, e.description, e.version, e.group, e.path]
          .join(' ')
          .toLowerCase()
          .includes(q);
      }
      return true;
    });
  }, [deferredSearch, extensions, groupFilter]);

  const handleImportFolder = async () => {
    if (!isTauriRuntime()) {
      setManualMode('folder');
      setManualOpen(true);
      return;
    }
    try {
      const { open } = await import('@tauri-apps/plugin-dialog');
      const selected = await open({
        directory: true,
        title: '选择已解压的浏览器扩展目录（含 manifest.json）',
      });
      if (!selected || Array.isArray(selected)) return;
      setBusy(true);
      const entry = await api.importExtensionFolder(selected, '', true);
      await refreshState();
      toast.success(`已导入扩展「${entry.name}」`);
    } catch (e) {
      toast.error(String(e));
    } finally {
      setBusy(false);
    }
  };

  const handleImportCrx = async () => {
    if (!isTauriRuntime()) {
      setManualMode('crx');
      setManualOpen(true);
      return;
    }
    try {
      const { open } = await import('@tauri-apps/plugin-dialog');
      const selected = await open({
        title: '选择 .crx 扩展包（支持 CRX2 / CRX3 纯 Rust 解包）',
        filters: [{ name: 'Chrome Extension', extensions: ['crx'] }],
      });
      if (!selected || Array.isArray(selected)) return;
      setBusy(true);
      const entry = await api.importExtensionCrx(selected, '');
      await refreshState();
      toast.success(`已安全解包并导入扩展「${entry.name}」`);
    } catch (e) {
      toast.error(String(e));
    } finally {
      setBusy(false);
    }
  };

  const manualImports = useRequests(manualOpen, manualMode, manualPath, manualGroup);
  const handleManualSubmit = async () => {
    if (!manualPath.trim()) {
      toast.warning('请输入本地路径');
      return;
    }
    setBusy(true);
    try {
      const current = manualImports.begin();
      const entry =
        manualMode === 'crx'
          ? await api.importExtensionCrx(manualPath.trim(), manualGroup.trim())
          : await api.importExtensionFolder(manualPath.trim(), manualGroup.trim(), true);
      if (current()) {
        setManualOpen(false);
        setManualPath('');
        setManualGroup('');
      }
      await refreshState();
      toast.success(`已导入扩展「${entry?.name || 'Extension'}」`);
    } catch (e) {
      toast.error(String(e));
    } finally {
      setBusy(false);
    }
  };

  return (
    <div className="flex flex-1 min-h-0 flex-col gap-2.5 px-4 pt-3 pb-3 overflow-hidden">
      {/* Toolbar */}
      <div className="flex flex-wrap items-center gap-1.5 shrink-0">
        <Button
          size="sm"
          variant="primary"
          loading={busy}
          onClick={() => void handleImportCrx()}
        >
          <PackagePlus className="h-3.5 w-3.5" />
          <span>导入 .crx 扩展包</span>
        </Button>
        <Button
          size="sm"
          variant="outline"
          loading={busy}
          onClick={() => void handleImportFolder()}
        >
          <FolderOpen className="h-3.5 w-3.5" />
          <span>导入已解压目录</span>
        </Button>
        <Input
          size="sm"
          clearable
          leading={<Search className="h-3.5 w-3.5" />}
          placeholder="搜索扩展名称或说明"
          containerClassName="w-[220px]"
          value={search}
          onChange={(e) => setSearch(e.target.value)}
        />
        {groups.length > 0 && (
          <Select
            size="sm"
            allowClear
            placeholder="全部分组"
            aria-label="全部分组"
            className="w-[140px]"
            value={groupFilter || null}
            onValueChange={(v) => setGroupFilter(v || '')}
            options={groups.map((g) => ({ value: g, label: g }))}
          />
        )}
      </div>

      {/* Table */}
      <div className="flex flex-1 min-h-0 flex-col overflow-hidden rounded-[10px] border border-hairline bg-canvas">
        <div className="flex-1 min-h-0 overflow-auto">
          <table className="w-full min-w-[860px] border-separate border-spacing-0 text-left">
            <thead className="sticky top-0 z-[5] bg-subtle text-[11.5px] font-semibold text-ink-secondary">
              <tr>
                <th className="bg-subtle border-b border-hairline py-2 px-3 w-[280px]">扩展名称与说明</th>
                <th className="bg-subtle border-b border-hairline py-2 px-3 w-[108px]">来源</th>
                <th className="bg-subtle border-b border-hairline py-2 px-3 w-[156px]">分组</th>
                <th className="bg-subtle border-b border-hairline py-2 px-3 w-[112px]">已挂载窗口</th>
                <th className="bg-subtle border-b border-hairline py-2 px-3 w-[210px]">本地目录</th>
                <th className="bg-subtle border-b border-hairline py-2 px-3 w-[152px]">操作</th>
              </tr>
            </thead>
            <tbody className="divide-y divide-hairline text-[12.5px]">
              {filtered.length === 0 ? (
                <tr>
                  <td colSpan={6} className="p-0">
                    {extensions.length === 0 ? (
                      <LumaEmptyState
                        testId="extensions-empty-state"
                        compact
                        icon={<Puzzle className="h-5 w-5" />}
                        title="扩展中心为空"
                        description="自动安全校验压缩包路径并解包 .crx 扩展，或导入本地解压目录一键批量挂载至多窗口。"
                        ctaLabel="导入 .crx 扩展包"
                        ctaIcon={<PackagePlus className="h-3.5 w-3.5" />}
                        ctaTestId="extensions-empty-crx-btn"
                        onCta={() => void handleImportCrx()}
                        secondaryLabel="导入已解压目录"
                        secondaryIcon={<FolderOpen className="h-3.5 w-3.5" />}
                        onSecondary={() => void handleImportFolder()}
                      />
                    ) : (
                      <LumaEmptyState
                        testId="extensions-empty-filtered"
                        compact
                        icon={<Search className="h-5 w-5" />}
                        title="没有匹配的扩展"
                        description="尝试清除搜索词或分组筛选。"
                        ctaLabel="清空筛选条件"
                        onCta={() => {
                          setSearch('');
                          setGroupFilter('');
                        }}
                      />
                    )}
                  </td>
                </tr>
              ) : (
                filtered.map((e) => {
                  const mounted = mountedByExtId.get(e.id) ?? [];
                  const tip =
                    mounted.length > 0
                      ? mounted
                          .map((p) => `${formatProfileCode(p.id)} · ${p.config.name}`)
                          .join(' / ')
                      : '尚未挂载到任何窗口，点击右侧「挂载窗口」批量绑定';
                  return (
                    <tr key={e.id} data-row-key={e.id} className="hover:bg-subtle/70">
                      <td className="py-2.5 px-3 align-middle">
                        <div className="flex items-start gap-2.5">
                          <span className="mt-0.5 inline-flex h-8 w-8 shrink-0 items-center justify-center rounded-[8px] bg-accent-soft text-accent">
                            <Puzzle className="h-4 w-4" />
                          </span>
                          <div className="min-w-0">
                            <div className="flex items-center gap-1.5 font-semibold text-ink">
                              <span className="truncate">{e.name}</span>
                              <Badge className="tabular-nums py-0 text-[10.5px]">
                                v{e.version || '1.0'}
                              </Badge>
                            </div>
                            <div className="mt-0.5 text-[11.5px] text-ink-muted truncate max-w-[220px]">
                              {e.description || '无描述信息'}
                            </div>
                          </div>
                        </div>
                      </td>
                      <td className="py-2.5 px-3 align-middle">
                        <Badge variant={e.source === 'crx' ? 'warning' : 'accent'}>
                          {e.source === 'crx' ? 'CRX 解包' : '目录导入'}
                        </Badge>
                      </td>
                      <td className="py-2.5 px-3 align-middle">
                        <Input
                          size="sm"
                          defaultValue={e.group}
                          placeholder="输入分组名回车"
                          onKeyDown={guardAction(async (ev: React.KeyboardEvent<HTMLInputElement>) => {
                            if (ev.key !== 'Enter') return;
                            const val = (ev.target as HTMLInputElement).value.trim();
                            await api.updateExtensionGroup(e.id, val);
                            await refreshState();
                            toast.success('已更新扩展分组');
                          })}
                        />
                      </td>
                      <td className="py-2.5 px-3 align-middle">
                        <Tooltip content={tip}>
                          <button
                            type="button"
                            onClick={() => openMountModal(e)}
                            className="cursor-pointer"
                          >
                            <Badge
                              variant={mounted.length > 0 ? 'success' : 'default'}
                              className="tabular-nums"
                            >
                              {mounted.length} 个窗口
                            </Badge>
                          </button>
                        </Tooltip>
                      </td>
                      <td className="py-2.5 px-3 align-middle">
                        <Tooltip content={e.path}>
                          <span className="block max-w-[195px] truncate text-[11.5px] text-ink-muted">
                            {e.path}
                          </span>
                        </Tooltip>
                      </td>
                      <td className="py-2.5 px-3 align-middle">
                        <div className="inline-flex items-center gap-1">
                          <Button
                            size="xs"
                            variant="outline"
                            className="border-accent/35 text-accent hover:bg-accent-soft"
                            data-testid={`mount-ext-btn-${e.id}`}
                            onClick={() => openMountModal(e)}
                          >
                            <Layers className="h-3 w-3" />
                            <span>挂载窗口</span>
                          </Button>
                          <Popover
                            open={deleteConfirmId === e.id}
                            onOpenChange={(open) => setDeleteConfirmId(open ? e.id : null)}
                            align="end"
                            trigger={
                              <Button
                                size="icon-xs"
                                variant="ghost"
                                className="text-ink-muted hover:bg-danger-soft hover:text-danger focus-visible:text-danger"
                                aria-label={`移除扩展 ${e.name}`}
                              >
                                <Trash2 className="h-3.5 w-3.5" />
                              </Button>
                            }
                            content={
                              <div className="w-[210px] flex flex-col gap-2">
                                <div className="text-[12.5px] font-semibold text-ink">
                                  移除扩展「{e.name}」？
                                </div>
                                <div className="flex justify-end gap-1.5">
                                  <Button
                                    size="xs"
                                    variant="outline"
                                    onClick={() => setDeleteConfirmId(null)}
                                  >
                                    取消
                                  </Button>
                                  <Button
                                    size="xs"
                                    variant="danger"
                                    onClick={guardAction(async () => {
                                      setDeleteConfirmId(null);
                                      await api.removeExtension(e.id);
                                      await refreshState();
                                      toast.success('已从扩展库移除');
                                    })}
                                  >
                                    移除
                                  </Button>
                                </div>
                              </div>
                            }
                          />
                        </div>
                      </td>
                    </tr>
                  );
                })
              )}
            </tbody>
          </table>
        </div>
        <div className="flex shrink-0 items-center justify-between border-t border-hairline bg-subtle/40 px-3 py-1.5 text-[11.5px] text-ink-secondary tabular-nums">
          <span>共 {filtered.length} 个扩展</span>
        </div>
      </div>

      {/* Batch Mount Dialog */}
      <Dialog
        open={Boolean(mountExt)}
        onOpenChange={(open) => {
          if (!open) setMountExt(null);
        }}
        width={520}
        title={`批量挂载扩展：${mountExt?.name || ''}`}
        footer={
          <>
            <Button variant="outline" onClick={() => setMountExt(null)}>
              取消
            </Button>
            <Button
              variant="primary"
              loading={mountBusy}
              onClick={() => void handleConfirmMount()}
            >
              保存挂载 ({mountProfileIds.length})
            </Button>
          </>
        }
      >
        <div data-testid="mount-ext-modal" className="flex flex-col gap-3">
          <div className="flex items-center justify-between gap-2 text-[12px]">
            <span className="text-ink-secondary">
              勾选需要加载该扩展的隔离窗口（下次启动独立 Chromium 内核自动生效）
            </span>
            <div className="flex items-center gap-1 shrink-0">
              <Button
                size="xs"
                variant="outline"
                onClick={() => setMountProfileIds(activeProfiles.map((p) => p.id))}
              >
                全选
              </Button>
              <Button size="xs" variant="outline" onClick={() => setMountProfileIds([])}>
                清空
              </Button>
            </div>
          </div>
          <div className="max-h-[280px] overflow-y-auto rounded-[9px] bg-subtle border border-hairline p-2.5 flex flex-col gap-1.5">
            {activeProfiles.length === 0 ? (
              <div className="py-6 text-center text-[12px] text-ink-muted">
                暂无可挂载的浏览器窗口
              </div>
            ) : (
              activeProfiles.map((p) => {
                const checked = mountProfileIds.includes(p.id);
                return (
                  <label
                    key={p.id}
                    className="flex items-center gap-2 rounded-[7px] px-2 py-1 hover:bg-hover/70 cursor-pointer select-none text-[12.5px]"
                  >
                    <Checkbox
                      data-testid={`mount-ext-profile-${p.id}`}
                      checked={checked}
                      onCheckedChange={(v) => {
                        setMountProfileIds((prev) =>
                          v ? [...prev, p.id] : prev.filter((id) => id !== p.id)
                        );
                      }}
                    />
                    <span className="tabular-nums font-semibold text-accent">
                      {formatProfileCode(p.id)}
                    </span>
                    <span className="text-ink truncate">{p.config.name}</span>
                    {p.config.group && (
                      <Badge className="py-0 text-[10.5px] ml-auto shrink-0">
                        {p.config.group}
                      </Badge>
                    )}
                  </label>
                );
              })
            )}
          </div>
        </div>
      </Dialog>

      {/* Manual Import Dialog */}
      <Dialog
        open={manualOpen}
        onOpenChange={setManualOpen}
        width={460}
        title={manualMode === 'crx' ? '导入本地 .crx 文件' : '导入已解压扩展目录'}
        footer={
          <>
            <Button variant="outline" onClick={() => setManualOpen(false)}>
              取消
            </Button>
            <Button variant="primary" loading={busy} onClick={() => void handleManualSubmit()}>
              导入
            </Button>
          </>
        }
      >
        <div className="flex flex-col gap-2.5">
          <Input
            placeholder={
              manualMode === 'crx'
                ? '输入 .crx 文件完整路径'
                : '输入含 manifest.json 的目录完整路径'
            }
            value={manualPath}
            onChange={(e) => setManualPath(e.target.value)}
          />
          <Input
            placeholder="分组名（可选，例如：跨境插件）"
            value={manualGroup}
            onChange={(e) => setManualGroup(e.target.value)}
          />
        </div>
      </Dialog>
    </div>
  );
};
