import { createPreloader } from './runtime/routePreloader';
import { watchHiddenCleanup } from './runtime/hiddenCleanup';
import { observe } from './runtime/lifecycle';
import { reportError } from './runtime/actions';
import { api } from './api/client';
import { watchTotp } from './runtime/totp';
import React, { Suspense, lazy, useEffect } from 'react';
import { AlertTriangle, Loader2 } from 'lucide-react';
import { useAppStore } from './store/useAppStore';
import { useBatchTaskStore } from './store/useBatchTaskStore';
import { useTelemetryStore } from './store/useTelemetryStore';
import { useSyncUpdaterStore } from './store/useSyncUpdaterStore';
import { useWorkbenchStore } from './store/useWorkbenchStore';
import { AppShell } from './components/AppShell';
import { RouteSkeleton } from './components/RouteSkeleton';
import { ToastProvider, TooltipProvider, toast } from './components/ui';
import { WindowsPage } from './pages/WindowsPage';

// Preloadable lazy helper: keeps cold start 100% code-split, while eliminating React 19's 300ms Suspense
// fallback reveal throttle once idle warm-up has resolved the chunk.
function lazyPreloadable(loader: () => Promise<{ default: React.FC }>) {
  let Resolved: React.FC | null = null;
  let promise: Promise<{ default: React.FC }> | null = null;
  const load = () => {
    if (!promise) {
      promise = loader()
        .then((m) => {
          Resolved = m.default;
          return m;
        })
        .catch((err) => {
          promise = null;
          throw err;
        });
    }
    return promise;
  };
  const LazyComp = lazy(load);
  const Wrapper: React.FC & { preload: typeof load } = () =>
    Resolved ? React.createElement(Resolved) : React.createElement(LazyComp);
  Wrapper.preload = load;
  return Wrapper;
}

// Lazy-load non-initial routes & overlays so cold start only parses the active workspace shell
const ProfileEditorPage = lazyPreloadable(() =>
  import('./pages/ProfileEditorPage').then((m) => ({ default: m.ProfileEditorPage }))
);
const AutomationHubPage = lazyPreloadable(() =>
  import('./pages/AutomationHubPage').then((m) => ({ default: m.AutomationHubPage }))
);
const ProjectsPage = lazyPreloadable(() =>
  import('./pages/ProjectsPage').then((m) => ({ default: m.ProjectsPage }))
);
const ProxiesPage = lazyPreloadable(() =>
  import('./pages/ProxiesPage').then((m) => ({ default: m.ProxiesPage }))
);
const AccountsPage = lazyPreloadable(() =>
  import('./pages/AccountsPage').then((m) => ({ default: m.AccountsPage }))
);
const ExtensionsPage = lazyPreloadable(() =>
  import('./pages/ExtensionsPage').then((m) => ({ default: m.ExtensionsPage }))
);
const AiQuotaPage = lazyPreloadable(() =>
  import('./pages/AiQuotaPage').then((m) => ({ default: m.AiQuotaPage }))
);
const RollCallPage = lazyPreloadable(() =>
  import('./pages/RollCallPage').then((m) => ({ default: m.RollCallPage }))
);
const PhoneSyncPage = lazyPreloadable(() =>
  import('./pages/PhoneSyncPage').then((m) => ({ default: m.PhoneSyncPage }))
);
const KernelsPage = lazyPreloadable(() =>
  import('./pages/KernelsPage').then((m) => ({ default: m.KernelsPage }))
);
const ApiMcpPage = lazyPreloadable(() =>
  import('./pages/ApiMcpPage').then((m) => ({ default: m.ApiMcpPage }))
);
const DataPage = lazyPreloadable(() =>
  import('./pages/DataPage').then((m) => ({ default: m.DataPage }))
);
const SettingsPage = lazyPreloadable(() =>
  import('./pages/SettingsPage').then((m) => ({ default: m.SettingsPage }))
);
const WorkbenchCanvasPage = lazyPreloadable(() =>
  import('./pages/WorkbenchCanvasPage').then((m) => ({ default: m.WorkbenchCanvasPage }))
);
const VideoDownloaderView = lazyPreloadable(() =>
  import('./pages/VideoDownloaderView').then((m) => ({ default: m.VideoDownloaderView }))
);
const CloudDriveView = lazyPreloadable(() =>
  import('./pages/CloudDriveView').then((m) => ({ default: m.CloudDriveView }))
);
const WorkbenchTransfersView = lazyPreloadable(() =>
  import('./pages/WorkbenchPluginsView').then((m) => ({ default: m.WorkbenchTransfersView }))
);
const WorkbenchPluginsView = lazyPreloadable(() =>
  import('./pages/WorkbenchPluginsView').then((m) => ({ default: m.WorkbenchPluginsView }))
);
const QuickCreateModal = lazy(() =>
  import('./components/QuickCreateModal').then((m) => ({ default: m.QuickCreateModal }))
);
const ProfileDetailDrawer = lazy(() =>
  import('./components/ProfileDetailDrawer').then((m) => ({ default: m.ProfileDetailDrawer }))
);
const CommandPalette = lazy(() =>
  import('./components/CommandPalette').then((m) => ({ default: m.CommandPalette }))
);
const ActivityDrawer = lazy(() =>
  import('./components/ActivityDrawer').then((m) => ({ default: m.ActivityDrawer }))
);
const ShortcutsHelpModal = lazy(() =>
  import('./components/ShortcutsHelpModal').then((m) => ({ default: m.ShortcutsHelpModal }))
);
const CloseGuardModal = lazy(() =>
  import('./components/CloseGuardModal').then((m) => ({ default: m.CloseGuardModal }))
);
const BatchProgressPill = lazy(() =>
  import('./components/BatchProgressPill').then((m) => ({ default: m.BatchProgressPill }))
);
const PairConfirmModal = lazy(() =>
  import('./components/PairConfirmModal').then((m) => ({ default: m.PairConfirmModal }))
);
const LiveAiViewerModal = lazy(() =>
  import('./components/LiveAiViewerModal').then((m) => ({ default: m.LiveAiViewerModal }))
);

const RouteFallback: React.FC = () => <RouteSkeleton />;

const PageRouter: React.FC = () => {
  const space = useAppStore((s) => s.space);
  const workbenchView = useAppStore((s) => s.workbenchView);
  const page = useAppStore((s) => s.page);
  const loading = useAppStore((s) => s.loading);
  const error = useAppStore((s) => s.error);
  const hasBootstrap = useAppStore((s) => s.bootstrap !== null);

  if (loading && !hasBootstrap) {
    return (
      <div className="flex h-full flex-col items-center justify-center gap-3 text-ink-secondary">
        <Loader2 className="h-6 w-6 animate-spin text-accent" />
        <span className="text-[13px] font-medium">正在初始化 lulu浏览器 隔离工作台...</span>
      </div>
    );
  }

  if (error && !hasBootstrap) {
    return (
      <div className="flex h-full items-center justify-center p-8">
        <div className="max-w-md rounded-[12px] border border-danger/30 bg-danger-soft p-5 flex items-start gap-3">
          <AlertTriangle className="h-5 w-5 text-danger shrink-0 mt-0.5" />
          <div>
            <div className="text-[14px] font-semibold text-ink">状态初始化失败</div>
            <div className="mt-1 text-[12px] text-ink-secondary break-words">{error}</div>
          </div>
        </div>
      </div>
    );
  }

  if (space === 'workbench') {
    return (
      <Suspense fallback={<RouteFallback />}>
        {workbenchView === 'canvas' && <WorkbenchCanvasPage />}
        {workbenchView === 'video-downloader' && <VideoDownloaderView />}
        {workbenchView === 'cloud-drive' && <CloudDriveView />}
        {workbenchView === 'transfers' && <WorkbenchTransfersView />}
        {workbenchView === 'plugins' && <WorkbenchPluginsView />}
      </Suspense>
    );
  }

  if (page === 'windows') {
    return <WindowsPage />;
  }

  return (
    <Suspense fallback={<RouteFallback />}>
      {page === 'create' && <ProfileEditorPage />}
      {page === 'control-hub' && <AutomationHubPage />}
      {page === 'projects' && <ProjectsPage />}
      {page === 'proxies' && <ProxiesPage />}
      {page === 'accounts' && <AccountsPage />}
      {page === 'extensions' && <ExtensionsPage />}
      {page === 'ai-quota' && <AiQuotaPage />}
      {page === 'roll-call' && <RollCallPage />}
      {page === 'phone-sync' && <PhoneSyncPage />}
      {page === 'kernels' && <KernelsPage />}
      {page === 'api' && <ApiMcpPage />}
      {page === 'data' && <DataPage />}
      {page === 'settings' && <SettingsPage />}
    </Suspense>
  );
};

const LazyOverlays: React.FC = () => {
  const quickCreateOpen = useAppStore((s) => s.quickCreateOpen);
  const inspectorOpen = useAppStore((s) => s.inspectorProfileId !== null);
  const observerId = useAppStore((s) => s.observerProfileId);
  const commandOpen = useAppStore((s) => s.commandPaletteOpen);
  const activityOpen = useAppStore((s) => s.activityDrawerOpen);
  const shortcutsHelpOpen = useAppStore((s) => s.shortcutsHelpOpen);
  const closeGuardOpen = useAppStore((s) => s.closeGuardOpen);
  const batchPillVisible = useBatchTaskStore((s) => s.task !== null && !s.task.hidden);
  const pairConfirmOpen = useSyncUpdaterStore((s) => s.activePairRequest !== null);

  return (
    <Suspense fallback={null}>
      {quickCreateOpen && <QuickCreateModal />}
      {inspectorOpen && <ProfileDetailDrawer />}
      {observerId !== null && <LiveAiViewerModal key={observerId} profileId={observerId} />}
      {commandOpen && <CommandPalette />}
      {activityOpen && <ActivityDrawer />}
      {shortcutsHelpOpen && <ShortcutsHelpModal />}
      {closeGuardOpen && <CloseGuardModal />}
      {batchPillVisible && <BatchProgressPill />}
      {pairConfirmOpen && <PairConfirmModal />}
    </Suspense>
  );
};

export const App: React.FC = () => {
  const init = useAppStore((s) => s.init);

  useEffect(() => {
    let disposed = false;
    const cleanups: (() => void)[] = [];
    const keep = (stop: () => void) => {
      if (disposed) stop();
      else cleanups.push(stop);
    };
    let preloader: ReturnType<typeof createPreloader> | undefined;
    const unwatch = watchTotp();
    let idleTimer: number | undefined;
    const hiddenCleanup = watchHiddenCleanup(() => {
      const running = useAppStore.getState().bootstrap?.running;
      if (running) useTelemetryStore.getState().pruneClosed(running);
    });
    const visibility = (hidden: boolean) => {
      if (disposed) return;
      hiddenCleanup.background(hidden);
      window.clearTimeout(idleTimer);
      if (!hidden) return;
      idleTimer = window.setTimeout(() => {
        const current = useAppStore.getState();
        const sync = useSyncUpdaterStore.getState();
        if (
          current.space === 'browser' &&
          current.page === 'windows' &&
          current.bootstrap?.running.length === 0 &&
          !current.probeProgress &&
          !sync.sendingFile &&
          !sync.syncingWorkbench &&
          !sync.activePairRequest &&
          useBatchTaskStore.getState().task?.status !== 'running'
        ) {
          void api.suspendIdle().catch(() => {});
        }
      }, 8000);
    };
    let frame = 0;
    let painted: number | undefined;
    let fallback: number | undefined;
    let silentUpdateTimer: number | undefined;
    void init().then((fn) => {
      if (disposed) {
        fn();
        return;
      }
      keep(fn);
      keep(observe(api.onManagerBackground, visibility));
      void useWorkbenchStore.getState().subscribeEvents().then(keep).catch(reportError);
      void useSyncUpdaterStore
        .getState()
        .subscribeEvents(() => {
          void useAppStore.getState().refreshProfiles();
        })
        .then(keep)
        .catch(reportError);

      let started = false;
      const afterPaint = () => {
        if (disposed || started) return;
        started = true;
        void useSyncUpdaterStore.getState().refreshSyncStatus(true);
        void useSyncUpdaterStore.getState().refreshInbox();
        void useSyncUpdaterStore
          .getState()
          .refreshUpdateStatus()
          .then((st) => {
            if (!disposed && st?.justUpdatedFrom && !useSyncUpdaterStore.getState().justUpdatedToastShown) {
              useSyncUpdaterStore.getState().markJustUpdatedToastShown();
              toast.success(`已成功更新至 v${st.currentVersion}`);
            }
          });
        preloader = createPreloader({
          create: ProfileEditorPage.preload,
          'control-hub': AutomationHubPage.preload,
          drawer: () => import('./components/ProfileDetailDrawer'),
          projects: ProjectsPage.preload,
          proxies: ProxiesPage.preload,
          accounts: AccountsPage.preload,
          extensions: ExtensionsPage.preload,
          'ai-quota': AiQuotaPage.preload,
          'phone-sync': PhoneSyncPage.preload,
          kernels: KernelsPage.preload,
          api: ApiMcpPage.preload,
          data: DataPage.preload,
          settings: SettingsPage.preload,
          canvas: WorkbenchCanvasPage.preload,
          'video-downloader': VideoDownloaderView.preload,
          'cloud-drive': CloudDriveView.preload,
          transfers: WorkbenchTransfersView.preload,
          plugins: WorkbenchPluginsView.preload,
        });
        Object.assign(window, { __LUMA_PRELOAD__: preloader.stats });
        // 6-second delayed silent background update check (zero cold-start blocking)
        silentUpdateTimer = window.setTimeout(() => {
          const autoCheck = useAppStore.getState().bootstrap?.prefs.autoCheckUpdates;
          if (autoCheck !== false) {
            void useSyncUpdaterStore.getState().checkForUpdates(true);
          }
        }, 6000);
      };
      frame = requestAnimationFrame(() => { painted = window.setTimeout(afterPaint, 0); });
      fallback = window.setTimeout(afterPaint, 1000);
    }).catch((error) => {
      if (!disposed) reportError(error);
    });
    return () => {
      disposed = true;
      preloader?.dispose();
      window.cancelAnimationFrame(frame);
      window.clearTimeout(painted);
      window.clearTimeout(fallback);
      hiddenCleanup.dispose();
      window.clearTimeout(idleTimer);
      unwatch();
      if (silentUpdateTimer !== undefined) window.clearTimeout(silentUpdateTimer);
      cleanups.forEach((stop) => stop());
    };
  }, [init]);

  return (
    <TooltipProvider>
      <ToastProvider>
        <AppShell>
          <PageRouter />
        </AppShell>
        <LazyOverlays />
      </ToastProvider>
    </TooltipProvider>
  );
};
