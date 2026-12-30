import { useRequests } from '../runtime/useRequests';
import React, { useMemo, useState } from 'react';
import { CopyPlus } from 'lucide-react';
import { api } from '../api/client';
import type { ProfileView, RouteView } from '../api/types';
import { formatProfileCode } from '../theme/tokens';
import { Badge, Button, Dialog, Input, Select, Switch, toast } from './ui';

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
  const [count, setCount] = useState<number>(5);
  const [startIndex, setStartIndex] = useState<number>(1);
  const [namePrefix, setNamePrefix] = useState<string>(
    sourceProfile ? `${sourceProfile.config.name} 衍生` : '衍生窗口'
  );
  const [uniqueFingerprints, setUniqueFingerprints] = useState<boolean>(true);
  const [proxyGroup, setProxyGroup] = useState<string>('');
  const [uniqueProxyOnly, setUniqueProxyOnly] = useState<boolean>(true);
  const [fastestHealthyOnly, setFastestHealthyOnly] = useState<boolean>(true);
  const writes = useRequests();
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
    if (busy) return;
    const current = writes.begin();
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
      toast.success(
        `已从「${sourceProfile.config.name}」批量衍生克隆 ${created?.length ?? count} 个独立窗口`
      );
      if (current()) onClose();
    } catch (e) {
      toast.error(String(e));
    } finally {
      setBusy(false);
    }
  };

  return (
    <Dialog
      open={Boolean(sourceProfile)}
      onOpenChange={(open) => {
        if (!open) onClose();
      }}
      width={540}
      data-testid="batch-clone-modal"
      title={
        <span className="inline-flex items-center gap-2">
          <CopyPlus className="h-4 w-4 text-accent" />
          <span>批量衍生克隆窗口</span>
        </span>
      }
      footer={
        <>
          <Button variant="outline" onClick={onClose}>
            取消
          </Button>
          <Button
            variant="primary"
            data-testid="batch-clone-submit-btn"
            loading={busy}
            onClick={() => void handleSubmit()}
          >
            {busy ? '正在生成...' : `立即衍生 (${Math.max(1, Math.min(100, count || 1))} 个)`}
          </Button>
        </>
      }
    >
      {sourceProfile && (
        <div className="flex flex-col gap-3">
          <div className="flex flex-wrap items-center justify-between gap-2 rounded-[9px] bg-subtle border border-hairline px-3 py-2 text-[12.5px]">
            <span>
              源母版：
              <strong className="tabular-nums text-accent mx-1">
                {formatProfileCode(sourceProfile.id)}
              </strong>
              <strong>{sourceProfile.config.name}</strong>
            </span>
            <div className="flex items-center gap-1.5">
              <Badge>{sourceProfile.config.group || '默认项目'}</Badge>
              <Badge variant="accent">
                继承书签 {sourceProfile.bookmarksCount} / 扩展{' '}
                {sourceProfile.config.extensionIds.length}
              </Badge>
            </div>
          </div>

          <div className="grid grid-cols-[1fr_104px_104px] gap-2.5">
            <div>
              <label className="mb-1 block text-[12px] font-medium text-ink-secondary">
                衍生名称前缀
              </label>
              <Input
                data-testid="batch-clone-prefix"
                value={namePrefix}
                onChange={(e) => setNamePrefix(e.target.value)}
                placeholder="例如：Amazon JP 衍生"
              />
            </div>
            <div>
              <label className="mb-1 block text-[12px] font-medium text-ink-secondary">
                衍生数量
              </label>
              <Input
                type="number"
                min={1}
                max={100}
                data-testid="batch-clone-count"
                className="tabular-nums"
                value={String(count)}
                onChange={(e) => setCount(Math.max(1, Math.min(100, Number(e.target.value) || 1)))}
              />
            </div>
            <div>
              <label className="mb-1 block text-[12px] font-medium text-ink-secondary">
                起始序号
              </label>
              <Input
                type="number"
                min={1}
                max={9999}
                data-testid="batch-clone-start"
                className="tabular-nums"
                value={String(startIndex)}
                onChange={(e) =>
                  setStartIndex(Math.max(1, Math.min(9999, Number(e.target.value) || 1)))
                }
              />
            </div>
          </div>

          <div className="flex flex-wrap items-center gap-1.5 text-[12px]">
            <span className="text-ink-muted">命名预览：</span>
            {previewNames.map((n) => (
              <Badge key={n}>{n}</Badge>
            ))}
          </div>

          <div className="flex items-center justify-between gap-3 rounded-[9px] bg-subtle border border-hairline px-3 py-2.5">
            <div>
              <div className="text-[12.5px] font-medium text-ink">
                为每个衍生窗口生成独立 46 项指纹（推荐）
              </div>
              <div className="text-[11.5px] text-ink-muted mt-0.5">
                确保 Seed / MAC / 设备名两两互异，并自动对齐当前激活 Chromium 主版本
              </div>
            </div>
            <Switch
              aria-label="生成独立指纹"
              data-testid="batch-clone-unique-fp"
              checked={uniqueFingerprints}
              onCheckedChange={setUniqueFingerprints}
            />
          </div>

          <div>
            <div className="mb-1.5 text-[12px] font-medium text-ink-secondary">
              代理池自动分配分组（可选）
            </div>
            <Select
              className="w-full"
              data-testid="batch-clone-proxy-group"
              value={proxyGroup}
              onValueChange={(v) => setProxyGroup(v ?? '')}
              options={proxyGroupOptions}
            />
          </div>

          {proxyGroup && (
            <div className="flex flex-col gap-2 rounded-[9px] bg-subtle/60 border border-hairline p-3 text-[12.5px]">
              <div className="flex items-center justify-between gap-2">
                <span className="text-ink-secondary">
                  仅从未分配的独享代理挑选（杜绝多号误撞同 IP）
                </span>
                <Switch
                  size="sm"
                  aria-label="仅从未分配代理挑选"
                  data-testid="batch-clone-unique-proxy"
                  checked={uniqueProxyOnly}
                  onCheckedChange={setUniqueProxyOnly}
                />
              </div>
              <div className="flex items-center justify-between gap-2">
                <span className="text-ink-secondary">
                  智能优先最快健康代理（自动跳过异常/超时线路）
                </span>
                <Switch
                  size="sm"
                  aria-label="智能优先最快健康代理"
                  data-testid="batch-clone-fastest-healthy"
                  checked={fastestHealthyOnly}
                  onCheckedChange={setFastestHealthyOnly}
                />
              </div>
            </div>
          )}
        </div>
      )}
    </Dialog>
  );
};
