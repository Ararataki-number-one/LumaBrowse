import React, { useMemo, useRef, useState } from 'react';
import {
  Alert,
  App as AntApp,
  Button,
  Checkbox,
  Dropdown,
  Empty,
  Input,
  Modal,
  Popover,
  Radio,
  Select,
  Space,
  Switch,
  Table,
  Tabs,
  Tag,
  Tooltip,
  type MenuProps,
  type TableColumnsType,
} from 'antd';
import {
  Columns3,
  Copy,
  Edit3,
  Globe,
  Info,
  LayoutGrid,
  MoreVertical,
  Play,
  Plus,
  RefreshCw,
  RotateCcw,
  Search,
  ShieldCheck,
  SlidersHorizontal,
  Square,
  Star,
  Tag as TagIcon,
  Trash2,
  Zap,
} from 'lucide-react';
import { api } from '../api/client';
import type {
  EngineFamily,
  LayoutMode,
  ProfileView,
  RunningSessionView,
  TagPatchMode,
} from '../api/types';
import { useAppStore } from '../store/useAppStore';
import {
  TAG_PALETTE,
  findRouteForProfile,
  formatBytes,
  formatProfileCode,
  formatShortTime,
  formatTimestamp,
  inferCountryCode,
  resolveActualKernelMeta,
} from '../theme/tokens';
import { EnvChainBadge } from '../components/BrandLogo';

type StatusTab = 'all' | 'favorite' | 'running' | 'trash';

const DEFAULT_COL_WIDTHS: Record<string, number> = {
  code: 152,
  name: 142,
  action: 100,
  kernel: 130,
  note: 110,
  tags: 108,
  project: 80,
  lastUsed: 94,
  other: 98,
};

interface ResizableThProps extends React.ThHTMLAttributes<HTMLTableCellElement> {
  colKey?: string;
  width?: number;
  onColResize?: (key: string, width: number) => void;
}

const ResizableHeaderCell: React.FC<ResizableThProps> = ({
  colKey,
  width,
  onColResize,
  children,
  ...rest
}) => {
  const startX = useRef(0);
  const startW = useRef(0);

  if (!colKey || !width || !onColResize) {
    return <th {...rest}>{children}</th>;
  }

  const onMouseDown = (e: React.MouseEvent) => {
    e.preventDefault();
    e.stopPropagation();
    startX.current = e.clientX;
    startW.current = width;
    const onMove = (ev: MouseEvent) => {
      const next = Math.max(96, Math.min(460, startW.current + (ev.clientX - startX.current)));
      onColResize(colKey, next);
    };
    const onUp = () => {
      window.removeEventListener('mousemove', onMove);
      window.removeEventListener('mouseup', onUp);
    };
    window.addEventListener('mousemove', onMove);
    window.addEventListener('mouseup', onUp);
  };

  return (
    <th {...rest} className={`${rest.className || ''} luma-resizable-th`}>
      {children}
      <span
        className="luma-col-resize-handle"
        onMouseDown={onMouseDown}
        role="separator"
        aria-orientation="vertical"
      />
    </th>
  );
};

export const WindowsPage: React.FC = () => {
  const { message, modal } = AntApp.useApp();
  const {
    bootstrap,
    resolvedDark,
    selectedProfileIds,
    activeProjectFilter,
    setSelectedProfileIds,
    setInspectorProfileId,
    openCreateProfile,
    openEditProfile,
    setActiveProjectFilter,
    savePreferences,
    refreshState,
  } = useAppStore();

  const [statusTab, setStatusTab] = useState<StatusTab>('all');
  const [search, setSearch] = useState('');
  const [tagFilter, setTagFilter] = useState<string>('');
  const [kernelFilter, setKernelFilter] = useState<string>('');

  // Inline editing state
  const [editingNameId, setEditingNameId] = useState<number | null>(null);
  const [editingNameVal, setEditingNameVal] = useState('');
  const [editingNoteId, setEditingNoteId] = useState<number | null>(null);
  const [editingNoteVal, setEditingNoteVal] = useState('');

  // Quick Proxy Assign Modal (single or batch)
  const [proxyModalIds, setProxyModalIds] = useState<number[] | null>(null);
  const [selectedRouteIds, setSelectedRouteIds] = useState<string[]>([]);
  const [distinctAssign, setDistinctAssign] = useState(true);
  const [syncGeoAssign, setSyncGeoAssign] = useState(true);
  const [assignBusy, setAssignBusy] = useState(false);

  // Batch Edit Modal
  const [batchModalOpen, setBatchModalOpen] = useState(false);
  const [batchProject, setBatchProject] = useState<string | undefined>(undefined);
  const [batchTags, setBatchTags] = useState<string[]>([]);
  const [batchTagMode, setBatchTagMode] = useState<TagPatchMode>('append');
  const [batchRuntime, setBatchRuntime] = useState<EngineFamily | undefined>(undefined);
  const [batchReroll, setBatchReroll] = useState(false);
  const [batchBusy, setBatchBusy] = useState(false);

  const [localWidths, setLocalWidths] = useState<Record<string, number>>({});
  const widthSaveTimer = useRef<number | null>(null);

  const profiles = bootstrap?.profiles ?? [];
  const routes = bootstrap?.routes ?? [];
  const prefs = bootstrap?.prefs;
  const runningMap = useMemo(() => {
    const m = new Map<number, RunningSessionView>();
    for (const r of bootstrap?.running ?? []) {
      m.set(r.profileId, r);
    }
    return m;
  }, [bootstrap]);

  const hiddenCols = useMemo(() => new Set(prefs?.hiddenColumns ?? []), [prefs?.hiddenColumns]);
  const colWidths = useMemo(
    () => ({ ...DEFAULT_COL_WIDTHS, ...(prefs?.columnWidths ?? {}), ...localWidths }),
    [localWidths, prefs?.columnWidths]
  );

  const handleColResize = (key: string, nextWidth: number) => {
    setLocalWidths((prev) => ({ ...prev, [key]: nextWidth }));
    if (widthSaveTimer.current) window.clearTimeout(widthSaveTimer.current);
    widthSaveTimer.current = window.setTimeout(() => {
      void savePreferences({ columnWidths: { ...(prefs?.columnWidths ?? {}), [key]: nextWidth } });
    }, 350);
  };

  const counts = useMemo(() => {
    const normal = profiles.filter((p) => p.trashed === 0 && !p.archived);
    return {
      all: normal.length,
      favorite: normal.filter((p) => p.favorite).length,
      running: normal.filter((p) => runningMap.has(p.id)).length,
      trash: profiles.filter((p) => p.trashed > 0).length,
    };
  }, [profiles, runningMap]);

  const filteredProfiles = useMemo(() => {
    const q = search.trim().toLowerCase();
    return profiles.filter((p) => {
      if (statusTab === 'trash') {
        if (p.trashed === 0) return false;
      } else {
        if (p.trashed > 0 || p.archived) return false;
        if (statusTab === 'favorite' && !p.favorite) return false;
        if (statusTab === 'running' && !runningMap.has(p.id)) return false;
      }
      if (activeProjectFilter !== null) {
        if ((p.config.group || '') !== activeProjectFilter) return false;
      }
      if (tagFilter && !p.config.tags.includes(tagFilter)) return false;
      if (kernelFilter && p.config.runtime !== kernelFilter) return false;
      if (q) {
        const hay = [
          formatProfileCode(p.id),
          p.config.name,
          p.config.note,
          p.config.group || '默认项目',
          p.proxyDisplay,
          ...p.config.tags,
        ]
          .join(' ')
          .toLowerCase();
        if (!hay.includes(q)) return false;
      }
      return true;
    });
  }, [activeProjectFilter, kernelFilter, profiles, runningMap, search, statusTab, tagFilter]);

  const allTagOptions = useMemo(() => {
    const s = new Set<string>(Object.keys(prefs?.tags ?? {}));
    for (const p of profiles) {
      for (const t of p.config.tags) s.add(t);
    }
    return Array.from(s);
  }, [prefs?.tags, profiles]);

  const handleQuickCreate = async () => {
    if (!prefs) return;
    try {
      const fp = await api.generateFingerprint('windows');
      const nextIndex = profiles.length + 1;
      const cfg = {
        ...prefs.quick,
        name: `快捷环境 ${String(nextIndex).padStart(2, '0')}`,
        runtime: prefs.defaultEngine || 'chromium',
        fingerprint: fp,
      };
      await api.saveProfile(0, cfg, 1);
      await refreshState();
      message.success(`已快速创建「${cfg.name}」`);
    } catch (e) {
      message.error(String(e));
    }
  };

  const handleOpenOrFocus = async (p: ProfileView) => {
    try {
      if (runningMap.has(p.id)) {
        await api.focusProfile(p.id);
        message.success(`已前置定位窗口「${p.config.name}」`);
      } else {
        await api.openProfile(p.id);
        message.success(`正在启动独立内核窗口「${p.config.name}」`);
      }
    } catch (e) {
      message.error(String(e));
    }
  };

  const handleSaveInlineName = async (p: ProfileView) => {
    const trimmed = editingNameVal.trim();
    setEditingNameId(null);
    if (!trimmed || trimmed === p.config.name) return;
    try {
      await api.inlineUpdateProfile({ id: p.id, name: trimmed });
      await refreshState();
      message.success('已更新窗口名称');
    } catch (e) {
      message.error(String(e));
    }
  };

  const handleSaveInlineNote = async (p: ProfileView) => {
    const trimmed = editingNoteVal.trim();
    setEditingNoteId(null);
    if (trimmed === p.config.note) return;
    try {
      await api.inlineUpdateProfile({ id: p.id, note: trimmed });
      await refreshState();
      message.success('已更新备注');
    } catch (e) {
      message.error(String(e));
    }
  };

  const handleToggleFavorite = async (p: ProfileView) => {
    try {
      await api.inlineUpdateProfile({ id: p.id, favorite: !p.favorite });
      await refreshState();
    } catch (e) {
      message.error(String(e));
    }
  };

  const handleArrange = async (mode: LayoutMode) => {
    try {
      const n = await api.arrangeWindows(
        mode,
        selectedProfileIds.length > 0 ? selectedProfileIds : undefined
      );
      message.success(`已排列 ${n} 个运行窗口`);
    } catch (e) {
      message.error(String(e));
    }
  };

  const handleBatchOpen = async () => {
    let ok = 0;
    for (const id of selectedProfileIds) {
      if (!runningMap.has(id)) {
        try {
          await api.openProfile(id);
          ok += 1;
        } catch (e) {
          message.error(`启动 #${id} 失败：${String(e)}`);
        }
      }
    }
    if (ok > 0) message.success(`已发起启动 ${ok} 个窗口`);
  };

  const handleBatchClose = async () => {
    let ok = 0;
    for (const id of selectedProfileIds) {
      if (runningMap.has(id)) {
        try {
          await api.closeProfile(id);
          ok += 1;
        } catch {
          // ignore
        }
      }
    }
    if (ok > 0) message.success(`已关闭 ${ok} 个运行窗口`);
  };

  const handleDeleteProfiles = (ids: number[], permanent: boolean) => {
    modal.confirm({
      title: permanent ? `彻底删除 ${ids.length} 个窗口？` : `将 ${ids.length} 个窗口移入回收站？`,
      content: permanent
        ? '彻底删除会清除对应的独立浏览器配置目录与本地数据，操作不可恢复。'
        : '移入回收站后可随时一键恢复。',
      okText: permanent ? '彻底删除' : '移入回收站',
      okButtonProps: { danger: true },
      onOk: async () => {
        try {
          await api.deleteProfiles(ids, permanent);
          setSelectedProfileIds(selectedProfileIds.filter((id) => !ids.includes(id)));
          await refreshState();
          message.success(permanent ? '已彻底删除所选窗口' : '已移入回收站');
        } catch (e) {
          message.error(String(e));
        }
      },
    });
  };

  const handleAssignProxySubmit = async () => {
    if (!proxyModalIds || proxyModalIds.length === 0) return;
    if (selectedRouteIds.length === 0) {
      message.warning('请选择至少一条代理线路');
      return;
    }
    setAssignBusy(true);
    try {
      if (proxyModalIds.length === 1 && runningMap.has(proxyModalIds[0])) {
        await api.hotSwapProxy(proxyModalIds[0], selectedRouteIds[0], true);
        message.success('运行中已零重启热切代理线路');
      } else {
        const n = await api.assignProxiesToProfiles(
          proxyModalIds,
          selectedRouteIds,
          distinctAssign && proxyModalIds.length > 1,
          syncGeoAssign
        );
        message.success(`已为 ${n} 个窗口分配代理线路`);
      }
      setProxyModalIds(null);
      setSelectedRouteIds([]);
      await refreshState();
    } catch (e) {
      message.error(String(e));
    } finally {
      setAssignBusy(false);
    }
  };

  const handleBatchEditSubmit = async () => {
    if (selectedProfileIds.length === 0) return;
    setBatchBusy(true);
    try {
      const n = await api.batchEditProfiles({
        ids: selectedProfileIds,
        group: batchProject ?? null,
        tags: batchTags.length > 0 ? batchTags : null,
        tagMode: batchTagMode,
        runtime: batchRuntime ?? null,
        rerollFingerprint: batchReroll,
      });
      setBatchModalOpen(false);
      setBatchProject(undefined);
      setBatchTags([]);
      setBatchRuntime(undefined);
      setBatchReroll(false);
      await refreshState();
      message.success(`已批量更新 ${n} 个窗口配置`);
    } catch (e) {
      message.error(String(e));
    } finally {
      setBatchBusy(false);
    }
  };

  const arrangeMenu: MenuProps['items'] = [
    { key: 'grid', label: '智能网格平铺', onClick: () => void handleArrange('grid') },
    { key: 'cascade', label: '层叠阶梯排列', onClick: () => void handleArrange('cascade') },
    { key: 'split', label: '左右分屏排列', onClick: () => void handleArrange('split') },
    { type: 'divider' },
    {
      key: 'close-all',
      danger: true,
      label: '一键关闭全部运行窗口',
      onClick: async () => {
        const n = await api.closeAllProfiles();
        message.success(`已关闭 ${n} 个窗口`);
      },
    },
  ];

  const toggleableColumns = [
    { key: 'kernel', label: '内核与指纹' },
    { key: 'note', label: '备注' },
    { key: 'tags', label: '标签' },
    { key: 'project', label: '项目' },
    { key: 'lastUsed', label: '最后打开' },
  ];

  const toggleColumnVisibility = (colKey: string) => {
    const next = new Set(hiddenCols);
    if (next.has(colKey)) next.delete(colKey);
    else next.add(colKey);
    void savePreferences({ hiddenColumns: Array.from(next) });
  };

  const columns: TableColumnsType<ProfileView> = useMemo(() => {
    const list: TableColumnsType<ProfileView> = [
      {
        title: '编号 / 环境链',
        key: 'code',
        width: colWidths.code,
        fixed: 'left',
        onHeaderCell: () => ({
          colKey: 'code',
          width: colWidths.code,
          onColResize: handleColResize,
        }),
        render: (_, p) => {
          const running = runningMap.has(p.id);
          const matchedRoute = findRouteForProfile(p, routes);
          const cc = inferCountryCode(p, matchedRoute);
          const healthy: 'ok' | 'warn' | 'err' | 'none' = matchedRoute
            ? matchedRoute.lastError
              ? 'err'
              : matchedRoute.lastLatencyMs && matchedRoute.lastLatencyMs > 600
                ? 'warn'
                : 'ok'
            : running
              ? 'ok'
              : 'none';
          return (
            <div style={{ display: 'flex', alignItems: 'center', gap: 4 }}>
              <span
                className="tabular-nums"
                style={{
                  fontSize: 12,
                  fontWeight: 600,
                  color: running ? 'var(--luma-accent)' : 'var(--luma-text-secondary)',
                  minWidth: 40,
                  flexShrink: 0,
                }}
              >
                {formatProfileCode(p.id)}
              </span>
              <EnvChainBadge
                os={p.config.fingerprint.os}
                osVersion={p.config.fingerprint.osVersion}
                countryCode={cc}
                hasProxy={Boolean(p.proxyDisplay)}
                proxyLabel={p.proxyDisplay}
                running={running}
                proxyHealthy={healthy}
                onQuickProxyClick={() => {
                  setProxyModalIds([p.id]);
                  setSelectedRouteIds(matchedRoute ? [matchedRoute.id] : []);
                }}
              />
            </div>
          );
        },
      },
      {
        title: '窗口名称',
        key: 'name',
        width: colWidths.name,
        fixed: 'left',
        onHeaderCell: () => ({
          colKey: 'name',
          width: colWidths.name,
          onColResize: handleColResize,
        }),
        render: (_, p) => {
          const isEditing = editingNameId === p.id;
          return (
            <div style={{ display: 'flex', alignItems: 'center', gap: 6, minWidth: 0 }}>
              <button
                type="button"
                aria-label={p.favorite ? '取消收藏' : '收藏窗口'}
                onClick={(e) => {
                  e.stopPropagation();
                  void handleToggleFavorite(p);
                }}
                style={{
                  border: 'none',
                  background: 'transparent',
                  padding: 2,
                  cursor: 'pointer',
                  display: 'inline-flex',
                  color: p.favorite ? '#f59e0b' : 'var(--luma-text-muted)',
                  flexShrink: 0,
                }}
              >
                <Star size={14} fill={p.favorite ? '#f59e0b' : 'none'} />
              </button>
              {isEditing ? (
                <Input
                  size="small"
                  autoFocus
                  data-testid={`inline-name-input-${p.id}`}
                  value={editingNameVal}
                  onChange={(e) => setEditingNameVal(e.target.value)}
                  onBlur={() => void handleSaveInlineName(p)}
                  onPressEnter={() => void handleSaveInlineName(p)}
                  onKeyDown={(e) => {
                    if (e.key === 'Escape') setEditingNameId(null);
                  }}
                />
              ) : (
                <div
                  style={{
                    display: 'flex',
                    alignItems: 'center',
                    gap: 5,
                    minWidth: 0,
                    flex: 1,
                  }}
                  onDoubleClick={() => {
                    setEditingNameId(p.id);
                    setEditingNameVal(p.config.name);
                  }}
                >
                  <Tooltip title={`${p.config.name}（双击可快速改名）`}>
                    <span
                      style={{
                        fontWeight: 600,
                        color: 'var(--luma-text-primary)',
                        overflow: 'hidden',
                        textOverflow: 'ellipsis',
                        whiteSpace: 'nowrap',
                        cursor: 'pointer',
                      }}
                      onClick={() => setInspectorProfileId(p.id)}
                    >
                      {p.config.name}
                    </span>
                  </Tooltip>
                  <button
                    type="button"
                    aria-label="行内改名"
                    data-testid={`inline-name-btn-${p.id}`}
                    onClick={() => {
                      setEditingNameId(p.id);
                      setEditingNameVal(p.config.name);
                    }}
                    style={{
                      border: 'none',
                      background: 'transparent',
                      padding: 2,
                      cursor: 'pointer',
                      color: 'var(--luma-text-muted)',
                      display: 'inline-flex',
                      flexShrink: 0,
                    }}
                  >
                    <Edit3 size={12} />
                  </button>
                </div>
              )}
            </div>
          );
        },
      },
      {
        title: '操作',
        key: 'action',
        width: colWidths.action,
        onHeaderCell: () => ({
          colKey: 'action',
          width: colWidths.action,
          onColResize: handleColResize,
        }),
        render: (_, p) => {
          if (statusTab === 'trash') {
            return (
              <Button
                size="small"
                icon={<RotateCcw size={13} />}
                onClick={async () => {
                  await api.restoreProfiles([p.id]);
                  await refreshState();
                  message.success(`已恢复窗口「${p.config.name}」`);
                }}
              >
                恢复
              </Button>
            );
          }
          const running = runningMap.has(p.id);
          return (
            <Space size={5}>
              <Button
                size="small"
                type={running ? 'primary' : 'default'}
                ghost={running}
                data-testid={`open-profile-btn-${p.id}`}
                icon={<Play size={12} />}
                style={{
                  borderRadius: 7,
                  fontWeight: 500,
                  height: 28,
                  paddingInline: 8,
                  fontSize: 12.5,
                }}
                onClick={() => void handleOpenOrFocus(p)}
              >
                {running ? '查看' : '打开窗口'}
              </Button>
              {running && (
                <Tooltip title="关闭该运行窗口">
                  <Button
                    size="small"
                    danger
                    icon={<Square size={11} />}
                    style={{ height: 29, width: 29, padding: 0 }}
                    onClick={async () => {
                      await api.closeProfile(p.id);
                      message.success(`已关闭 ${p.config.name}`);
                    }}
                  />
                </Tooltip>
              )}
            </Space>
          );
        },
      },
    ];

    if (!hiddenCols.has('kernel')) {
      list.push({
        title: '内核与指纹',
        key: 'kernel',
        width: colWidths.kernel,
        ellipsis: true,
        onHeaderCell: () => ({
          colKey: 'kernel',
          width: colWidths.kernel,
          onColResize: handleColResize,
        }),
        render: (_, p) => {
          const session = runningMap.get(p.id);
          const fp = p.config.fingerprint;
          const isCamoucat = p.config.runtime === 'camoucat';
          const kmeta = resolveActualKernelMeta(
            p.config.runtime,
            bootstrap?.detectedEngines,
            fp.browserVersion
          );
          return (
            <div
              style={{
                display: 'flex',
                flexDirection: 'column',
                gap: 2,
                cursor: 'pointer',
                minWidth: 0,
                paddingRight: 6,
              }}
              onClick={() => setInspectorProfileId(p.id)}
            >
              <div style={{ display: 'flex', alignItems: 'center', gap: 5, minWidth: 0 }}>
                <Tooltip title={`${kmeta.title} · ${kmeta.modeTag}`}>
                  <Tag
                    icon={kmeta.isFingerprintPatched ? <ShieldCheck size={11} style={{ marginRight: 3, verticalAlign: -1 }} /> : undefined}
                    color={isCamoucat ? 'purple' : kmeta.isFingerprintPatched ? 'green' : 'blue'}
                    style={{ margin: 0, fontSize: 11.5, lineHeight: '18px' }}
                  >
                    {kmeta.shortBadge}
                  </Tag>
                </Tooltip>
                {session && (
                  <span
                    className="tabular-nums"
                    style={{ fontSize: 11.5, color: 'var(--luma-success)', fontWeight: 600 }}
                  >
                    {session.tabsCount} 标签
                  </span>
                )}
              </div>
              <Tooltip
                title={`${kmeta.title} (${kmeta.modeTag}) · ${fp.timezone} · ${fp.screenWidth}×${fp.screenHeight}`}
              >
                <span
                  className="tabular-nums"
                  style={{
                    fontSize: 11.5,
                    color: 'var(--luma-text-muted)',
                    overflow: 'hidden',
                    textOverflow: 'ellipsis',
                    whiteSpace: 'nowrap',
                    display: 'block',
                  }}
                >
                  {session?.bridge
                    ? `↑${formatBytes(session.bridge.bytesUp)} ↓${formatBytes(session.bridge.bytesDown)}`
                    : `${fp.timezone || '自动时区'} · ${fp.screenWidth}×${fp.screenHeight}`}
                </span>
              </Tooltip>
            </div>
          );
        },
      });
    }

    if (!hiddenCols.has('note') && !prefs?.hideNotes) {
      list.push({
        title: '备注',
        key: 'note',
        width: colWidths.note,
        ellipsis: true,
        onHeaderCell: () => ({
          colKey: 'note',
          width: colWidths.note,
          onColResize: handleColResize,
        }),
        render: (_, p) => {
          if (editingNoteId === p.id) {
            return (
              <Input
                size="small"
                autoFocus
                value={editingNoteVal}
                placeholder="输入备注，回车保存"
                onChange={(e) => setEditingNoteVal(e.target.value)}
                onBlur={() => void handleSaveInlineNote(p)}
                onPressEnter={() => void handleSaveInlineNote(p)}
                onKeyDown={(e) => {
                  if (e.key === 'Escape') setEditingNoteId(null);
                }}
              />
            );
          }
          return (
            <Tooltip title={p.config.note || '点击添加备注'}>
              <div
                onClick={() => {
                  setEditingNoteId(p.id);
                  setEditingNoteVal(p.config.note);
                }}
                style={{
                  cursor: 'pointer',
                  fontSize: 12.5,
                  color: p.config.note ? 'var(--luma-text-secondary)' : 'var(--luma-text-muted)',
                  overflow: 'hidden',
                  textOverflow: 'ellipsis',
                  whiteSpace: 'nowrap',
                  paddingRight: 8,
                }}
              >
                {p.config.note || '添加备注...'}
              </div>
            </Tooltip>
          );
        },
      });
    }

    if (!hiddenCols.has('tags')) {
      list.push({
        title: '标签',
        key: 'tags',
        width: colWidths.tags,
        onHeaderCell: () => ({
          colKey: 'tags',
          width: colWidths.tags,
          onColResize: handleColResize,
        }),
        render: (_, p) => {
          const tags = p.config.tags;
          const visible = tags.slice(0, 2);
          const extra = tags.length - visible.length;
          return (
            <div style={{ display: 'flex', alignItems: 'center', gap: 4, flexWrap: 'nowrap', overflow: 'hidden' }}>
              {visible.map((t) => {
                const pal = TAG_PALETTE[(prefs?.tags?.[t] ?? 1) % 7] || TAG_PALETTE[1];
                return (
                  <Tooltip key={t} title={t}>
                    <span
                      style={{
                        display: 'inline-block',
                        flexShrink: 0,
                        maxWidth: 78,
                        overflow: 'hidden',
                        textOverflow: 'ellipsis',
                        whiteSpace: 'nowrap',
                        fontSize: 11.5,
                        padding: '1px 6px',
                        borderRadius: 999,
                        background: resolvedDark ? pal.darkBg : pal.bg,
                        color: resolvedDark ? pal.darkText : pal.text,
                        fontWeight: 500,
                      }}
                    >
                      {t}
                    </span>
                  </Tooltip>
                );
              })}
              {extra > 0 && (
                <Tooltip title={tags.join(' / ')}>
                  <span
                    className="tabular-nums"
                    style={{
                      fontSize: 11,
                      padding: '1px 6px',
                      borderRadius: 999,
                      background: 'var(--luma-bg-subtle)',
                      color: 'var(--luma-text-secondary)',
                      border: '1px solid var(--luma-border)',
                    }}
                  >
                    +{extra}
                  </span>
                </Tooltip>
              )}
              {tags.length === 0 && (
                <span style={{ color: 'var(--luma-text-muted)', fontSize: 12 }}>—</span>
              )}
            </div>
          );
        },
      });
    }

    if (!hiddenCols.has('project')) {
      list.push({
        title: '项目',
        key: 'project',
        width: colWidths.project,
        onHeaderCell: () => ({
          colKey: 'project',
          width: colWidths.project,
          onColResize: handleColResize,
        }),
        render: (_, p) => (
          <Tag
            style={{
              margin: 0,
              background: 'var(--luma-bg-subtle)',
              borderColor: 'var(--luma-border)',
              color: 'var(--luma-text-secondary)',
            }}
          >
            {p.config.group || '默认项目'}
          </Tag>
        ),
      });
    }

    if (!hiddenCols.has('lastUsed')) {
      list.push({
        title: '最后打开',
        key: 'lastUsed',
        width: colWidths.lastUsed,
        onHeaderCell: () => ({
          colKey: 'lastUsed',
          width: colWidths.lastUsed,
          onColResize: handleColResize,
        }),
        render: (_, p) => (
          <Tooltip title={formatTimestamp(p.lastUsed)}>
            <span
              className="tabular-nums"
              style={{
                fontSize: 12,
                color: 'var(--luma-text-secondary)',
                whiteSpace: 'nowrap',
                display: 'inline-block',
                paddingRight: 6,
              }}
            >
              {formatShortTime(p.lastUsed)}
            </span>
          </Tooltip>
        ),
      });
    }

    list.push({
      title: '其他',
      key: 'other',
      width: colWidths.other,
      fixed: 'right',
      render: (_, p) => {
        const moreItems: MenuProps['items'] =
          statusTab === 'trash'
            ? [
                {
                  key: 'restore',
                  label: '恢复窗口',
                  icon: <RotateCcw size={13} />,
                  onClick: async () => {
                    await api.restoreProfiles([p.id]);
                    await refreshState();
                    message.success('已恢复窗口');
                  },
                },
                {
                  key: 'purge',
                  danger: true,
                  label: '彻底删除',
                  icon: <Trash2 size={13} />,
                  onClick: () => handleDeleteProfiles([p.id], true),
                },
              ]
            : [
                {
                  key: 'edit',
                  label: '编辑完整指纹配置',
                  icon: <Edit3 size={13} />,
                  onClick: () => openEditProfile(p.id),
                },
                {
                  key: 'clone',
                  label: '复制为新窗口',
                  icon: <Copy size={13} />,
                  onClick: async () => {
                    const cloned = await api.cloneProfile(p.id);
                    await refreshState();
                    message.success(`已复制创建「${cloned.config.name}」`);
                  },
                },
                {
                  key: 'sync-geo',
                  label: '按代理 IP 同步时区/语言',
                  icon: <Globe size={13} />,
                  onClick: async () => {
                    try {
                      await api.syncProfileGeoFromProxy(p.id);
                      await refreshState();
                      message.success('已同步地理指纹');
                    } catch (e) {
                      message.error(String(e));
                    }
                  },
                },
                { type: 'divider' },
                {
                  key: 'trash',
                  danger: true,
                  label: '移入回收站',
                  icon: <Trash2 size={13} />,
                  onClick: () => handleDeleteProfiles([p.id], false),
                },
              ];

        return (
          <Space size={2}>
            <Tooltip title="查看实时详情 / 标签页 / Cookie">
              <Button
                type="text"
                size="small"
                data-testid={`inspect-profile-btn-${p.id}`}
                icon={<Info size={14} />}
                onClick={() => setInspectorProfileId(p.id)}
              />
            </Tooltip>
            <Tooltip title="快速切换代理">
              <Button
                type="text"
                size="small"
                icon={<Globe size={14} />}
                onClick={() => {
                  const matched = findRouteForProfile(p, routes);
                  setProxyModalIds([p.id]);
                  setSelectedRouteIds(matched ? [matched.id] : []);
                }}
              />
            </Tooltip>
            <Dropdown menu={{ items: moreItems }} trigger={['click']} placement="bottomRight">
              <Button type="text" size="small" icon={<MoreVertical size={14} />} aria-label="更多操作" />
            </Dropdown>
          </Space>
        );
      },
    });

    return list;
  }, [
    bootstrap?.detectedEngines,
    colWidths,
    editingNameId,
    editingNameVal,
    editingNoteId,
    editingNoteVal,
    hiddenCols,
    message,
    openEditProfile,
    prefs?.hideNotes,
    prefs?.tags,
    refreshState,
    resolvedDark,
    routes,
    runningMap,
    setInspectorProfileId,
    statusTab,
  ]);

  return (
    <div className="luma-page">
      {bootstrap?.recovery && bootstrap.recovery.windows.length > 0 && (
        <Alert
          type="info"
          showIcon
          style={{ marginBottom: 10, borderRadius: 9 }}
          message={`检测到上次退出前有 ${bootstrap.recovery.windows.length} 个未关闭窗口`}
          action={
            <Space size={6}>
              <Button
                size="small"
                type="primary"
                onClick={async () => {
                  const ids = await api.restoreRecoverySession();
                  await refreshState();
                  message.success(`已恢复 ${ids.length} 个窗口会话`);
                }}
              >
                一键恢复
              </Button>
              <Button
                size="small"
                onClick={async () => {
                  await api.dismissRecovery();
                  await refreshState();
                }}
              >
                忽略
              </Button>
            </Space>
          }
        />
      )}

      <div
        style={{
          display: 'flex',
          alignItems: 'center',
          justifyContent: 'space-between',
          borderBottom: '1px solid var(--luma-border)',
          flexShrink: 0,
        }}
      >
        <Tabs
          activeKey={statusTab}
          onChange={(k) => {
            setStatusTab(k as StatusTab);
            setSelectedProfileIds([]);
          }}
          style={{ marginBottom: -1 }}
          items={[
            { key: 'all', label: `全部窗口 (${counts.all})` },
            { key: 'favorite', label: `收藏 (${counts.favorite})` },
            { key: 'running', label: `已打开 (${counts.running})` },
            { key: 'trash', label: `回收站 (${counts.trash})` },
          ]}
        />
        <Space size={6}>
          <Dropdown menu={{ items: arrangeMenu }} trigger={['click']}>
            <Button size="small" icon={<LayoutGrid size={13} />}>
              排列窗口
            </Button>
          </Dropdown>
          <Popover
            trigger="click"
            placement="bottomRight"
            title="自定义列表列"
            content={
              <div style={{ display: 'flex', flexDirection: 'column', gap: 6, minWidth: 150 }}>
                {toggleableColumns.map((col) => (
                  <Checkbox
                    key={col.key}
                    checked={!hiddenCols.has(col.key)}
                    onChange={() => toggleColumnVisibility(col.key)}
                  >
                    {col.label}
                  </Checkbox>
                ))}
              </div>
            }
          >
            <Button size="small" icon={<Columns3 size={13} />}>
              列设置
            </Button>
          </Popover>
          <Tooltip title={prefs?.compact ? '切换为舒适行高' : '切换为紧凑行高'}>
            <Button
              size="small"
              icon={<SlidersHorizontal size={13} />}
              onClick={() => void savePreferences({ compact: !prefs?.compact })}
            >
              {prefs?.compact ? '紧凑' : '舒适'}
            </Button>
          </Tooltip>
        </Space>
      </div>

      <div className="luma-toolbar-row">
        <div className="luma-toolbar-group">
          <Button
            icon={<Zap size={14} />}
            type="primary"
            ghost
            data-testid="quick-create-btn"
            onClick={() => void handleQuickCreate()}
          >
            快速创建
          </Button>
          <Input
            allowClear
            prefix={<Search size={14} color="var(--luma-text-muted)" />}
            placeholder="搜索窗口名称、编号、备注或标签"
            style={{ width: 240 }}
            value={search}
            onChange={(e) => setSearch(e.target.value)}
          />
          <Select
            allowClear
            placeholder="全部项目"
            style={{ width: 132 }}
            value={activeProjectFilter ?? undefined}
            onChange={(v) => setActiveProjectFilter(v === undefined ? null : v)}
            options={(bootstrap?.projects ?? []).map((pr) => ({
              value: pr.name,
              label: `${pr.label} (${pr.count})`,
            }))}
          />
          <Select
            allowClear
            placeholder="标签筛选"
            style={{ width: 120 }}
            value={tagFilter || undefined}
            onChange={(v) => setTagFilter(v || '')}
            options={allTagOptions.map((t) => ({ value: t, label: t }))}
          />
          <Select
            allowClear
            placeholder="内核筛选"
            style={{ width: 126 }}
            value={kernelFilter || undefined}
            onChange={(v) => setKernelFilter(v || '')}
            options={[
              { value: 'chromium', label: 'Chromium' },
              { value: 'camoucat', label: 'Camoucat' },
            ]}
          />
        </div>

        <div className="luma-toolbar-group">
          {routes.length > 0 && (
            <Button
              icon={<Globe size={14} />}
              onClick={async () => {
                try {
                  message.info(`开始并发检测 ${routes.length} 条代理 IP...`);
                  const res = await api.probeProxies(routes.map((r) => r.id));
                  const okCnt = (res || []).filter((x) => x.ok).length;
                  await refreshState();
                  message.success(`代理检测完成：${okCnt}/${routes.length} 条可用`);
                } catch (e) {
                  message.error(String(e));
                }
              }}
            >
              测试代理 IP
            </Button>
          )}
          <Tooltip title="刷新实时状态">
            <Button icon={<RefreshCw size={14} />} onClick={() => void refreshState()} />
          </Tooltip>
        </div>
      </div>

      <div className="luma-table-wrap">
        <Table<ProfileView>
          rowKey="id"
          tableLayout="fixed"
          size={prefs?.compact ? 'small' : 'middle'}
          dataSource={filteredProfiles}
          columns={columns}
          components={{ header: { cell: ResizableHeaderCell } }}
          rowSelection={{
            columnWidth: 38,
            selectedRowKeys: selectedProfileIds,
            onChange: (keys) => setSelectedProfileIds(keys.map(Number)),
          }}
          scroll={{
            x: 1054,
            y: filteredProfiles.length > 8 ? 'calc(100vh - 256px)' : undefined,
          }}
          pagination={{
            pageSize: prefs?.perPage || 20,
            showSizeChanger: true,
            pageSizeOptions: ['10', '20', '50', '100'],
            showTotal: (total) => `总计 ${total} 个窗口`,
            onShowSizeChange: (_, size) => void savePreferences({ perPage: size }),
          }}
          locale={{
            emptyText: (
              <Empty
                image={Empty.PRESENTED_IMAGE_SIMPLE}
                description={statusTab === 'trash' ? '回收站为空' : '暂无匹配的浏览器窗口'}
              >
                {statusTab !== 'trash' && (
                  <Button type="primary" icon={<Plus size={14} />} onClick={openCreateProfile}>
                    创建第一个窗口
                  </Button>
                )}
              </Empty>
            ),
          }}
        />
      </div>

      {selectedProfileIds.length > 0 && (
        <div className="luma-bulk-bar" data-testid="bulk-action-bar">
          <span className="tabular-nums" style={{ fontWeight: 600, fontSize: 13 }}>
            已选 {selectedProfileIds.length} 项
          </span>
          {statusTab === 'trash' ? (
            <>
              <Button
                size="small"
                type="primary"
                icon={<RotateCcw size={13} />}
                onClick={async () => {
                  await api.restoreProfiles(selectedProfileIds);
                  setSelectedProfileIds([]);
                  await refreshState();
                  message.success('已批量恢复所选窗口');
                }}
              >
                批量恢复
              </Button>
              <Button
                size="small"
                danger
                icon={<Trash2 size={13} />}
                onClick={() => handleDeleteProfiles(selectedProfileIds, true)}
              >
                彻底删除
              </Button>
            </>
          ) : (
            <>
              <Button size="small" type="primary" icon={<Play size={13} />} onClick={() => void handleBatchOpen()}>
                批量打开
              </Button>
              <Button size="small" icon={<Square size={12} />} onClick={() => void handleBatchClose()}>
                批量关闭
              </Button>
              <Button
                size="small"
                icon={<Globe size={13} />}
                onClick={() => {
                  setProxyModalIds([...selectedProfileIds]);
                  setSelectedRouteIds([]);
                }}
              >
                分配代理
              </Button>
              <Button size="small" icon={<TagIcon size={13} />} onClick={() => setBatchModalOpen(true)}>
                批量改属性
              </Button>
              <Button
                size="small"
                danger
                icon={<Trash2 size={13} />}
                onClick={() => handleDeleteProfiles(selectedProfileIds, false)}
              >
                移入回收站
              </Button>
            </>
          )}
          <Button size="small" type="text" onClick={() => setSelectedProfileIds([])}>
            取消
          </Button>
        </div>
      )}

      <Modal
        title={
          proxyModalIds && proxyModalIds.length === 1
            ? `为窗口 #${proxyModalIds[0]} 分配 / 热切代理`
            : `为已选 ${proxyModalIds?.length ?? 0} 个窗口批量分配代理`
        }
        open={Boolean(proxyModalIds)}
        onCancel={() => setProxyModalIds(null)}
        onOk={() => void handleAssignProxySubmit()}
        confirmLoading={assignBusy}
        okText="确认分配"
      >
        <Space direction="vertical" style={{ width: '100%' }} size={12}>
          <Select
            mode={proxyModalIds && proxyModalIds.length > 1 ? 'multiple' : undefined}
            showSearch
            style={{ width: '100%' }}
            placeholder="从代理 IP 库选择线路"
            value={
              proxyModalIds && proxyModalIds.length > 1
                ? selectedRouteIds
                : selectedRouteIds[0]
            }
            onChange={(v) => setSelectedRouteIds(Array.isArray(v) ? v : v ? [v] : [])}
            options={routes.map((r) => ({
              value: r.id,
              label: `${r.name} · ${r.addressDisplay}${r.countryCode ? ` [${r.countryCode}]` : ''}`,
            }))}
          />
          {proxyModalIds && proxyModalIds.length > 1 && (
            <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center' }}>
              <span>独享模式（每个窗口分配不同代理 IP）</span>
              <Switch checked={distinctAssign} onChange={setDistinctAssign} />
            </div>
          )}
          <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center' }}>
            <span>按代理地区自动同步时区与语言指纹</span>
            <Switch checked={syncGeoAssign} onChange={setSyncGeoAssign} />
          </div>
        </Space>
      </Modal>

      <Modal
        title={`批量编辑 ${selectedProfileIds.length} 个窗口`}
        open={batchModalOpen}
        onCancel={() => setBatchModalOpen(false)}
        onOk={() => void handleBatchEditSubmit()}
        confirmLoading={batchBusy}
        okText="应用修改"
      >
        <Space direction="vertical" style={{ width: '100%' }} size={12}>
          <div>
            <div style={{ marginBottom: 4, fontSize: 12.5 }}>移动至项目</div>
            <Select
              allowClear
              style={{ width: '100%' }}
              placeholder="保持原项目不变"
              value={batchProject}
              onChange={setBatchProject}
              options={(bootstrap?.projects ?? []).map((pr) => ({
                value: pr.name,
                label: pr.label,
              }))}
            />
          </div>
          <div>
            <div style={{ marginBottom: 4, fontSize: 12.5 }}>标签批量处理</div>
            <Space direction="vertical" style={{ width: '100%' }} size={6}>
              <Radio.Group
                size="small"
                value={batchTagMode}
                onChange={(e) => setBatchTagMode(e.target.value)}
                options={[
                  { label: '追加标签', value: 'append' },
                  { label: '覆盖替换', value: 'replace' },
                  { label: '移除标签', value: 'remove' },
                ]}
              />
              <Select
                mode="tags"
                style={{ width: '100%' }}
                placeholder="选择或输入标签"
                value={batchTags}
                onChange={setBatchTags}
                options={allTagOptions.map((t) => ({ value: t, label: t }))}
              />
            </Space>
          </div>
          <div>
            <div style={{ marginBottom: 4, fontSize: 12.5 }}>统一内核引擎</div>
            <Select
              allowClear
              style={{ width: '100%' }}
              placeholder="保持原内核不变"
              value={batchRuntime}
              onChange={setBatchRuntime}
              options={[
                { value: 'chromium', label: 'Fingerprint-Chromium / Chromium 真实独立内核' },
                { value: 'camoucat', label: 'Camoucat (Gecko C++ 高风控内核)' },
              ]}
            />
          </div>
          <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center' }}>
            <span>同时重新随机化一套 OS 强一致指纹</span>
            <Switch checked={batchReroll} onChange={setBatchReroll} />
          </div>
        </Space>
      </Modal>
    </div>
  );
};
