import React, { useDeferredValue, useMemo, useState } from 'react';
import {
  App as AntApp,
  Button,
  Checkbox,
  Empty,
  Input,
  Modal,
  Popconfirm,
  Select,
  Space,
  Table,
  Tag,
  Tooltip,
  type TableColumnsType,
} from 'antd';
import { FolderOpen, Layers, PackagePlus, Puzzle, Search, Trash2 } from 'lucide-react';
import { api, isTauriRuntime } from '../api/client';
import type { ExtensionEntry } from '../api/types';
import { useAppStore } from '../store/useAppStore';
import { formatProfileCode } from '../theme/tokens';
import { LumaEmptyState } from '../components/LumaEmptyState';

export const ExtensionsPage: React.FC = () => {
  const { message } = AntApp.useApp();
  const { bootstrap, refreshState } = useAppStore();

  const [search, setSearch] = useState('');
  const [groupFilter, setGroupFilter] = useState<string>('');
  const [manualOpen, setManualOpen] = useState(false);
  const [manualMode, setManualMode] = useState<'folder' | 'crx'>('folder');
  const [manualPath, setManualPath] = useState('');
  const [manualGroup, setManualGroup] = useState('');
  const [busy, setBusy] = useState(false);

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
  // O(profiles * avgExts) pre-index instead of O(extensions * profiles) per row render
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

  const handleConfirmMount = async () => {
    if (!mountExt) return;
    setMountBusy(true);
    try {
      const changed = await api.attachExtensionToProfiles(mountExt.id, mountProfileIds, true);
      setMountExt(null);
      await refreshState();
      message.success(`已更新扩展「${mountExt.name}」的窗口挂载（变更 ${changed} 项）`);
    } catch (e) {
      message.error(String(e));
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
        return [e.name, e.description, e.version, e.group, e.path].join(' ').toLowerCase().includes(q);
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
      const selected = await open({ directory: true, title: '选择已解压的浏览器扩展目录（含 manifest.json）' });
      if (!selected || Array.isArray(selected)) return;
      setBusy(true);
      const entry = await api.importExtensionFolder(selected, '', true);
      await refreshState();
      message.success(`已导入扩展「${entry.name}」`);
    } catch (e) {
      message.error(String(e));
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
      message.success(`已安全解包并导入扩展「${entry.name}」`);
    } catch (e) {
      message.error(String(e));
    } finally {
      setBusy(false);
    }
  };

  const handleManualSubmit = async () => {
    if (!manualPath.trim()) {
      message.warning('请输入本地路径');
      return;
    }
    setBusy(true);
    try {
      const entry =
        manualMode === 'crx'
          ? await api.importExtensionCrx(manualPath.trim(), manualGroup.trim())
          : await api.importExtensionFolder(manualPath.trim(), manualGroup.trim(), true);
      setManualOpen(false);
      setManualPath('');
      setManualGroup('');
      await refreshState();
      message.success(`已导入扩展「${entry?.name || 'Extension'}」`);
    } catch (e) {
      message.error(String(e));
    } finally {
      setBusy(false);
    }
  };

  const columns: TableColumnsType<ExtensionEntry> = [
    {
      title: '扩展名称与说明',
      key: 'name',
      width: 280,
      render: (_, e) => (
        <div style={{ display: 'flex', alignItems: 'flex-start', gap: 10 }}>
          <span
            style={{
              width: 32,
              height: 32,
              borderRadius: 8,
              background: 'var(--luma-accent-soft)',
              color: 'var(--luma-accent)',
              display: 'inline-flex',
              alignItems: 'center',
              justifyContent: 'center',
              flexShrink: 0,
              marginTop: 2,
            }}
          >
            <Puzzle size={16} />
          </span>
          <div style={{ minWidth: 0 }}>
            <div style={{ fontWeight: 600 }}>
              {e.name}{' '}
              <Tag className="tabular-nums" style={{ marginLeft: 4, fontSize: 11 }}>
                v{e.version || '1.0'}
              </Tag>
            </div>
            <div style={{ fontSize: 12, color: 'var(--luma-text-muted)', marginTop: 2 }}>
              {e.description || '无描述信息'}
            </div>
          </div>
        </div>
      ),
    },
    {
      title: '来源',
      dataIndex: 'source',
      key: 'source',
      width: 110,
      render: (s: string) => (
        <Tag color={s === 'crx' ? 'purple' : 'blue'} style={{ margin: 0 }}>
          {s === 'crx' ? 'CRX 解包' : '目录导入'}
        </Tag>
      ),
    },
    {
      title: '分组',
      key: 'group',
      width: 155,
      render: (_, e) => (
        <Input
          size="small"
          defaultValue={e.group}
          placeholder="输入分组名回车"
          onPressEnter={async (ev) => {
            const val = (ev.target as HTMLInputElement).value.trim();
            await api.updateExtensionGroup(e.id, val);
            await refreshState();
            message.success('已更新扩展分组');
          }}
        />
      ),
    },
    {
      title: '已挂载窗口',
      key: 'bound',
      width: 115,
      render: (_, e) => {
        const mounted = mountedByExtId.get(e.id) ?? [];
        const tip =
          mounted.length > 0
            ? mounted.map((p) => `${formatProfileCode(p.id)} · ${p.config.name}`).join(' / ')
            : '尚未挂载到任何窗口，点击右侧「挂载窗口」批量绑定';
        return (
          <Tooltip title={tip}>
            <Tag
              color={mounted.length > 0 ? 'green' : 'default'}
              className="tabular-nums"
              style={{ margin: 0, cursor: 'pointer' }}
              onClick={() => openMountModal(e)}
            >
              {mounted.length} 个窗口
            </Tag>
          </Tooltip>
        );
      },
    },
    {
      title: '本地目录',
      key: 'path',
      width: 220,
      render: (_, e) => (
        <Tooltip title={e.path}>
          <span
            style={{
              display: 'inline-block',
              maxWidth: 200,
              overflow: 'hidden',
              textOverflow: 'ellipsis',
              whiteSpace: 'nowrap',
              fontSize: 12,
              color: 'var(--luma-text-muted)',
            }}
          >
            {e.path}
          </span>
        </Tooltip>
      ),
    },
    {
      title: '操作',
      key: 'actions',
      width: 155,
      fixed: 'right',
      render: (_, e) => (
        <Space size={4}>
          <Button
            size="small"
            type="primary"
            ghost
            data-testid={`mount-ext-btn-${e.id}`}
            icon={<Layers size={12} />}
            onClick={() => openMountModal(e)}
          >
            挂载窗口
          </Button>
          <Popconfirm
            title={`移除扩展「${e.name}」？`}
            onConfirm={async () => {
              await api.removeExtension(e.id);
              await refreshState();
              message.success('已从扩展库移除');
            }}
          >
            <Button
              size="small"
              type="text"
              danger
              aria-label={`移除扩展 ${e.name}`}
              icon={<Trash2 size={14} />}
            />
          </Popconfirm>
        </Space>
      ),
    },
  ];

  return (
    <div className="luma-page">
      <div className="luma-toolbar-row" style={{ paddingTop: 2 }}>
        <div className="luma-toolbar-group">
          <Button
            type="primary"
            icon={<PackagePlus size={14} />}
            loading={busy}
            onClick={() => void handleImportCrx()}
          >
            导入 .crx 扩展包
          </Button>
          <Button
            icon={<FolderOpen size={14} />}
            loading={busy}
            onClick={() => void handleImportFolder()}
          >
            导入已解压目录
          </Button>
          <Input
            allowClear
            prefix={<Search size={14} color="var(--luma-text-muted)" />}
            placeholder="搜索扩展名称或说明"
            style={{ width: 220 }}
            value={search}
            onChange={(e) => setSearch(e.target.value)}
          />
          {groups.length > 0 && (
            <Select
              allowClear
              placeholder="全部分组"
              style={{ width: 140 }}
              value={groupFilter || undefined}
              onChange={(v) => setGroupFilter(v || '')}
              options={groups.map((g) => ({ value: g, label: g }))}
            />
          )}
        </div>
      </div>

      <div className="luma-table-wrap">
        <Table<ExtensionEntry>
          rowKey="id"
          dataSource={filtered}
          columns={columns}
          scroll={{
            x: 'max-content',
            y: filtered.length > 8 ? 'calc(100vh - 230px)' : undefined,
          }}
          pagination={{ pageSize: 20, showTotal: (t) => `共 ${t} 个扩展` }}
          locale={{
            emptyText:
              extensions.length === 0 ? (
                <LumaEmptyState
                  testId="extensions-empty-state"
                  compact
                  icon={<Puzzle size={20} />}
                  title="扩展中心为空"
                  description="支持纯 Rust 防 ZipSlip 安全解包 .crx 扩展或导入本地解压目录，并一键批量挂载至多窗口。"
                  ctaLabel="导入 .crx 扩展包"
                  ctaIcon={<PackagePlus size={14} />}
                  ctaTestId="extensions-empty-crx-btn"
                  onCta={() => void handleImportCrx()}
                  secondaryLabel="导入已解压目录"
                  secondaryIcon={<FolderOpen size={14} />}
                  onSecondary={() => void handleImportFolder()}
                />
              ) : (
                <LumaEmptyState
                  testId="extensions-empty-filtered"
                  compact
                  icon={<Search size={20} />}
                  title="没有匹配的扩展"
                  description="尝试清除搜索词或分组筛选。"
                  ctaLabel="清空筛选条件"
                  onCta={() => {
                    setSearch('');
                    setGroupFilter('');
                  }}
                />
              ),
          }}
        />
      </div>

      <Modal
        title={`批量挂载扩展：${mountExt?.name || ''}`}
        open={Boolean(mountExt)}
        onCancel={() => setMountExt(null)}
        onOk={() => void handleConfirmMount()}
        confirmLoading={mountBusy}
        okText={`保存挂载 (${mountProfileIds.length})`}
        transitionName=""
        width={520}
      >
        <div data-testid="mount-ext-modal" style={{ display: 'flex', flexDirection: 'column', gap: 10 }}>
          <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', fontSize: 12.5 }}>
            <span style={{ color: 'var(--luma-text-secondary)' }}>
              勾选需要加载该扩展的隔离窗口（下次启动独立 Chromium 内核自动生效）
            </span>
            <Space size={6}>
              <Button size="small" onClick={() => setMountProfileIds(activeProfiles.map((p) => p.id))}>
                全选
              </Button>
              <Button size="small" onClick={() => setMountProfileIds([])}>
                清空
              </Button>
            </Space>
          </div>
          <div
            className="luma-subtle-box"
            style={{ maxHeight: 280, overflowY: 'auto', padding: '8px 10px', display: 'flex', flexDirection: 'column', gap: 6 }}
          >
            {activeProfiles.length === 0 ? (
              <Empty image={Empty.PRESENTED_IMAGE_SIMPLE} description="暂无可挂载的浏览器窗口" />
            ) : (
              activeProfiles.map((p) => {
                const checked = mountProfileIds.includes(p.id);
                return (
                  <Checkbox
                    key={p.id}
                    data-testid={`mount-ext-profile-${p.id}`}
                    checked={checked}
                    onChange={(ev) => {
                      setMountProfileIds((prev) =>
                        ev.target.checked ? [...prev, p.id] : prev.filter((id) => id !== p.id)
                      );
                    }}
                  >
                    <span className="tabular-nums" style={{ fontWeight: 600, marginRight: 6 }}>
                      {formatProfileCode(p.id)}
                    </span>
                    <span>{p.config.name}</span>
                    {p.config.group && (
                      <Tag style={{ marginLeft: 6, marginRight: 0, fontSize: 11 }}>{p.config.group}</Tag>
                    )}
                  </Checkbox>
                );
              })
            )}
          </div>
        </div>
      </Modal>

      <Modal
        title={manualMode === 'crx' ? '导入本地 .crx 文件' : '导入已解压扩展目录'}
        open={manualOpen}
        onCancel={() => setManualOpen(false)}
        onOk={() => void handleManualSubmit()}
        confirmLoading={busy}
        okText="导入"
      >
        <Space direction="vertical" style={{ width: '100%' }} size={10}>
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
        </Space>
      </Modal>
    </div>
  );
};
