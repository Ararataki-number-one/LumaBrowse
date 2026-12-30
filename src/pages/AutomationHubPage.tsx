import React, { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { useRequests } from '../runtime/useRequests';
import { gridIdentity, selectedSessions, selectedProfiles } from './automation-hub/sessions';
import { Activity, Moon, ShieldCheck } from 'lucide-react';
import {
  flagshipApi,
  type FleetAuditSummary,
  type GridWallTile,
  type RpaMacro,
} from '../api/flagshipClient';
import { Badge, Button, SegmentedTabs, toast } from '../components/ui';
import { visibleInterval } from '../runtime/visibleInterval';
import { useAppStore } from '../store/useAppStore';
import { GridWallTab } from './automation-hub/GridWallTab';
import { RpaMacrosTab } from './automation-hub/RpaMacrosTab';
import { SynchronizerTab } from './automation-hub/SynchronizerTab';
import { TargetSelector } from './automation-hub/TargetSelector';

type HubTab = 'grid-wall' | 'synchronizer' | 'rpa';

export const AutomationHubPage: React.FC = () => {
  const running = useAppStore((s) => s.bootstrap?.running ?? []);
  const profiles = useAppStore((s) => s.bootstrap?.profiles ?? []);
  const setObserverProfileId = useAppStore((s) => s.setObserverProfileId);
  const refreshState = useAppStore((s) => s.refreshState);

  const [tab, setTab] = useState<HubTab>('grid-wall');

  const key = useMemo(() => gridIdentity(running), [running]);
  const gridReads = useRequests(key, tab);
  const auditReads = useRequests();
  const macroReads = useRequests();
  const [capture, setCapture] = useState<{ key: string; tiles: GridWallTile[] }>();
  const tiles = capture?.key === key ? capture.tiles : [];
  const [gridBusy, setGridBusy] = useState(false);
  const refreshingRef = useRef<(() => boolean) | null>(null);
  const [autoRefreshGrid, setAutoRefreshGrid] = useState(false);
  const [selection, select] = useState<ReturnType<typeof selectedSessions> | null>(null);
  const [macros, setMacros] = useState<RpaMacro[]>([]);
  const [fleetAudit, setFleetAudit] = useState<FleetAuditSummary | null>(null);
  const [fleetBusy, setFleetBusy] = useState(false);
  const [hibAllBusy, setHibAllBusy] = useState(false);

  const controllableRunning = useMemo(
    () => running.filter((r) => r.cdpPort || r.webdriverPort),
    [running]
  );
  const selectedIds = selectedProfiles(controllableRunning, selection);
  const setSelectedIds: React.Dispatch<React.SetStateAction<number[]>> = (next) => {
    select((old) => selectedSessions(controllableRunning, typeof next === 'function'
      ? next(selectedProfiles(controllableRunning, old)) : next));
  };

  const loadFleetAudit = useCallback(async () => {
    try {
      const current = auditReads.begin();
      const rep = await flagshipApi.auditFleet();
      if (current()) setFleetAudit(rep);
    } catch {
      // ignore
    }
  }, [auditReads]);

  const handleFleetFixAll = useCallback(async () => {
    setFleetBusy(true);
    try {
      const rep = await flagshipApi.fixAllProfiles();
      auditReads.invalidate();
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
  }, [auditReads, refreshState]);

  const handleHibernateAll = useCallback(async () => {
    setHibAllBusy(true);
    try {
      const items = await flagshipApi.hibernateAll('hub-all');
      toast.success(`已一键休眠 ${items.length} 个运行中窗口并释放内存`);
      void refreshState();
      gridReads.invalidate();
      setGridBusy(false);
      setCapture(undefined);
    } catch (e) {
      toast.error(String(e));
    } finally {
      setHibAllBusy(false);
    }
  }, [gridReads, refreshState]);

  const refreshGrid = useCallback(async () => {
    if (!gridReads.active() || tab !== 'grid-wall' || !key) return;
    if (refreshingRef.current?.() || document.hidden || !document.hasFocus()) return;
    const current = gridReads.begin();
    refreshingRef.current = current;
    setGridBusy(true);
    try {
      const list = await flagshipApi.captureGridWall();
      const sessions = useAppStore.getState().bootstrap?.running ?? [];
      if (!current() || key !== gridIdentity(sessions)) return;
      const active = new Map(sessions.map((s) => [s.profileId, s.pid]));
      setCapture({ key, tiles: (list ?? []).filter((tile) => active.get(tile.profileId) === tile.pid) });
    } catch (e) {
      if (current()) toast.error(String(e));
    } finally {
      if (refreshingRef.current === current) refreshingRef.current = null;
      if (current()) setGridBusy(false);
    }
  }, [gridReads, key, tab]);

  const loadMacros = useCallback(async () => {
    try {
      const current = macroReads.begin();
      const list = await flagshipApi.listMacros();
      if (current()) setMacros(list || []);
    } catch {
      // ignore
    }
  }, [macroReads]);

  useEffect(() => {
    void loadMacros();
    void loadFleetAudit();
  }, [loadMacros, loadFleetAudit]);

  useEffect(() => {
    setCapture(undefined);
    setGridBusy(false);
    if (tab !== 'grid-wall') return;
    void refreshGrid();
    const resume = () => void refreshGrid();
    window.addEventListener('focus', resume);
    return () => window.removeEventListener('focus', resume);
  }, [tab, refreshGrid]);

  useEffect(() => {
    if (!autoRefreshGrid || tab !== 'grid-wall') return;
    return visibleInterval(() => void refreshGrid(), 3500);
  }, [autoRefreshGrid, tab, refreshGrid]);

  useEffect(() => {
    // Initialize once. In particular, an explicit empty selection stays empty.
    if (selection === null && controllableRunning.length) {
      select(selectedSessions(controllableRunning, controllableRunning.map((s) => s.profileId)));
    }
  }, [controllableRunning, selection]);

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

        {tab === 'grid-wall' && (
          <GridWallTab
            tiles={tiles}
            gridBusy={gridBusy}
            autoRefreshGrid={autoRefreshGrid}
            setAutoRefreshGrid={setAutoRefreshGrid}
            refreshGrid={refreshGrid}
            refreshState={refreshState}
            setObserverProfileId={setObserverProfileId}
          />
        )}
        {(tab === 'synchronizer' || tab === 'rpa') && (
          <TargetSelector
            profiles={profiles}
            controllableRunning={controllableRunning}
            selectedIds={selectedIds}
            setSelectedIds={setSelectedIds}
          />
        )}

        {/* Preserve unfinished drafts and the latest results when switching tabs. */}
        <SynchronizerTab active={tab === 'synchronizer'} selectedIds={selectedIds} />
        <RpaMacrosTab
          active={tab === 'rpa'}
          selectedIds={selectedIds}
          macros={macros}
          loadMacros={loadMacros}
        />
      </div>
    </div>
  );
};
