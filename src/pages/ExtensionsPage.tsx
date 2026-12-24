import React, { useMemo, useState } from 'react';
import {
  App as AntApp,
  Button,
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
import { FolderOpen, PackagePlus, Puzzle, Search, Trash2 } from 'lucide-react';
import { api, isTauriRuntime } from '../api/client';
import type { ExtensionEntry } from '../api/types';
import { useAppStore } from '../store/useAppStore';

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

  const extensions = bootstrap?.extensions ?? [];
  const profiles = bootstrap?.profiles ?? [];

  const groups = useMemo(() => {
    const s = new Set<string>();
    for (const e of extensions) {
      if (e.group) s.add(e.group);
    }
    return Array.from(s);
  }, [extensions]);

  const filtered = useMemo(() => {
    const q = search.trim().toLowerCase();
    return extensions.filter((e) => {
      if (groupFilter && e.group !== groupFilter) return false;
      if (q) {
        return [e.name, e.description, e.version, e.group, e.path].join(' ').toLowerCase().includes(q);
      }
      return true;
    });
  }, [extensions, groupFilter, search]);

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
      width: 105,
      render: (_, e) => {
        const count = profiles.filter(
          (p) => p.trashed === 0 && p.config.extensionIds.includes(e.id)
        ).length;
        return <span className="tabular-nums" style={{ fontWeight: 600 }}>{count} 个窗口</span>;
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
      width: 85,
      fixed: 'right',
      render: (_, e) => (
        <Popconfirm
          title={`移除扩展「${e.name}」？`}
          onConfirm={async () => {
            await api.removeExtension(e.id);
            await refreshState();
            message.success('已从扩展库移除');
          }}
        >
          <Button size="small" type="text" danger icon={<Trash2 size={14} />} />
        </Popconfirm>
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
            emptyText: (
              <Empty
                image={Empty.PRESENTED_IMAGE_SIMPLE}
                description="扩展库为空，支持纯 Rust 安全解包 .crx 或导入含 manifest.json 的扩展目录"
              />
            ),
          }}
        />
      </div>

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
