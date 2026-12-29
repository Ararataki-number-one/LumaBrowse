import React, { useCallback, useEffect, useRef, useState } from 'react';
import {
  Activity,
  ArrowLeft,
  ArrowRight,
  Eye,
  Monitor,
  Moon,
  Play,
  Plus,
  RefreshCw,
  Send,
  ShieldCheck,
  Square,
  Trash2,
} from 'lucide-react';
import { api } from '../api/client';
import {
  flagshipApi,
  type FleetAuditSummary,
  type GridWallTile,
  type RpaMacro,
  type RpaRunReport,
  type RpaStep,
  type SyncBroadcastAction,
  type SyncBroadcastReport,
} from '../api/flagshipClient';
import { cn } from '../lib/cn';
import { visibleInterval } from '../runtime/visibleInterval';
import { useAppStore } from '../store/useAppStore';
import { formatBytes, formatProfileCode } from '../theme/tokens';
import {
  Badge,
  Button,
  Checkbox,
  Input,
  SegmentedTabs,
  Select,
  Separator,
  Switch,
  toast,
} from '../components/ui';

type HubTab = 'grid-wall' | 'synchronizer' | 'rpa';

export const AutomationHubPage: React.FC = () => {
  const running = useAppStore((s) => s.bootstrap?.running ?? []);
  const profiles = useAppStore((s) => s.bootstrap?.profiles ?? []);
  const setObserverProfileId = useAppStore((s) => s.setObserverProfileId);
  const refreshState = useAppStore((s) => s.refreshState);

  const [tab, setTab] = useState<HubTab>('grid-wall');

  // Tab 1: AI Grid Wall
  const [tiles, setTiles] = useState<GridWallTile[]>([]);
  const [gridBusy, setGridBusy] = useState(false);
  const refreshingRef = useRef(false);
  const [autoRefreshGrid, setAutoRefreshGrid] = useState(false);

  // Tab 2: Multi-Window Synchronizer
  const [selectedIds, setSelectedIds] = useState<number[]>([]);
  const [humanize, setHumanize] = useState(true);
  const [syncUrl, setSyncUrl] = useState('https://example.com');
  const [syncClickSel, setSyncClickSel] = useState('');
  const [syncTypeSel, setSyncTypeSel] = useState('input');
  const [syncTypeText, setSyncTypeText] = useState('');
  const [splitLines, setSplitLines] = useState(false);
  const [syncBusy, setSyncBusy] = useState(false);
  const [syncReport, setSyncReport] = useState<SyncBroadcastReport | null>(null);

  // Tab 3: Lightweight RPA Macros
  const [macros, setMacros] = useState<RpaMacro[]>([]);
  const [macroName, setMacroName] = useState('');
  const [macroDesc, setMacroDesc] = useState('');
  const [stepKind, setStepKind] = useState<RpaStep['type']>('openUrl');
  const [stepVal1, setStepVal1] = useState('https://example.com');
  const [stepVal2, setStepVal2] = useState('');
  const [draftSteps, setDraftSteps] = useState<RpaStep[]>([]);
  const [staggerMs, setStaggerMs] = useState('250');
  const [rpaBusy, setRpaBusy] = useState(false);
  const [rpaReport, setRpaReport] = useState<RpaRunReport | null>(null);
  const [fleetAudit, setFleetAudit] = useState<FleetAuditSummary | null>(null);
  const [fleetBusy, setFleetBusy] = useState(false);
  const [hibAllBusy, setHibAllBusy] = useState(false);

  const controllableRunning = running.filter((r) => Boolean(r.cdpPort || r.webdriverPort));

  const loadFleetAudit = useCallback(async () => {
    try {
      const rep = await flagshipApi.auditFleet();
      setFleetAudit(rep);
    } catch {
      // ignore
    }
  }, []);

  const handleFleetFixAll = useCallback(async () => {
    setFleetBusy(true);
    try {
      const rep = await flagshipApi.fixAllProfiles();
      setFleetAudit(rep.summary);
      if (rep.fixedProfiles > 0) {
        toast.success(
          `全库一键修复完成：修正 ${rep.fixedProfiles} 个窗口（均分 ${rep.beforeAverageScore} → ${rep.afterAverageScore}，已自动创建 ${rep.snapshotsCreated} 份保护快照）`
        );
        void refreshState();
      } else {
        toast.info(`全库 ${rep.summary.totalProfiles} 个窗口均已处于最佳防关联状态`);
      }
    } catch (e) {
      toast.error(String(e));
    } finally {
      setFleetBusy(false);
    }
  }, [refreshState]);

  const handleHibernateAll = useCallback(async () => {
    setHibAllBusy(true);
    try {
      const items = await flagshipApi.hibernateAll('hub-all');
      toast.success(`已一键休眠 ${items.length} 个运行中窗口并释放内存`);
      void refreshState();
      setTiles([]);
    } catch (e) {
      toast.error(String(e));
    } finally {
      setHibAllBusy(false);
    }
  }, [refreshState]);

  const refreshGrid = useCallback(async () => {
    if (running.length === 0) {
      setTiles([]);
      return;
    }
    if (refreshingRef.current || document.hidden || !document.hasFocus()) return;
    refreshingRef.current = true;
    setGridBusy(true);
    try {
      const list = await flagshipApi.captureGridWall();
      setTiles(list || []);
    } catch (e) {
      toast.error(String(e));
    } finally {
      refreshingRef.current = false;
      setGridBusy(false);
    }
  }, [running.length]);

  const loadMacros = useCallback(async () => {
    try {
      const list = await flagshipApi.listMacros();
      setMacros(list || []);
    } catch {
      // ignore
    }
  }, []);

  useEffect(() => {
    void loadMacros();
    void loadFleetAudit();
  }, [loadMacros, loadFleetAudit]);

  useEffect(() => {
    if (tab === 'grid-wall') {
      void refreshGrid();
    }
  }, [tab, refreshGrid]);

  useEffect(() => {
    if (!autoRefreshGrid || tab !== 'grid-wall') return;
    return visibleInterval(() => void refreshGrid(), 3500);
  }, [autoRefreshGrid, tab, refreshGrid]);

  useEffect(() => {
    const validIds = new Set(controllableRunning.map((r) => r.profileId));
    setSelectedIds((prev) => {
      const kept = prev.filter((id) => validIds.has(id));
      return kept.length > 0 ? kept : controllableRunning.map((r) => r.profileId);
    });
  }, [running.length]);

  const toggleSelect = (id: number) => {
    setSelectedIds((prev) => (prev.includes(id) ? prev.filter((x) => x !== id) : [...prev, id]));
  };

  const runSync = async (action: SyncBroadcastAction) => {
    if (selectedIds.length === 0) {
      toast.warning('请先勾选至少 1 个运行中的窗口');
      return;
    }
    setSyncBusy(true);
    try {
      const rep = await flagshipApi.syncBroadcast(selectedIds, action, humanize);
      setSyncReport(rep);
      toast.success(`群控完成：${rep.succeeded}/${rep.total} 成功（耗时 ${rep.elapsedMs}ms）`);
    } catch (e) {
      toast.error(String(e));
    } finally {
      setSyncBusy(false);
    }
  };

  const addDraftStep = () => {
    const v1 = stepVal1.trim();
    const v2 = stepVal2.trim();
    if (stepKind === 'openUrl') {
      if (!v1) return;
      setDraftSteps((prev) => [...prev, { type: 'openUrl', url: v1, waitMs: 500 }]);
    } else if (stepKind === 'wait') {
      if (!v1) return;
      setDraftSteps((prev) => [...prev, { type: 'wait', selector: v1, timeoutMs: 8000 }]);
    } else if (stepKind === 'click') {
      if (!v1) return;
      setDraftSteps((prev) => [...prev, { type: 'click', selector: v1 }]);
    } else if (stepKind === 'type') {
      if (!v1) return;
      setDraftSteps((prev) => [
        ...prev,
        { type: 'type', selector: v1, text: v2, clear: true, pressEnter: false },
      ]);
    } else if (stepKind === 'eval') {
      if (!v1) return;
      setDraftSteps((prev) => [...prev, { type: 'eval', expression: v1 }]);
    } else if (stepKind === 'sleep') {
      const ms = Math.max(100, Number(v1) || 1000);
      setDraftSteps((prev) => [...prev, { type: 'sleep', ms }]);
    }
    setStepVal2('');
  };

  const handleSaveMacro = async () => {
    if (!macroName.trim() || draftSteps.length === 0) {
      toast.warning('请填写宏名称并至少添加 1 个步骤');
      return;
    }
    try {
      await flagshipApi.saveMacro({
        id: '',
        name: macroName.trim(),
        description: macroDesc.trim(),
        steps: draftSteps,
        updatedAt: 0,
      });
      setMacroName('');
      setMacroDesc('');
      setDraftSteps([]);
      await loadMacros();
      toast.success('已保存 RPA 宏脚本');
    } catch (e) {
      toast.error(String(e));
    }
  };

  const handleRunMacro = async (macroId: string) => {
    if (selectedIds.length === 0) {
      toast.warning('请先在上方或同步器中勾选至少 1 个运行中窗口');
      return;
    }
    setRpaBusy(true);
    try {
      const rep = await flagshipApi.runMacro(macroId, selectedIds, Number(staggerMs) || 200);
      setRpaReport(rep);
      toast.success(`RPA 宏「${rep.macroName}」执行完毕：${rep.succeeded}/${rep.total} 成功`);
    } catch (e) {
      toast.error(String(e));
    } finally {
      setRpaBusy(false);
    }
  };

  return (
    <div
      data-testid="automation-hub-page"
      className="flex-1 min-h-0 overflow-y-auto px-5 py-4"
    >
      <div className="mx-auto flex max-w-[1140px] flex-col gap-4 pb-6">
        {/* Top Mode Switcher */}
        <div className="flex flex-wrap items-center justify-between gap-3 rounded-[12px] border border-hairline bg-canvas px-4 py-3">
          <div className="flex items-center gap-2">
            <Activity className="h-4 w-4 text-accent" />
            <span className="text-[14px] font-semibold text-ink">
              多窗群控、AI 监控墙与 RPA 自动化中心
            </span>
            <Badge variant={running.length > 0 ? 'success' : 'default'}>
              {running.length} 个运行中
            </Badge>
            {fleetAudit && (
              <Button
                size="xs"
                variant="outline"
                data-testid="hub-fleet-fix-btn"
                loading={fleetBusy}
                onClick={() => void handleFleetFixAll()}
              >
                <ShieldCheck className="h-3 w-3 text-success" />
                <span>
                  全库均分 {fleetAudit.averageScore}
                  {fleetAudit.needsFixCount > 0 ? ` · 修复 ${fleetAudit.needsFixCount} 窗` : ' · A+'}
                </span>
              </Button>
            )}
            {running.length > 0 && (
              <Button
                size="xs"
                variant="outline"
                data-testid="hub-hibernate-all-btn"
                loading={hibAllBusy}
                onClick={() => void handleHibernateAll()}
              >
                <Moon className="h-3 w-3" />
                <span>一键全员休眠</span>
              </Button>
            )}
          </div>
          <SegmentedTabs
            value={tab}
            onValueChange={(v) => setTab(v as HubTab)}
            items={[
              { value: 'grid-wall', label: 'AI 监控墙' },
              { value: 'synchronizer', label: '多窗群控同步器' },
              { value: 'rpa', label: 'RPA 宏与批量回放' },
            ]}
          />
        </div>

        {/* TAB 1: Multi-Window AI Grid Wall */}
        {tab === 'grid-wall' && (
          <section data-testid="ai-grid-wall-panel" className="flex flex-col gap-3">
            <div className="flex flex-wrap items-center justify-between gap-2">
              <span className="text-[12.5px] text-ink-secondary">
                同时俯瞰所有运行中的普通、AI 无头与隐形后台窗口（支持 Chromium CDP 与 Servo WebDriver），点击任意画面立即人工接管。
              </span>
              <div className="flex items-center gap-2">
                <label className="flex items-center gap-1.5 text-[12px] text-ink cursor-pointer">
                  <Switch
                    size="sm"
                    aria-label="自动刷新监控墙"
                    checked={autoRefreshGrid}
                    onCheckedChange={setAutoRefreshGrid}
                  />
                  <span>3.5s 自动刷新</span>
                </label>
                <Button
                  size="xs"
                  variant="outline"
                  data-testid="grid-wall-refresh-btn"
                  loading={gridBusy}
                  onClick={() => void refreshGrid()}
                >
                  <RefreshCw className="h-3 w-3" />
                  <span>刷新全部画面</span>
                </Button>
              </div>
            </div>

            {tiles.length === 0 ? (
              <div className="rounded-[12px] border border-hairline bg-canvas p-8 text-center text-[12.5px] text-ink-muted">
                当前没有运行中的浏览器窗口。先在「浏览器窗口」以普通、AI 无头或隐形后台模式启动任意窗口后，即可在此一屏监控全部实时画面。
              </div>
            ) : (
              <div className="grid grid-cols-1 md:grid-cols-2 gap-3">
                {tiles.map((tile) => {
                  const mime = tile.format === 'png' ? 'image/png' : 'image/jpeg';
                  return (
                    <div
                      key={tile.profileId}
                      data-testid={`grid-tile-${tile.profileId}`}
                      className="rounded-[12px] border border-hairline bg-canvas overflow-hidden flex flex-col"
                    >
                      <div className="flex items-center justify-between gap-2 border-b border-hairline bg-subtle/60 px-3 py-2">
                        <div className="flex items-center gap-1.5 min-w-0">
                          <span className="tabular-nums text-[11px] font-semibold text-accent">
                            {formatProfileCode(tile.profileId)}
                          </span>
                          <span className="truncate text-[12.5px] font-semibold text-ink">
                            {tile.profileName}
                          </span>
                          <Badge
                            variant={
                              tile.launchMode === 'headless'
                                ? 'accent'
                                : tile.launchMode === 'stealth'
                                  ? 'warning'
                                  : 'success'
                            }
                          >
                            {tile.launchMode === 'headless'
                              ? 'AI 无头'
                              : tile.launchMode === 'stealth'
                                ? '隐形'
                                : '可见'}
                          </Badge>
                        </div>
                        <span className="tabular-nums text-[11px] text-ink-muted shrink-0">
                          {formatBytes(tile.privateBytes)} · {tile.processCount}P
                        </span>
                      </div>

                      <div
                        style={{ height: 220, background: '#0c0e14' }}
                        className="relative flex items-center justify-center overflow-hidden cursor-pointer"
                        onClick={() => setObserverProfileId(tile.profileId)}
                      >
                        {tile.imageBase64 ? (
                          <img
                            src={`data:${mime};base64,${tile.imageBase64}`}
                            alt={tile.title || tile.profileName}
                            className="max-h-full max-w-full object-contain"
                          />
                        ) : (
                          <span className="text-[11.5px] text-ink-muted px-3 text-center">
                            {tile.error || '等待渲染首帧...'}
                          </span>
                        )}
                      </div>

                      <div className="flex items-center justify-between gap-2 px-3 py-2 border-t border-hairline">
                        <span className="truncate text-[11px] font-mono text-ink-muted flex-1">
                          {tile.url || tile.title || 'about:blank'}
                        </span>
                        <div className="flex items-center gap-1 shrink-0">
                          <Button
                            size="xs"
                            variant="primary"
                            onClick={() => setObserverProfileId(tile.profileId)}
                          >
                            <Eye className="h-3 w-3" />
                            <span>接管</span>
                          </Button>
                          {tile.launchMode !== 'visible' && (
                            <Button
                              size="icon-xs"
                              variant="outline"
                              aria-label="切为可见"
                              onClick={async () => {
                                await api.switchProfileMode(tile.profileId, 'visible');
                                void refreshGrid();
                              }}
                            >
                              <Monitor className="h-3 w-3" />
                            </Button>
                          )}
                          <Button
                            size="icon-xs"
                            variant="outline"
                            aria-label="休眠释放内存"
                            onClick={async () => {
                              await flagshipApi.hibernateProfile(tile.profileId, 'grid-wall');
                              await refreshState();
                              void refreshGrid();
                              toast.success(`已休眠「${tile.profileName}」并释放内存`);
                            }}
                          >
                            <Moon className="h-3 w-3" />
                          </Button>
                          <Button
                            size="icon-xs"
                            variant="ghost"
                            aria-label="关闭窗口"
                            className="text-danger"
                            onClick={async () => {
                              await api.closeProfile(tile.profileId);
                              void refreshGrid();
                            }}
                          >
                            <Square className="h-3 w-3" />
                          </Button>
                        </div>
                      </div>
                    </div>
                  );
                })}
              </div>
            )}
          </section>
        )}

        {/* Shared Target Selector for Synchronizer & RPA */}
        {(tab === 'synchronizer' || tab === 'rpa') && (
          <section className="rounded-[12px] border border-hairline bg-canvas p-3.5 flex flex-col gap-2">
            <div className="flex flex-wrap items-center justify-between gap-2">
              <span className="text-[12.5px] font-semibold text-ink">
                目标控制窗口（已选 {selectedIds.length} / {controllableRunning.length} 个运行窗）
              </span>
              <div className="flex items-center gap-2">
                <Button
                  size="xs"
                  variant="outline"
                  onClick={() => setSelectedIds(controllableRunning.map((r) => r.profileId))}
                >
                  全选运行窗
                </Button>
                <Button size="xs" variant="ghost" onClick={() => setSelectedIds([])}>
                  清空
                </Button>
              </div>
            </div>
            {controllableRunning.length === 0 ? (
              <div className="text-[12px] text-ink-muted">
                暂无支持 CDP / WebDriver 群控的运行窗口，请先启动至少 1 个 Chromium 或 Servo 窗口。
              </div>
            ) : (
              <div className="flex flex-wrap gap-2">
                {controllableRunning.map((sess) => {
                  const prof = profiles.find((p) => p.id === sess.profileId);
                  const checked = selectedIds.includes(sess.profileId);
                  return (
                    <label
                      key={sess.profileId}
                      className={cn(
                        'inline-flex items-center gap-1.5 rounded-[8px] border px-2.5 py-1.5 text-[12px] cursor-pointer',
                        checked
                          ? 'border-accent bg-accent-soft/60 text-ink font-medium'
                          : 'border-hairline bg-subtle/60 text-ink-secondary'
                      )}
                    >
                      <Checkbox
                        checked={checked}
                        onCheckedChange={() => toggleSelect(sess.profileId)}
                      />
                      <span className="tabular-nums text-accent">
                        {formatProfileCode(sess.profileId)}
                      </span>
                      <span>{prof?.config.name ?? `#${sess.profileId}`}</span>
                    </label>
                  );
                })}
              </div>
            )}
          </section>
        )}

        {/* TAB 2: Multi-Window Synchronizer */}
        {tab === 'synchronizer' && (
          <section
            data-testid="synchronizer-panel"
            className="rounded-[12px] border border-hairline bg-canvas p-4 flex flex-col gap-3.5"
          >
            <div className="flex flex-wrap items-center justify-between gap-2">
              <div>
                <div className="text-[14px] font-semibold text-ink">多窗口群控同步广播</div>
                <div className="text-[11.5px] text-ink-muted">
                  一键同步网址跳转、元素点击、滚动、刷新与分页文本分发；内置随机微抖动防止机械同频风控。
                </div>
              </div>
              <label className="flex items-center gap-2 text-[12px] text-ink cursor-pointer">
                <Switch
                  size="sm"
                  aria-label="开启防风控拟人抖动"
                  data-testid="sync-humanize-switch"
                  checked={humanize}
                  onCheckedChange={setHumanize}
                />
                <span>防风控拟人抖动（30–120ms 错峰 + ±2px 偏移）</span>
              </label>
            </div>

            <Separator />

            {/* URL Broadcast & Quick Nav */}
            <div className="flex flex-wrap items-center gap-1.5">
              <Input
                size="sm"
                containerClassName="flex-1"
                data-testid="sync-url-input"
                placeholder="输入群控跳转 URL（如 https://example.com）"
                value={syncUrl}
                onChange={(e) => setSyncUrl(e.target.value)}
              />
              <Button
                size="xs"
                variant="primary"
                loading={syncBusy}
                onClick={() => void runSync({ type: 'openUrl', url: syncUrl.trim() })}
              >
                <Send className="h-3 w-3" />
                <span>同步打开</span>
              </Button>
              <Button
                size="xs"
                variant="outline"
                disabled={syncBusy}
                onClick={() => void runSync({ type: 'newTab', url: syncUrl.trim() || 'about:blank' })}
              >
                <Plus className="h-3 w-3" />
                <span>同步新标签</span>
              </Button>
              <Button
                size="icon-xs"
                variant="outline"
                aria-label="同步后退"
                onClick={() => void runSync({ type: 'history', delta: -1 })}
              >
                <ArrowLeft className="h-3 w-3" />
              </Button>
              <Button
                size="icon-xs"
                variant="outline"
                aria-label="同步前进"
                onClick={() => void runSync({ type: 'history', delta: 1 })}
              >
                <ArrowRight className="h-3 w-3" />
              </Button>
              <Button
                size="icon-xs"
                variant="outline"
                aria-label="同步刷新"
                onClick={() => void runSync({ type: 'reload' })}
              >
                <RefreshCw className="h-3 w-3" />
              </Button>
            </div>

            {/* Click & Scroll Broadcast */}
            <div className="flex flex-wrap items-center gap-1.5">
              <Input
                size="sm"
                containerClassName="flex-1"
                placeholder="同步点击：输入 CSS 选择器（如 #submit）或按钮文本"
                value={syncClickSel}
                onChange={(e) => setSyncClickSel(e.target.value)}
              />
              <Button
                size="xs"
                variant="outline"
                loading={syncBusy}
                onClick={() => {
                  const v = syncClickSel.trim();
                  if (!v) return;
                  const isCss = /^[#.\[]/.test(v) || v.includes('>');
                  void runSync({
                    type: 'click',
                    selector: isCss ? v : undefined,
                    text: isCss ? undefined : v,
                  });
                }}
              >
                <span>同步点击元素</span>
              </Button>
              <Button
                size="xs"
                variant="outline"
                onClick={() => void runSync({ type: 'scroll', deltaX: 0, deltaY: 480 })}
              >
                向下滚动
              </Button>
              <Button
                size="xs"
                variant="outline"
                onClick={() => void runSync({ type: 'scroll', deltaX: 0, deltaY: -480 })}
              >
                向上滚动
              </Button>
            </div>

            {/* Type / Per-Window Split-Line Text Broadcast */}
            <div className="flex flex-col gap-2">
              <div className="flex flex-wrap items-center gap-1.5">
                <Input
                  size="sm"
                  style={{ width: 200 }}
                  placeholder="目标输入框 CSS selector"
                  value={syncTypeSel}
                  onChange={(e) => setSyncTypeSel(e.target.value)}
                />
                <label className="flex items-center gap-1.5 text-[12px] text-ink-secondary cursor-pointer">
                  <Switch
                    size="sm"
                    aria-label="按行拆分不同文本分发给每个窗口"
                    checked={splitLines}
                    onCheckedChange={setSplitLines}
                  />
                  <span>按行拆分（每行依次分发给不同窗口）</span>
                </label>
                <Button
                  size="xs"
                  variant="primary"
                  loading={syncBusy}
                  onClick={() =>
                    void runSync({
                      type: 'type',
                      selector: syncTypeSel.trim() || 'input',
                      text: syncTypeText,
                      splitLines,
                      clear: true,
                      pressEnter: false,
                    })
                  }
                >
                  <span>同步输入文本</span>
                </Button>
              </div>
              <textarea
                rows={2}
                placeholder={
                  splitLines
                    ? '每行一条内容，将按顺序依次填入每个勾选的窗口...'
                    : '输入要同步填入所有勾选窗口的文本...'
                }
                value={syncTypeText}
                onChange={(e) => setSyncTypeText(e.target.value)}
                className="w-full rounded-[8px] border border-hairline bg-subtle/60 p-2 text-[12px] text-ink"
              />
            </div>

            {syncReport && (
              <div className="rounded-[10px] border border-hairline bg-subtle/60 p-3 flex flex-col gap-1.5">
                <div className="text-[12px] font-semibold text-ink tabular-nums">
                  最近一次群控结果：{syncReport.succeeded}/{syncReport.total} 成功 · 耗时{' '}
                  {syncReport.elapsedMs}ms
                </div>
                <div className="flex flex-wrap gap-1.5">
                  {syncReport.outcomes.map((o) => (
                    <Badge key={o.profileId} variant={o.ok ? 'success' : 'danger'}>
                      #{o.profileId} {o.ok ? `OK (+${o.delayMs}ms)` : o.error}
                    </Badge>
                  ))}
                </div>
              </div>
            )}
          </section>
        )}

        {/* TAB 3: Lightweight RPA Macros */}
        {tab === 'rpa' && (
          <section data-testid="rpa-macros-panel" className="flex flex-col gap-3.5">
            <div className="rounded-[12px] border border-hairline bg-canvas p-4 flex flex-col gap-3">
              <div className="text-[14px] font-semibold text-ink">创建轻量化 RPA 自动化宏</div>
              <div className="grid grid-cols-1 md:grid-cols-2 gap-2">
                <Input
                  size="sm"
                  data-testid="rpa-macro-name-input"
                  placeholder="宏名称（如：每日后台巡检签到）"
                  value={macroName}
                  onChange={(e) => setMacroName(e.target.value)}
                />
                <Input
                  size="sm"
                  placeholder="简要说明（可选）"
                  value={macroDesc}
                  onChange={(e) => setMacroDesc(e.target.value)}
                />
              </div>

              <div className="flex flex-wrap items-center gap-1.5">
                <div style={{ width: 132 }}>
                  <Select
                    size="sm"
                    aria-label="步骤动作类型"
                    className="w-full"
                    value={stepKind}
                    onValueChange={(v) => {
                      if (v) setStepKind(v as RpaStep['type']);
                    }}
                    options={[
                      { value: 'openUrl', label: '打开网址' },
                      { value: 'wait', label: '等待元素' },
                      { value: 'click', label: '点击元素' },
                      { value: 'type', label: '填入文本' },
                      { value: 'eval', label: '执行 JS' },
                      { value: 'sleep', label: '等待毫秒' },
                    ]}
                  />
                </div>
                <Input
                  size="sm"
                  containerClassName="flex-1"
                  placeholder={
                    stepKind === 'openUrl'
                      ? 'URL（https://...）'
                      : stepKind === 'sleep'
                        ? '等待毫秒数（如 1000）'
                        : stepKind === 'eval'
                          ? 'JS 表达式'
                          : 'CSS selector（如 #login-btn）'
                  }
                  value={stepVal1}
                  onChange={(e) => setStepVal1(e.target.value)}
                />
                {stepKind === 'type' && (
                  <Input
                    size="sm"
                    containerClassName="flex-1"
                    placeholder="要填入的文本内容"
                    value={stepVal2}
                    onChange={(e) => setStepVal2(e.target.value)}
                  />
                )}
                <Button size="xs" variant="outline" onClick={addDraftStep}>
                  <Plus className="h-3 w-3" />
                  <span>添加步骤</span>
                </Button>
                <Button
                  size="xs"
                  variant="primary"
                  disabled={draftSteps.length === 0 || !macroName.trim()}
                  onClick={() => void handleSaveMacro()}
                >
                  <span>保存宏 ({draftSteps.length} 步)</span>
                </Button>
              </div>

              {draftSteps.length > 0 && (
                <div className="flex flex-col gap-1">
                  {draftSteps.map((st, idx) => (
                    <div
                      key={idx}
                      className="flex items-center justify-between gap-2 rounded-[8px] border border-hairline bg-subtle/60 px-2.5 py-1.5 text-[11.5px]"
                    >
                      <span className="font-mono text-ink truncate">
                        {idx + 1}. {JSON.stringify(st)}
                      </span>
                      <Button
                        size="icon-xs"
                        variant="ghost"
                        aria-label="移除步骤"
                        onClick={() => setDraftSteps((prev) => prev.filter((_, i) => i !== idx))}
                      >
                        <Trash2 className="h-3 w-3" />
                      </Button>
                    </div>
                  ))}
                </div>
              )}
            </div>

            {/* Saved Macros List */}
            <div className="rounded-[12px] border border-hairline bg-canvas p-4 flex flex-col gap-2.5">
              <div className="flex flex-wrap items-center justify-between gap-2">
                <span className="text-[14px] font-semibold text-ink">
                  已保存宏脚本 ({macros.length})
                </span>
                <div className="flex items-center gap-1.5 text-[12px] text-ink-secondary">
                  <span>多窗错峰间隔 (ms)</span>
                  <Input
                    size="sm"
                    style={{ width: 84 }}
                    type="number"
                    value={staggerMs}
                    onChange={(e) => setStaggerMs(e.target.value)}
                  />
                </div>
              </div>

              {macros.length === 0 ? (
                <div className="text-[12px] text-ink-muted py-2">
                  暂未保存宏脚本，可在上方快速编排并保存，随后一键在多窗口中错峰回放。
                </div>
              ) : (
                macros.map((m) => (
                  <div
                    key={m.id}
                    className="flex flex-wrap items-center justify-between gap-2 rounded-[10px] border border-hairline bg-subtle/60 px-3.5 py-2.5"
                  >
                    <div className="min-w-0 flex-1">
                      <div className="flex items-center gap-1.5 text-[13px] font-semibold text-ink">
                        <span>{m.name}</span>
                        <Badge variant="accent">{m.steps.length} 步</Badge>
                      </div>
                      {m.description && (
                        <div className="text-[11.5px] text-ink-muted mt-0.5">{m.description}</div>
                      )}
                    </div>
                    <div className="flex items-center gap-1.5 shrink-0">
                      <Button
                        size="xs"
                        variant="primary"
                        loading={rpaBusy}
                        onClick={() => void handleRunMacro(m.id)}
                      >
                        <Play className="h-3 w-3" />
                        <span>多窗回放</span>
                      </Button>
                      <Button
                        size="icon-xs"
                        variant="ghost"
                        aria-label="删除宏"
                        className="text-danger"
                        onClick={async () => {
                          await flagshipApi.deleteMacro(m.id);
                          await loadMacros();
                          toast.success('已删除宏脚本');
                        }}
                      >
                        <Trash2 className="h-3.5 w-3.5" />
                      </Button>
                    </div>
                  </div>
                ))
              )}

              {rpaReport && (
                <div className="rounded-[10px] border border-hairline bg-subtle/60 p-3 flex flex-col gap-1.5">
                  <div className="text-[12px] font-semibold text-ink tabular-nums">
                    宏回放结果「{rpaReport.macroName}」：{rpaReport.succeeded}/{rpaReport.total}{' '}
                    成功 · {rpaReport.elapsedMs}ms
                  </div>
                  <div className="flex flex-wrap gap-1.5">
                    {rpaReport.outcomes.map((o) => (
                      <Badge key={o.profileId} variant={o.ok ? 'success' : 'danger'}>
                        #{o.profileId} {o.completedSteps}/{o.totalSteps} 步{' '}
                        {o.ok ? `(${o.elapsedMs}ms)` : o.error}
                      </Badge>
                    ))}
                  </div>
                </div>
              )}
            </div>
          </section>
        )}
      </div>
    </div>
  );
};
