import React, { useMemo, useState } from 'react';
import { App as AntApp, Button, Input, InputNumber, Modal, Select, Space, Switch, Tag } from 'antd';
import { CopyPlus } from 'lucide-react';
import { api } from '../api/client';
import type { ProfileView, RouteView } from '../api/types';
import { formatProfileCode } from '../theme/tokens';

interface BatchCloneModalProps {
  sourceProfile: ProfileView | null;
  routes: RouteView[];
  profiles: ProfileView[];
  onClose: () => void;
  onSuccess: () => Promise<void>;
}

export const BatchCloneModal: React.FC<BatchCloneModalProps> = ({
  sourceProfile,
  routes,
  profiles,
  onClose,
  onSuccess,
}) => {
  const { message } = AntApp.useApp();
  const [count, setCount] = useState<number>(5);
  const [startIndex, setStartIndex] = useState<number>(1);
  const [namePrefix, setNamePrefix] = useState<string>(
    sourceProfile ? `${sourceProfile.config.name} 衍生` : '衍生窗口'
  );
  const [uniqueFingerprints, setUniqueFingerprints] = useState<boolean>(true);
  const [proxyGroup, setProxyGroup] = useState<string>('');
  const [uniqueProxyOnly, setUniqueProxyOnly] = useState<boolean>(true);
  const [fastestHealthyOnly, setFastestHealthyOnly] = useState<boolean>(true);
  const [busy, setBusy] = useState(false);

  const boundDisplays = useMemo(() => {
    const s = new Set<string>();
    for (const p of profiles) {
      if (p.trashed === 0 && !p.archived && p.proxyDisplay) {
        s.add(p.proxyDisplay);
      }
    }
    return s;
  }, [profiles]);

  const proxyGroupOptions = useMemo(() => {
    const groups = new Map<string, { total: number; free: number }>();
    let allFree = 0;
    let ungroupedTotal = 0;
    let ungroupedFree = 0;
    for (const r of routes) {
      const isFree = !boundDisplays.has(r.addressDisplay);
      if (isFree) allFree += 1;
      const g = (r.group || '').trim();
      if (!g) {
        ungroupedTotal += 1;
        if (isFree) ungroupedFree += 1;
      } else {
        const cur = groups.get(g) || { total: 0, free: 0 };
        cur.total += 1;
        if (isFree) cur.free += 1;
        groups.set(g, cur);
      }
    }
    const opts: Array<{ value: string; label: string }> = [
      { value: '', label: '不自动分配（沿用母版代理配置）' },
    ];
    if (routes.length > 0) {
      opts.push({
        value: '__all__',
        label: `全部代理池（共 ${routes.length} 条 · 未分配 ${allFree} 条）`,
      });
    }
    if (ungroupedTotal > 0) {
      opts.push({
        value: '__ungrouped__',
        label: `未分组代理（共 ${ungroupedTotal} 条 · 未分配 ${ungroupedFree} 条）`,
      });
    }
    for (const [g, st] of Array.from(groups.entries()).sort((a, b) => a[0].localeCompare(b[0]))) {
      opts.push({
        value: g,
        label: `${g}（共 ${st.total} 条 · 未分配 ${st.free} 条）`,
      });
    }
    return opts;
  }, [boundDisplays, routes]);

  const previewNames = useMemo(() => {
    const prefix = (namePrefix.trim() || sourceProfile?.config.name || '衍生窗口').slice(0, 32);
    const n = Math.max(1, Math.min(100, count || 1));
    const list: string[] = [];
    for (let i = 0; i < Math.min(n, 3); i++) {
      list.push(`${prefix} ${String((startIndex || 1) + i).padStart(2, '0')}`);
    }
    if (n > 3) {
      list.push(`… ${prefix} ${String((startIndex || 1) + n - 1).padStart(2, '0')}`);
    }
    return list;
  }, [count, namePrefix, sourceProfile?.config.name, startIndex]);

  const handleSubmit = async () => {
    if (!sourceProfile) return;
    setBusy(true);
    try {
      const created = await api.batchCloneProfile({
        sourceId: sourceProfile.id,
        count: Math.max(1, Math.min(100, count || 1)),
        namePrefix: namePrefix.trim() || sourceProfile.config.name,
        startIndex: Math.max(1, startIndex || 1),
        uniqueFingerprints,
        proxyGroup: proxyGroup || null,
        uniqueProxyOnly,
        fastestHealthyOnly,
      });
      await onSuccess();
      message.success(`已从「${sourceProfile.config.name}」批量衍生克隆 ${created?.length ?? count} 个独立窗口`);
      onClose();
    } catch (e) {
      message.error(String(e));
    } finally {
      setBusy(false);
    }
  };

  return (
    <Modal
      open={Boolean(sourceProfile)}
      transitionName=""
      width={540}
      onCancel={onClose}
      title={
        <span style={{ display: 'inline-flex', alignItems: 'center', gap: 8 }}>
          <CopyPlus size={16} color="var(--luma-accent)" />
          <span>批量衍生克隆窗口</span>
        </span>
      }
      footer={
        <Space>
          <Button onClick={onClose}>取消</Button>
          <Button
            type="primary"
            data-testid="batch-clone-submit-btn"
            loading={busy}
            onClick={() => void handleSubmit()}
          >
            {busy ? '正在生成...' : `立即衍生 (${Math.max(1, Math.min(100, count || 1))} 个)`}
          </Button>
        </Space>
      }
    >
      {sourceProfile && (
        <div
          data-testid="batch-clone-modal"
          style={{ display: 'flex', flexDirection: 'column', gap: 12, paddingTop: 4 }}
        >
          <div
            className="luma-subtle-box"
            style={{
              padding: '9px 12px',
              display: 'flex',
              alignItems: 'center',
              justifyContent: 'space-between',
              gap: 8,
              flexWrap: 'wrap',
              fontSize: 12.5,
            }}
          >
            <span>
              源母版：
              <strong className="tabular-nums" style={{ color: 'var(--luma-accent)', marginInline: 4 }}>
                {formatProfileCode(sourceProfile.id)}
              </strong>
              <strong>{sourceProfile.config.name}</strong>
            </span>
            <Space size={4}>
              <Tag style={{ margin: 0, fontSize: 11 }}>
                {sourceProfile.config.group || '默认项目'}
              </Tag>
              <Tag color="blue" style={{ margin: 0, fontSize: 11 }}>
                继承书签 {sourceProfile.bookmarksCount} / 扩展 {sourceProfile.config.extensionIds.length}
              </Tag>
            </Space>
          </div>

          <div style={{ display: 'grid', gridTemplateColumns: '1fr 110px 110px', gap: 10 }}>
            <div>
              <div style={{ fontSize: 12, fontWeight: 500, marginBottom: 4 }}>衍生名称前缀</div>
              <Input
                data-testid="batch-clone-prefix"
                value={namePrefix}
                onChange={(e) => setNamePrefix(e.target.value)}
                placeholder="例如：Amazon JP 衍生"
              />
            </div>
            <div>
              <div style={{ fontSize: 12, fontWeight: 500, marginBottom: 4 }}>衍生数量</div>
              <InputNumber
                data-testid="batch-clone-count"
                min={1}
                max={100}
                style={{ width: '100%' }}
                value={count}
                onChange={(v) => setCount(Number(v) || 1)}
              />
            </div>
            <div>
              <div style={{ fontSize: 12, fontWeight: 500, marginBottom: 4 }}>起始序号</div>
              <InputNumber
                data-testid="batch-clone-start"
                min={1}
                max={9999}
                style={{ width: '100%' }}
                value={startIndex}
                onChange={(v) => setStartIndex(Number(v) || 1)}
              />
            </div>
          </div>

          <div style={{ display: 'flex', alignItems: 'center', gap: 6, flexWrap: 'wrap', fontSize: 12 }}>
            <span style={{ color: 'var(--luma-text-muted)' }}>命名预览：</span>
            {previewNames.map((n) => (
              <Tag key={n} style={{ margin: 0 }}>
                {n}
              </Tag>
            ))}
          </div>

          <div
            className="luma-subtle-box"
            style={{
              padding: '10px 12px',
              display: 'flex',
              alignItems: 'center',
              justifyContent: 'space-between',
              gap: 10,
            }}
          >
            <div>
              <div style={{ fontWeight: 550, fontSize: 12.5 }}>为每个衍生窗口生成独立 46 项指纹（推荐）</div>
              <div style={{ fontSize: 11.5, color: 'var(--luma-text-muted)' }}>
                确保 Seed / MAC / 设备名两两互异，并自动对齐当前激活 Chromium 主版本
              </div>
            </div>
            <Switch
              data-testid="batch-clone-unique-fp"
              checked={uniqueFingerprints}
              onChange={setUniqueFingerprints}
            />
          </div>

          <div>
            <div style={{ fontSize: 12, fontWeight: 500, marginBottom: 5 }}>
              代理池自动分配分组（可选）
            </div>
            <Select
              data-testid="batch-clone-proxy-group"
              style={{ width: '100%' }}
              value={proxyGroup}
              onChange={setProxyGroup}
              options={proxyGroupOptions}
            />
          </div>

          {proxyGroup && (
            <Space direction="vertical" style={{ width: '100%' }} size={8}>
              <div
                style={{
                  display: 'flex',
                  alignItems: 'center',
                  justifyContent: 'space-between',
                  fontSize: 12.5,
                }}
              >
                <span style={{ color: 'var(--luma-text-secondary)' }}>
                  仅从未分配的独享代理挑选（杜绝多号误撞同 IP）
                </span>
                <Switch
                  size="small"
                  data-testid="batch-clone-unique-proxy"
                  checked={uniqueProxyOnly}
                  onChange={setUniqueProxyOnly}
                />
              </div>
              <div
                style={{
                  display: 'flex',
                  alignItems: 'center',
                  justifyContent: 'space-between',
                  fontSize: 12.5,
                }}
              >
                <span style={{ color: 'var(--luma-text-secondary)' }}>
                  智能优先最快健康代理（自动跳过异常/超时线路）
                </span>
                <Switch
                  size="small"
                  data-testid="batch-clone-fastest-healthy"
                  checked={fastestHealthyOnly}
                  onChange={setFastestHealthyOnly}
                />
              </div>
            </Space>
          )}
        </div>
      )}
    </Modal>
  );
};
