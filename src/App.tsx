import React, { Suspense, lazy, useEffect, useState } from 'react';
import { App as AntApp, ConfigProvider, Result, Spin, Table } from 'antd';
import zhCN from 'antd/locale/zh_CN';
import { useAppStore } from './store/useAppStore';
import { useBatchTaskStore } from './store/useBatchTaskStore';
import { getAntdTheme } from './theme/tokens';
import { AppShell } from './components/AppShell';
import { RouteSkeleton } from './components/RouteSkeleton';
import { ToastProvider, TooltipProvider } from './components/ui';
import { WindowsPage } from './pages/WindowsPage';

// Preloadable lazy helper: keeps cold start 100% code-split, while eliminating React 19's 300ms Suspense
// fallback reveal throttle once idle warm-up has resolved the chunk.
function lazyPreloadable(loader: () => Promise<{ default: React.FC }>) {
  let Resolved: React.FC | null = null;
  let promise: Promise<{ default: React.FC }> | null = null;
  const load = () => {
    if (!promise) {
      promise = loader().then((m) => {
        Resolved = m.default;
        return m;
      });
    }
    return promise;
  };
  const LazyComp = lazy(load);
  const Wrapper: React.FC & { preload: () => void } = () =>
    Resolved ? React.createElement(Resolved) : React.createElement(LazyComp);
  Wrapper.preload = () => {
    void load();
  };
  return Wrapper;
}

// Lazy-load non-initial routes & heavy overlays so cold start only parses the active workspace shell
const ProfileEditorPage = lazyPreloadable(() =>
  import('./pages/ProfileEditorPage').then((m) => ({ default: m.ProfileEditorPage }))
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

const RouteFallback: React.FC = () => <RouteSkeleton />;

const PageRouter: React.FC = () => {
  const page = useAppStore((s) => s.page);
  const loading = useAppStore((s) => s.loading);
  const error = useAppStore((s) => s.error);
  const hasBootstrap = useAppStore((s) => s.bootstrap !== null);

  if (loading && !hasBootstrap) {
    return (
      <div
        style={{
          height: '100%',
          display: 'flex',
          alignItems: 'center',
          justifyContent: 'center',
        }}
      >
        <Spin size="large" tip="正在初始化 LumaBrowse v3 隔离工作台..." />
      </div>
    );
  }

  if (error && !hasBootstrap) {
    return (
      <div style={{ padding: 32 }}>
        <Result status="error" title="状态初始化失败" subTitle={error} />
      </div>
    );
  }

  if (page === 'windows') {
    return <WindowsPage />;
  }

  return (
    <Suspense fallback={<RouteFallback />}>
      {page === 'create' && <ProfileEditorPage />}
      {page === 'projects' && <ProjectsPage />}
      {page === 'proxies' && <ProxiesPage />}
      {page === 'accounts' && <AccountsPage />}
      {page === 'extensions' && <ExtensionsPage />}
      {page === 'kernels' && <KernelsPage />}
      {page === 'api' && <ApiMcpPage />}
      {page === 'data' && <DataPage />}
      {page === 'settings' && <SettingsPage />}
    </Suspense>
  );
};

const LazyOverlays: React.FC = () => {
  const inspectorOpen = useAppStore((s) => s.inspectorProfileId !== null);
  const commandOpen = useAppStore((s) => s.commandPaletteOpen);
  const activityOpen = useAppStore((s) => s.activityDrawerOpen);
  const shortcutsHelpOpen = useAppStore((s) => s.shortcutsHelpOpen);
  const closeGuardOpen = useAppStore((s) => s.closeGuardOpen);
  const batchPillVisible = useBatchTaskStore((s) => s.task !== null && !s.task.hidden);

  return (
    <Suspense fallback={null}>
      {inspectorOpen && <ProfileDetailDrawer />}
      {commandOpen && <CommandPalette />}
      {activityOpen && <ActivityDrawer />}
      {shortcutsHelpOpen && <ShortcutsHelpModal />}
      {closeGuardOpen && <CloseGuardModal />}
      {batchPillVisible && <BatchProgressPill />}
    </Suspense>
  );
};

// Wave-1 transitional pre-warmer: since Wave 1 removed AntD from AppShell & WindowsPage,
// briefly warming AntD's Table CSS-in-JS cache once during idle keeps first-frame switch to
// Wave-2 secondary AntD tables (ProxiesPage 300 routes / AccountsPage 120 rows) <= 100ms.
// Mounted outside AppShell for 150ms then unmounted (0 startup cost, 0 resting DOM nodes).
const Wave1AntTableStylePrewarmer: React.FC = () => {
  const [phase, setPhase] = useState<'idle' | 'warm' | 'done'>('idle');
  useEffect(() => {
    const t1 = window.setTimeout(() => setPhase('warm'), 1450);
    const t2 = window.setTimeout(() => setPhase('done'), 1650);
    return () => {
      window.clearTimeout(t1);
      window.clearTimeout(t2);
    };
  }, []);
  if (phase !== 'warm') return null;
  return (
    <div
      aria-hidden="true"
      style={{
        position: 'fixed',
        width: 0,
        height: 0,
        overflow: 'hidden',
        pointerEvents: 'none',
        opacity: 0,
      }}
    >
      <Table size="small" pagination={false} dataSource={[]} columns={[]} />
    </div>
  );
};

export const App: React.FC = () => {
  const resolvedTheme = useAppStore((s) => s.resolvedTheme);
  const init = useAppStore((s) => s.init);

  useEffect(() => {
    let cleanup: (() => void) | undefined;
    let prefetchTimer: number | undefined;
    void init().then((fn) => {
      cleanup = fn;
      // Idle warm-up of high-frequency routes after cold start settles (0 ms impact on startup P50)
      prefetchTimer = window.setTimeout(() => {
        ProxiesPage.preload();
        AccountsPage.preload();
        DataPage.preload();
        ProjectsPage.preload();
        ExtensionsPage.preload();
        KernelsPage.preload();
        void import('./components/VirtualWindowsTable');
      }, 1400);
    });
    return () => {
      if (prefetchTimer !== undefined) window.clearTimeout(prefetchTimer);
      cleanup?.();
    };
  }, [init]);

  return (
    <ConfigProvider locale={zhCN} theme={getAntdTheme(resolvedTheme)}>
      <AntApp message={{ top: 52, maxCount: 2, duration: 2 }}>
        <TooltipProvider>
          <ToastProvider>
            <AppShell>
              <PageRouter />
            </AppShell>
            <LazyOverlays />
            <Wave1AntTableStylePrewarmer />
          </ToastProvider>
        </TooltipProvider>
      </AntApp>
    </ConfigProvider>
  );
};
