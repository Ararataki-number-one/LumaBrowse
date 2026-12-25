import React, { useMemo, useState } from 'react';
import { Alert, App as AntApp, Button, Input, Modal, Select, Space, Tag } from 'antd';
import { ArrowRightLeft, CheckCircle2, ShieldCheck } from 'lucide-react';
import { api } from '../api/client';
import type { CookieTransferReport, ProfileView, RunningSessionView } from '../api/types';
import { formatProfileCode } from '../theme/tokens';

export interface CookieTransferModalProps {
  sourceProfile: ProfileView;
  allProfiles: ProfileView[];
  runningMap: Map<number, RunningSessionView>;
  initialDomainFilter?: string;
  onClose: () => void;
  onTransferred?: (report: CookieTransferReport) => void;
}

export const CookieTransferModal: React.FC<CookieTransferModalProps> = ({
  sourceProfile,
  allProfiles,
  runningMap,
  initialDomainFilter = '',
  onClose,
  onTransferred,
}) => {
  const { message } = AntApp.useApp();
  const [targetIds, setTargetIds] = useState<number[]>([]);
  const [domainFilter, setDomainFilter] = useState(initialDomainFilter);
  const [busy, setBusy] = useState(false);
  const [result, setResult] = useState<CookieTransferReport | null>(null);

  const sourceRunning = runningMap.has(sourceProfile.id);

  const targetOptions = useMemo(
    () =>
      allProfiles
        .filter((p) => p.trashed === 0 && !p.archived && p.id !== sourceProfile.id)
        .map((p) => ({
          value: p.id,
          label: `${formatProfileCode(p.id)} · ${p.config.name}${runningMap.has(p.id) ? ' (运行中)' : ''}`,
        })),
    [allProfiles, runningMap, sourceProfile.id]
  );

  const handleConfirm = async () => {
    if (targetIds.length === 0) {
      message.warning('请至少选择一个目标窗口');
      return;
    }
    setBusy(true);
    try {
      const rep = await api.copyCookiesBetweenProfiles(
        sourceProfile.id,
        targetIds,
        domainFilter.trim() || undefined
      );
      setResult(rep);
      onTransferred?.(rep);
      message.success(
        `跨窗同步完成：已将 ${rep.matchedCount} 条 Cookie 同步至 ${rep.targetIds.length} 个窗口（实时 ${rep.liveSyncedTargets} / 离线暂存 ${rep.queuedOfflineTargets}）`
      );
    } catch (e) {
      message.error(String(e));
    } finally {
      setBusy(false);
    }
  };

  return (
    <Modal
      open
      transitionName=""
      width={540}
      onCancel={onClose}
      footer={
        <Space>
          <Button onClick={onClose}>{result ? '关闭' : '取消'}</Button>
          <Button
            type="primary"
            data-testid="cookie-transfer-submit-btn"
            loading={busy}
            disabled={targetIds.length === 0}
            onClick={() => void handleConfirm()}
          >
            {result ? '再次同步' : '开始跨窗同步'}
          </Button>
        </Space>
      }
      title={
        <span style={{ display: 'inline-flex', alignItems: 'center', gap: 8 }}>
          <ArrowRightLeft size={16} color="var(--luma-accent)" />
          <span>跨窗同步 Cookie</span>
          <Tag className="tabular-nums" style={{ margin: 0, fontSize: 11.5 }}>
            源：{formatProfileCode(sourceProfile.id)} · {sourceProfile.config.name}
          </Tag>
        </span>
      }
    >
      <Space
        direction="vertical"
        style={{ width: '100%' }}
        size={12}
        data-testid="cookie-transfer-modal"
      >
        <Alert
          type={sourceRunning ? 'info' : 'warning'}
          showIcon
          icon={<ShieldCheck size={15} />}
          style={{ borderRadius: 8 }}
          message={
            sourceRunning
              ? '源窗口运行中：将直接通过本地 CDP 实时读取最新 Cookie，零明文回传前端。'
              : '源窗口当前未运行：将读取其离线 DPAPI 暂存队列（若为空请先打开源窗口再同步）。'
          }
        />

        <div>
          <div style={{ fontSize: 12.5, fontWeight: 600, marginBottom: 5 }}>
            目标窗口（支持多选：运行中实时 CDP 注入，离线自动 DPAPI 加密暂存）
          </div>
          <Select
            mode="multiple"
            allowClear
            showSearch
            optionFilterProp="label"
            style={{ width: '100%' }}
            data-testid="cookie-transfer-targets-select"
            placeholder="搜索并选择要接收 Cookie 的目标窗口..."
            value={targetIds}
            onChange={(vals) => {
              setTargetIds(vals);
              setResult(null);
            }}
            options={targetOptions}
            maxTagCount="responsive"
          />
        </div>

        <div>
          <div style={{ fontSize: 12.5, fontWeight: 600, marginBottom: 5 }}>
            按域名精准筛选（可选，留空同步源窗口全部域名）
          </div>
          <Input
            allowClear
            data-testid="cookie-transfer-domain-input"
            placeholder="多个域名用逗号分隔，例如：amazon.co.jp, shop.test, 127.0.0.1/vip"
            value={domainFilter}
            onChange={(e) => {
              setDomainFilter(e.target.value);
              setResult(null);
            }}
          />
          <div style={{ fontSize: 11.5, color: 'var(--luma-text-muted)', marginTop: 4 }}>
            全程仅在本地 Rust 内存与回环 CDP 之间传输，Cookie 明文绝不落日志、不进 DOM。
          </div>
        </div>

        {result && (
          <div
            className="luma-fp-audit-card ok"
            data-testid="cookie-transfer-result"
            style={{
              marginBottom: 0,
              display: 'flex',
              flexDirection: 'column',
              gap: 6,
              fontSize: 12.5,
            }}
          >
            <div style={{ display: 'flex', alignItems: 'center', gap: 6, fontWeight: 600 }}>
              <CheckCircle2 size={15} color="#16a34a" />
              <span>
                已安全同步 {result.matchedCount} / {result.totalSourceCookies} 条匹配 Cookie
              </span>
            </div>
            <div style={{ display: 'flex', flexWrap: 'wrap', gap: 6 }}>
              <Tag color="green" className="tabular-nums" style={{ margin: 0 }}>
                实时 CDP 注入：{result.liveSyncedTargets} 个窗口
              </Tag>
              <Tag color="blue" className="tabular-nums" style={{ margin: 0 }}>
                离线 DPAPI 暂存：{result.queuedOfflineTargets} 个窗口
              </Tag>
              {result.domainFilters.length > 0 && (
                <Tag style={{ margin: 0 }}>
                  筛选：{result.domainFilters.join(', ')}
                </Tag>
              )}
            </div>
          </div>
        )}
      </Space>
    </Modal>
  );
};
