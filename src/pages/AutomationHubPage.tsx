import React, { useCallback, useEffect, useRef, useState } from 'react';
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

  const [tiles, setTiles] = useState<GridWallTile[]>([]);
  const [gridBusy, setGridBusy] = useState(false);
  const refreshingRef = useRef(false);
  const [autoRefreshGrid, setAutoRefreshGrid] = useState(false);
  const [selectedIds, setSelectedIds] = useState<number[]>([]);
  const [macros, setMacros] = useState<RpaMacro[]>([]);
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
