import { useRequests } from '../runtime/useRequests';
import React, { useMemo, useState } from 'react';
import { ArrowRightLeft, CheckCircle2, Search, ShieldCheck, X } from 'lucide-react';
import { api } from '../api/client';
import type { CookieTransferReport, ProfileView, RunningSessionView } from '../api/types';
import { cn } from '../lib/cn';
import { formatProfileCode } from '../theme/tokens';
import { Badge, Button, Checkbox, Dialog, Input, toast } from './ui';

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
  const [targetIds, setTargetIds] = useState<number[]>([]);
  const [targetSearch, setTargetSearch] = useState('');
  const [domainFilter, setDomainFilter] = useState(initialDomainFilter);
  const [busy, setBusy] = useState(false);
  const [result, setResult] = useState<CookieTransferReport | null>(null);

  const changes = useRequests(sourceProfile.id, targetIds, domainFilter);
  const sourceRunning = runningMap.has(sourceProfile.id);

  const targetOptions = useMemo(
    () =>
      allProfiles
        .filter((p) => p.trashed === 0 && !p.archived && p.id !== sourceProfile.id)
        .map((p) => ({
          id: p.id,
          running: runningMap.has(p.id),
          code: formatProfileCode(p.id),
          name: p.config.name,
          label: `${formatProfileCode(p.id)} · ${p.config.name}${runningMap.has(p.id) ? ' (运行中)' : ''}`,
        })),
    [allProfiles, runningMap, sourceProfile.id]
  );

  const filteredTargets = useMemo(() => {
    const q = targetSearch.trim().toLowerCase();
    if (!q) return targetOptions;
    return targetOptions.filter((t) => t.label.toLowerCase().includes(q));
  }, [targetOptions, targetSearch]);

  const toggleTarget = (id: number) => {
    setResult(null);
    setTargetIds((prev) => (prev.includes(id) ? prev.filter((x) => x !== id) : [...prev, id]));
  };

  const handleConfirm = async () => {
    if (targetIds.length === 0) {
      toast.warning('请至少选择一个目标窗口');
      return;
    }
    if (busy) return;
    const active = new Set(allProfiles.filter((p) => !p.trashed && !p.archived).map((p) => p.id));
    if (!active.has(sourceProfile.id) || targetIds.some((id) => !active.has(id) || id === sourceProfile.id)) {
      toast.warning('源窗口或目标窗口已变更，请重新选择');
      return;
    }
    const current = changes.begin();
    setBusy(true);
    try {
      const rep = await api.copyCookiesBetweenProfiles(
        sourceProfile.id,
        targetIds,
        domainFilter.trim() || undefined
      );
      if (current()) setResult(rep);
      onTransferred?.(rep);
      toast.success(
        `跨窗同步完成：已将 ${rep.matchedCount} 条 Cookie 同步至 ${rep.targetIds.length} 个窗口（实时 ${rep.liveSyncedTargets} / 离线暂存 ${rep.queuedOfflineTargets}）`
      );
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
      data-testid="cookie-transfer-modal"
      title={
        <span className="inline-flex flex-wrap items-center gap-2">
          <ArrowRightLeft className="h-4 w-4 text-accent shrink-0" />
          <span>跨窗同步 Cookie</span>
          <Badge className="tabular-nums">
            源：{formatProfileCode(sourceProfile.id)} · {sourceProfile.config.name}
          </Badge>
        </span>
      }
      footer={
        <>
          <Button variant="outline" onClick={onClose}>
            {result ? '关闭' : '取消'}
          </Button>
          <Button
            variant="primary"
            data-testid="cookie-transfer-submit-btn"
            loading={busy}
            disabled={targetIds.length === 0}
            onClick={() => void handleConfirm()}
          >
            {result ? '再次同步' : `开始跨窗同步${targetIds.length > 0 ? ` (${targetIds.length})` : ''}`}
          </Button>
        </>
      }
    >
      <div className="flex flex-col gap-3.5">
        <div
          className={cn(
            'flex items-start gap-2.5 rounded-[10px] border px-3 py-2.5 text-[12px] leading-relaxed',
            sourceRunning
              ? 'bg-accent-soft/60 border-accent/25 text-ink'
              : 'bg-warning-soft border-warning/25 text-ink'
          )}
        >
          <ShieldCheck
            className={cn(
              'h-4 w-4 shrink-0 mt-0.5',
              sourceRunning ? 'text-accent' : 'text-warning'
            )}
          />
          <span>
            {sourceRunning
              ? '源窗口运行中：将直接通过本地 CDP 实时读取最新 Cookie，零明文回传前端。'
              : '源窗口当前未运行：将读取其离线 DPAPI 暂存队列（若为空请先打开源窗口再同步）。'}
          </span>
        </div>

        <div className="flex flex-col gap-1.5">
          <div className="flex items-center justify-between gap-2">
            <span className="text-[12.5px] font-semibold text-ink">
              目标窗口（运行中实时 CDP 注入，离线自动 DPAPI 加密暂存）
            </span>
            {targetIds.length > 0 && (
              <button
                type="button"
                onClick={() => {
                  setTargetIds([]);
                  setResult(null);
                }}
                className="text-[11.5px] text-ink-muted hover:text-ink cursor-pointer"
              >
                清空已选 ({targetIds.length})
              </button>
            )}
          </div>

          <div
            data-testid="cookie-transfer-targets-select"
            className="rounded-[10px] border border-hairline bg-subtle/60 p-2 flex flex-col gap-2"
          >
            <Input
              size="sm"
              clearable
              leading={<Search className="h-3.5 w-3.5" />}
              placeholder="搜索目标窗口编号或名称..."
              value={targetSearch}
              onChange={(e) => setTargetSearch(e.target.value)}
            />

            {targetIds.length > 0 && (
              <div className="flex flex-wrap gap-1">
                {targetIds.map((id) => {
                  const found = targetOptions.find((t) => t.id === id);
                  if (!found) return null;
                  return (
                    <span
                      key={id}
                      className="inline-flex items-center gap-1 rounded-[6px] bg-accent-soft border border-accent/25 px-1.5 py-0.5 text-[11px] font-medium text-accent"
                    >
                      <span className="tabular-nums">{found.code}</span>
                      <span className="max-w-[120px] truncate">{found.name}</span>
                      <button
                        type="button"
                        aria-label={`移除 ${found.name}`}
                        onClick={() => toggleTarget(id)}
                        className="hover:opacity-70 cursor-pointer"
                      >
                        <X className="h-2.5 w-2.5" />
                      </button>
                    </span>
                  );
                })}
              </div>
            )}

            <div className="max-h-[156px] overflow-y-auto flex flex-col gap-0.5">
              {filteredTargets.length === 0 ? (
                <div className="py-4 text-center text-[12px] text-ink-muted">没有可选目标窗口</div>
              ) : (
                filteredTargets.map((t) => {
                  const checked = targetIds.includes(t.id);
                  return (
                    <button
                      key={t.id}
                      type="button"
                      data-testid={`cookie-transfer-target-${t.id}`}
                      onClick={() => toggleTarget(t.id)}
                      className={cn(
                        'flex w-full items-center gap-2 rounded-[7px] px-2 py-1.5 text-left text-[12.5px] transition-colors cursor-pointer',
                        checked ? 'bg-accent-soft/70 text-ink' : 'hover:bg-hover text-ink'
                      )}
                    >
                      <Checkbox checked={checked} aria-label={t.label} />
                      <span className="tabular-nums text-[11.5px] font-semibold text-accent shrink-0">
                        {t.code}
                      </span>
                      <span className="flex-1 truncate font-medium">{t.name}</span>
                      {t.running && <Badge variant="success">运行中</Badge>}
                    </button>
                  );
                })
              )}
            </div>
          </div>
        </div>

        <div className="flex flex-col gap-1.5">
          <div className="text-[12.5px] font-semibold text-ink">
            按域名精准筛选（可选，留空同步源窗口全部域名）
          </div>
          <Input
            clearable
            data-testid="cookie-transfer-domain-input"
            placeholder="多个域名用逗号分隔，例如：amazon.co.jp, shop.test, 127.0.0.1/vip"
            value={domainFilter}
            onChange={(e) => {
              setDomainFilter(e.target.value);
              setResult(null);
            }}
          />
          <div className="text-[11.5px] text-ink-muted">
            全程仅在本地 Rust 内存与回环 CDP 之间传输，Cookie 明文绝不落日志、不进 DOM。
          </div>
        </div>

        {result && (
          <div
            data-testid="cookie-transfer-result"
            className="flex flex-col gap-2 rounded-[10px] border border-success/30 bg-success-soft p-3 text-[12.5px]"
          >
            <div className="flex items-center gap-1.5 font-semibold text-ink">
              <CheckCircle2 className="h-4 w-4 text-success shrink-0" />
              <span>
                已安全同步 {result.matchedCount} / {result.totalSourceCookies} 条匹配 Cookie
              </span>
            </div>
            <div className="flex flex-wrap gap-1.5">
              <Badge variant="success" className="tabular-nums">
                实时 CDP 注入：{result.liveSyncedTargets} 个窗口
              </Badge>
              <Badge variant="accent" className="tabular-nums">
                离线 DPAPI 暂存：{result.queuedOfflineTargets} 个窗口
              </Badge>
              {result.domainFilters.length > 0 && (
                <Badge>筛选：{result.domainFilters.join(', ')}</Badge>
              )}
            </div>
          </div>
        )}
      </div>
    </Dialog>
  );
};
