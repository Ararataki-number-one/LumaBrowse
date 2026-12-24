import { useEffect, useState } from 'react';
import { ConfigProvider, Descriptions, Space, Tag, Typography, Button, Card } from 'antd';
import zhCN from 'antd/locale/zh_CN';
import { api, isTauriRuntime } from './api/client';
import type { BootstrapState } from './api/types';

export function App() {
  const [state, setState] = useState<BootstrapState | null>(null);
  const [error, setError] = useState<string>('');

  const load = async () => {
    try {
      setError('');
      const data = await api.getBootstrapState();
      setState(data);
    } catch (e) {
      setError(String(e));
    }
  };

  useEffect(() => {
    void load();
  }, []);

  return (
    <ConfigProvider
      locale={zhCN}
      theme={{
        token: {
          colorPrimary: '#1684ff',
          borderRadius: 8,
        },
      }}
    >
      <div style={{ padding: 24, minHeight: '100vh', background: '#f6f9ff' }}>
        <Card
          title={
            <Space>
              <Typography.Title level={4} style={{ margin: 0 }}>
                LumaBrowse v{state?.version ?? '2.0.0'}
              </Typography.Title>
              <Tag color={isTauriRuntime() ? 'blue' : 'gold'}>
                {isTauriRuntime() ? 'Tauri v2 Native' : 'Browser Preview Mock'}
              </Tag>
            </Space>
          }
          extra={
            <Button type="primary" size="small" onClick={() => void load()}>
              刷新状态
            </Button>
          }
        >
          {error ? (
            <Typography.Text type="danger">{error}</Typography.Text>
          ) : state ? (
            <Descriptions column={2} size="small" bordered>
              <Descriptions.Item label="数据目录">{state.dataDir}</Descriptions.Item>
              <Descriptions.Item label="静默后台模式">
                {state.backgroundTestMode ? '已启用 (0 前台抢占)' : '标准桌面模式'}
              </Descriptions.Item>
              <Descriptions.Item label="隔离窗口">{state.profiles.length} 个</Descriptions.Item>
              <Descriptions.Item label="代理 IP">{state.routes.length} 条</Descriptions.Item>
              <Descriptions.Item label="DPAPI 本机加密">
                已启用（代理 {state.dpapi.encryptedProxies} · 账号 {state.dpapi.encryptedAccounts}）
              </Descriptions.Item>
              <Descriptions.Item label="已探测真内核">
                {state.detectedEngines
                  .filter((e) => e.available)
                  .map((e) => `${e.detectedName || e.name} ${e.version}`)
                  .join(' / ') || '尚未安装'}
              </Descriptions.Item>
            </Descriptions>
          ) : (
            <Typography.Text type="secondary">正在连接 Rust 后端...</Typography.Text>
          )}
        </Card>
      </div>
    </ConfigProvider>
  );
}
