import React, { useState } from 'react';
import { App as AntApp, Modal, Radio, Select, Space, Switch } from 'antd';
import { api } from '../api/client';
import type {
  EngineFamily,
  ProjectSummary,
  RouteView,
  TagPatchMode,
} from '../api/types';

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
  const { message } = AntApp.useApp();
  const [selectedRouteIds, setSelectedRouteIds] = useState<string[]>(initialRouteIds);
  const [assignStrategy, setAssignStrategy] = useState<ProxyAssignStrategy>(
    profileIds.length > 1 ? 'fastest_healthy' : 'round_robin'
  );
  const [distinctAssign, setDistinctAssign] = useState(true);
  const [syncGeoAssign, setSyncGeoAssign] = useState(true);
  const [busy, setBusy] = useState(false);

  const healthyCount = routes.filter((r) => !r.lastError).length;
  const failedCount = routes.length - healthyCount;

  const handleSubmit = async () => {
    if (profileIds.length === 0) return;
    const isFastest = profileIds.length > 1 && assignStrategy === 'fastest_healthy';
    if (!isFastest && selectedRouteIds.length === 0) {
      message.warning('请选择至少一条代理线路');
      return;
    }
    setBusy(true);
    try {
      if (profileIds.length === 1 && isSingleRunning) {
        await api.hotSwapProxy(profileIds[0], selectedRouteIds[0], true);
        message.success('运行中已零重启热切代理线路');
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
        message.success(
          isFastest
            ? `已按最快健康择优策略为 ${n} 个窗口分配代理线路`
            : `已为 ${n} 个窗口分配代理线路`
        );
      }
      onClose();
      await onSuccess();
    } catch (e) {
      message.error(String(e));
    } finally {
      setBusy(false);
    }
  };

  return (
    <Modal
      title={
        profileIds.length === 1
          ? `为窗口 #${profileIds[0]} 分配 / 热切代理`
          : `为已选 ${profileIds.length} 个窗口批量分配代理`
      }
      open
      transitionName=""
      onCancel={onClose}
      onOk={() => void handleSubmit()}
      confirmLoading={busy}
      okButtonProps={{ 'data-testid': 'assign-proxy-submit-btn' } as Record<string, string>}
      okText="确认分配"
    >
      <Space direction="vertical" style={{ width: '100%' }} size={12} data-testid="assign-proxy-modal">
        {profileIds.length > 1 && (
          <div>
            <div style={{ marginBottom: 6, fontSize: 12.5, fontWeight: 550 }}>分配策略</div>
            <Radio.Group
              size="small"
              optionType="button"
              data-testid="assign-strategy-group"
              value={assignStrategy}
              onChange={(e) => setAssignStrategy(e.target.value as ProxyAssignStrategy)}
              options={[
                { label: '智能最快可用', value: 'fastest_healthy' },
                { label: '顺序轮询', value: 'round_robin' },
                { label: '随机分配', value: 'random' },
                { label: '固定单条', value: 'fixed' },
              ]}
            />
            {assignStrategy === 'fastest_healthy' && (
              <div
                className="luma-subtle-box"
                data-testid="assign-fastest-hint"
                style={{
                  marginTop: 8,
                  padding: '7px 10px',
                  fontSize: 12,
                  color: 'var(--luma-text-secondary)',
                  lineHeight: 1.5,
                }}
              >
                自动过滤异常/超时线路，优先按延迟升序分配未绑定健康节点；下方留空则从全部代理池自动择优（当前健康{' '}
                <strong style={{ color: 'var(--luma-success)' }}>{healthyCount}</strong> 条
                {failedCount > 0 ? (
                  <>
                    ，自动跳过 <strong style={{ color: 'var(--luma-danger)' }}>{failedCount}</strong> 条异常线路
                  </>
                ) : null}
                ）。
              </div>
            )}
          </div>
        )}
        <Select
          mode={profileIds.length > 1 && assignStrategy !== 'fixed' ? 'multiple' : undefined}
          showSearch
          allowClear
          data-testid="assign-proxy-select"
          style={{ width: '100%' }}
          placeholder={
            profileIds.length > 1 && assignStrategy === 'fastest_healthy'
              ? '可选：限定候选线路子集（留空则自动从全部代理池择优）'
              : '从代理 IP 库选择线路'
          }
          value={
            profileIds.length > 1 && assignStrategy !== 'fixed'
              ? selectedRouteIds
              : selectedRouteIds[0]
          }
          onChange={(v) => setSelectedRouteIds(Array.isArray(v) ? v : v ? [v] : [])}
          options={routes.map((r) => ({
            value: r.id,
            label: `${r.name} · ${r.addressDisplay}${
              r.lastError
                ? ' [异常]'
                : r.lastLatencyMs !== null
                  ? ` [${r.lastLatencyMs}ms]`
                  : ''
            }${r.countryCode ? ` [${r.countryCode}]` : ''}`,
          }))}
        />
        {profileIds.length > 1 && assignStrategy !== 'fixed' && (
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
  const { message } = AntApp.useApp();
  const [batchProject, setBatchProject] = useState<string | undefined>(undefined);
  const [batchTags, setBatchTags] = useState<string[]>([]);
  const [batchTagMode, setBatchTagMode] = useState<TagPatchMode>('append');
  const [batchRuntime, setBatchRuntime] = useState<EngineFamily | undefined>(undefined);
  const [batchReroll, setBatchReroll] = useState(false);
  const [busy, setBusy] = useState(false);

  const handleSubmit = async () => {
    if (profileIds.length === 0) return;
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
      onClose();
      await onSuccess();
      message.success(`已批量更新 ${n} 个窗口配置`);
    } catch (e) {
      message.error(String(e));
    } finally {
      setBusy(false);
    }
  };

  return (
    <Modal
      title={`批量编辑 ${profileIds.length} 个窗口`}
      open
      transitionName=""
      onCancel={onClose}
      onOk={() => void handleSubmit()}
      confirmLoading={busy}
      okText="应用修改"
    >
      <Space direction="vertical" style={{ width: '100%' }} size={12}>
        <div>
          <div style={{ marginBottom: 4, fontSize: 12.5 }}>移动至项目</div>
          <Select
            allowClear
            data-testid="batch-project-select"
            style={{ width: '100%' }}
            placeholder="保持原项目不变"
            value={batchProject}
            onChange={setBatchProject}
            options={projects.map((pr) => ({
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
              data-testid="batch-tags-select"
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
  );
};
