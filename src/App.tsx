import React, { useEffect } from 'react';
import { App as AntApp, ConfigProvider, Result, Spin } from 'antd';
import zhCN from 'antd/locale/zh_CN';
import { useAppStore } from './store/useAppStore';
import { getAntdTheme } from './theme/tokens';
import { AppShell } from './components/AppShell';
import { CommandPalette } from './components/CommandPalette';
import { ActivityDrawer } from './components/ActivityDrawer';
import { ProfileDetailDrawer } from './components/ProfileDetailDrawer';
import { WindowsPage } from './pages/WindowsPage';
import { ProfileEditorPage } from './pages/ProfileEditorPage';
import { ProjectsPage } from './pages/ProjectsPage';
import { ProxiesPage } from './pages/ProxiesPage';
import { AccountsPage } from './pages/AccountsPage';
import { ExtensionsPage } from './pages/ExtensionsPage';
import { KernelsPage } from './pages/KernelsPage';
import { ApiMcpPage } from './pages/ApiMcpPage';
import { DataPage } from './pages/DataPage';
import { SettingsPage } from './pages/SettingsPage';

const PageRouter: React.FC = () => {
  const { page, loading, error, bootstrap } = useAppStore();

  if (loading && !bootstrap) {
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

  if (error && !bootstrap) {
    return (
      <div style={{ padding: 32 }}>
        <Result status="error" title="状态初始化失败" subTitle={error} />
      </div>
    );
  }

  switch (page) {
    case 'create':
      return <ProfileEditorPage />;
    case 'projects':
      return <ProjectsPage />;
    case 'proxies':
      return <ProxiesPage />;
    case 'accounts':
      return <AccountsPage />;
    case 'extensions':
      return <ExtensionsPage />;
    case 'kernels':
      return <KernelsPage />;
    case 'api':
      return <ApiMcpPage />;
    case 'data':
      return <DataPage />;
    case 'settings':
      return <SettingsPage />;
    case 'windows':
    default:
      return <WindowsPage />;
  }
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
      <AntApp message={{ top: 58, maxCount: 3 }}>
        <AppShell>
          <PageRouter />
        </AppShell>
        <ProfileDetailDrawer />
        <CommandPalette />
        <ActivityDrawer />
      </AntApp>
    </ConfigProvider>
  );
};
