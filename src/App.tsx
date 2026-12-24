import React, { Suspense, lazy, useEffect } from 'react';
import { App as AntApp, ConfigProvider, Result, Spin } from 'antd';
import zhCN from 'antd/locale/zh_CN';
import { useAppStore } from './store/useAppStore';
import { useBatchTaskStore } from './store/useBatchTaskStore';
import { getAntdTheme } from './theme/tokens';
import { AppShell } from './components/AppShell';
import { RouteSkeleton } from './components/RouteSkeleton';
import { WindowsPage } from './pages/WindowsPage';

// Lazy-load non-initial routes & heavy overlays so cold start only parses the active workspace shell
const ProfileEditorPage = lazy(() =>
  import('./pages/ProfileEditorPage').then((m) => ({ default: m.ProfileEditorPage }))
);
const ProjectsPage = lazy(() =>
  import('./pages/ProjectsPage').then((m) => ({ default: m.ProjectsPage }))
);
const ProxiesPage = lazy(() =>
  import('./pages/ProxiesPage').then((m) => ({ default: m.ProxiesPage }))
);
const AccountsPage = lazy(() =>
  import('./pages/AccountsPage').then((m) => ({ default: m.AccountsPage }))
);
const ExtensionsPage = lazy(() =>
  import('./pages/ExtensionsPage').then((m) => ({ default: m.ExtensionsPage }))
);
const KernelsPage = lazy(() =>
  import('./pages/KernelsPage').then((m) => ({ default: m.KernelsPage }))
);
const ApiMcpPage = lazy(() =>
  import('./pages/ApiMcpPage').then((m) => ({ default: m.ApiMcpPage }))
);
const DataPage = lazy(() => import('./pages/DataPage').then((m) => ({ default: m.DataPage })));
const SettingsPage = lazy(() =>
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
        <Spin size="large" tip="正在初始化 LumaBrowse v2 隔离工作台..." />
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

export const App: React.FC = () => {
  const resolvedDark = useAppStore((s) => s.resolvedDark);
  const init = useAppStore((s) => s.init);

  useEffect(() => {
    let cleanup: (() => void) | undefined;
    void init().then((fn) => {
      cleanup = fn;
    });
    return () => {
      cleanup?.();
    };
  }, [init]);

  return (
    <ConfigProvider locale={zhCN} theme={getAntdTheme(resolvedDark)}>
      <AntApp message={{ top: 52, maxCount: 2, duration: 2 }}>
        <AppShell>
          <PageRouter />
        </AppShell>
        <LazyOverlays />
      </AntApp>
    </ConfigProvider>
  );
};
