import React, { useState } from 'react';
import { App as AntApp, Button, Input, Modal, Popconfirm, Select, Space, Tag } from 'antd';
import {
  ArrowUpRight,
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
import { useAppStore } from '../store/useAppStore';
import { useBatchTaskStore } from '../store/useBatchTaskStore';
import { LumaEmptyState } from '../components/LumaEmptyState';

const LAYOUT_OPTIONS: Array<{ value: LayoutMode; label: string }> = [
  { value: 'grid', label: '智能网格' },
  { value: 'cascade', label: '层叠排列' },
  { value: 'split', label: '左右分屏' },
  { value: 'free', label: '自由位置' },
];

export const ProjectsPage: React.FC = () => {
  const { message } = AntApp.useApp();
  const { bootstrap, setPage, setActiveProjectFilter, refreshState } = useAppStore();
  const [createOpen, setCreateOpen] = useState(false);
  const [newName, setNewName] = useState('');
  const [renameTarget, setRenameTarget] = useState<ProjectSummary | null>(null);
  const [renameVal, setRenameVal] = useState('');

  const projects = bootstrap?.projects ?? [];
  const totalProfiles = projects.reduce((sum, p) => sum + p.count, 0);
  const totalRunning = projects.reduce((sum, p) => sum + p.running, 0);

  const handleCreate = async () => {
    const trimmed = newName.trim();
    if (!trimmed) {
      message.warning('请输入项目名称');
      return;
    }
    try {
      await api.saveProject(trimmed);
      setCreateOpen(false);
      setNewName('');
      await refreshState();
      message.success(`已创建项目「${trimmed}」`);
    } catch (e) {
      message.error(String(e));
    }
  };

  const handleRename = async () => {
    if (!renameTarget) return;
    const trimmed = renameVal.trim();
    if (!trimmed) {
      message.warning('请输入新的项目名称');
      return;
    }
    try {
      await api.renameProject(renameTarget.name, trimmed);
      setRenameTarget(null);
      await refreshState();
      message.success(`已重命名为「${trimmed}」`);
    } catch (e) {
      message.error(String(e));
    }
  };

  return (
    <div className="luma-page-scroll">
      <div
        style={{
          display: 'flex',
          alignItems: 'center',
          justifyContent: 'space-between',
          marginBottom: 14,
          gap: 10,
        }}
      >
        <div style={{ fontSize: 13, color: 'var(--luma-text-secondary)' }}>
          按店铺、渠道或业务线组织独立窗口，配置专属默认排列方式并一键批量启动。
        </div>
        <Button type="primary" icon={<Plus size={14} />} onClick={() => setCreateOpen(true)}>
          新建项目
        </Button>
      </div>

      <div className="luma-kpi-strip">
        <div className="luma-kpi-item">
          <span className="luma-kpi-label">项目分组</span>
          <span className="luma-kpi-value tabular-nums">{projects.length}</span>
        </div>
        <div className="luma-kpi-item">
          <span className="luma-kpi-label">托管浏览器窗口</span>
          <span className="luma-kpi-value tabular-nums">{totalProfiles}</span>
        </div>
        <div className="luma-kpi-item">
          <span className="luma-kpi-label">当前运行窗口</span>
          <span className="luma-kpi-value tabular-nums" style={{ color: 'var(--luma-success)' }}>
            {totalRunning}
          </span>
        </div>
      </div>

      {projects.length === 0 ? (
        <LumaEmptyState
          testId="projects-empty-state"
          icon={<FolderKanban size={22} />}
          title="尚未创建业务项目"
          description="按店铺、地区或业务线组织隔离浏览器窗口，并配置专属默认排列方式。"
          ctaLabel="新建项目"
          ctaIcon={<Plus size={14} />}
          onCta={() => setCreateOpen(true)}
        />
      ) : (
        <div
          style={{
            display: 'grid',
            gridTemplateColumns: 'repeat(auto-fill, minmax(310px, 1fr))',
            gap: 14,
          }}
        >
          {projects.map((pr) => (
            <div
              key={pr.name || '__default'}
              className="luma-surface-card"
              style={{
                padding: '15px 16px',
                display: 'flex',
                flexDirection: 'column',
                gap: 12,
              }}
            >
              <div
                style={{
                  display: 'flex',
                  alignItems: 'center',
                  justifyContent: 'space-between',
                  gap: 8,
                }}
              >
                <div style={{ display: 'flex', alignItems: 'center', gap: 8, minWidth: 0 }}>
                  <FolderKanban size={17} color="var(--luma-accent)" />
                  <span
                    style={{
                      fontWeight: 650,
                      fontSize: 14.5,
                      overflow: 'hidden',
                      textOverflow: 'ellipsis',
                      whiteSpace: 'nowrap',
                    }}
                  >
                    {pr.label}
                  </span>
                  {pr.favorite && (
                    <Tag color="gold" style={{ margin: 0, fontSize: 11, flexShrink: 0 }}>
                      星标置顶
                    </Tag>
                  )}
                </div>
                <Space size={4}>
                  <button
                    type="button"
                    aria-label="收藏项目"
                    onClick={async () => {
                      await api.toggleFavoriteProject(pr.name);
                      await refreshState();
                    }}
                    style={{
                      border: 'none',
                      background: 'transparent',
                      cursor: 'pointer',
                      color: pr.favorite ? '#f59e0b' : 'var(--luma-text-muted)',
                      display: 'inline-flex',
                      padding: 4,
                    }}
                  >
                    <Star size={15} fill={pr.favorite ? '#f59e0b' : 'none'} />
                  </button>
                  {pr.name && (
                    <>
                      <Button
                        size="small"
                        type="text"
                        aria-label={`重命名项目 ${pr.label}`}
                        icon={<Edit3 size={13} />}
                        onClick={() => {
                          setRenameTarget(pr);
                          setRenameVal(pr.name);
                        }}
                      />
                      <Popconfirm
                        title={`删除项目「${pr.label}」？`}
                        description="项目下的窗口不会被删除，将自动归入「默认项目」。"
                        onConfirm={async () => {
                          await api.deleteProject(pr.name);
                          await refreshState();
                          message.success(`已删除项目「${pr.label}」`);
                        }}
                      >
                        <Button
                          size="small"
                          type="text"
                          danger
                          aria-label={`删除项目 ${pr.label}`}
                          icon={<Trash2 size={13} />}
                        />
                      </Popconfirm>
                    </>
                  )}
                </Space>
              </div>

              <div style={{ display: 'flex', alignItems: 'center', gap: 8 }}>
                <Tag className="tabular-nums" style={{ margin: 0 }}>
                  共 {pr.count} 个窗口
                </Tag>
                <Tag color={pr.running > 0 ? 'green' : 'default'} className="tabular-nums" style={{ margin: 0 }}>
                  {pr.running} 运行中
                </Tag>
              </div>

              <div
                style={{
                  display: 'flex',
                  alignItems: 'center',
                  justifyContent: 'space-between',
                  gap: 8,
                }}
              >
                <span style={{ fontSize: 12, color: 'var(--luma-text-muted)' }}>默认排列布局</span>
                <Select
                  size="small"
                  style={{ width: 118 }}
                  value={pr.layout}
                  onChange={async (layout) => {
                    await api.setProjectLayout(pr.name, layout);
                    await refreshState();
                    message.success('已更新默认排列方式');
                  }}
                  options={LAYOUT_OPTIONS}
                />
              </div>

              <div
                style={{
                  display: 'flex',
                  alignItems: 'center',
                  justifyContent: 'space-between',
                  gap: 6,
                  paddingTop: 6,
                  borderTop: '1px solid var(--luma-border)',
                }}
              >
                <Button
                  size="small"
                  icon={<ArrowUpRight size={13} />}
                  onClick={() => {
                    setActiveProjectFilter(pr.name);
                    setPage('windows');
                  }}
                >
                  查看窗口
                </Button>
                <Space size={6}>
                  {pr.running > 0 && (
                    <Button
                      size="small"
                      danger
                      icon={<Square size={11} />}
                      onClick={async () => {
                        try {
                          const closed = await api.closeProjectProfiles(pr.name);
                          await refreshState();
                          message.success(`已关闭「${pr.label}」下 ${closed} 个运行窗口`);
                        } catch (e) {
                          message.error(String(e));
                        }
                      }}
                    >
                      全部关闭
                    </Button>
                  )}
                  <Button
                    size="small"
                    icon={<LayoutGrid size={13} />}
                    disabled={pr.running === 0}
                    onClick={async () => {
                      const n = await api.arrangeWindows(pr.layout, undefined, pr.name);
                      message.success(`已按 ${pr.layout} 排列 ${n} 个窗口`);
                    }}
                  >
                    排列
                  </Button>
                  <Button
                    size="small"
                    type="primary"
                    ghost
                    icon={<Play size={12} />}
                    disabled={pr.count === 0}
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
                        message.success(`已为「${pr.label}」发起启动 ${opened.length} 个窗口`);
                      } catch (e) {
                        batch.finishTask(taskId, {
                          ok: 0,
                          failed: pr.count,
                          cancelled: true,
                          detail: String(e),
                        });
                        message.error(String(e));
                      }
                    }}
                  >
                    一键启动
                  </Button>
                </Space>
              </div>
            </div>
          ))}
        </div>
      )}

      <Modal
        title="新建项目分组"
        open={createOpen}
        onCancel={() => setCreateOpen(false)}
        onOk={() => void handleCreate()}
        okText="创建"
      >
        <Input
          autoFocus
          placeholder="例如：北美 TikTok 店铺组"
          value={newName}
          onChange={(e) => setNewName(e.target.value)}
          onPressEnter={() => void handleCreate()}
        />
      </Modal>

      <Modal
        title={`重命名项目「${renameTarget?.label || ''}」`}
        open={Boolean(renameTarget)}
        onCancel={() => setRenameTarget(null)}
        onOk={() => void handleRename()}
        okText="确认重命名"
      >
        <Input
          autoFocus
          value={renameVal}
          onChange={(e) => setRenameVal(e.target.value)}
          onPressEnter={() => void handleRename()}
        />
      </Modal>
    </div>
  );
};
