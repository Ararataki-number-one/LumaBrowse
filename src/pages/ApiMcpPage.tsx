import React, { useEffect, useState } from 'react';
import { Alert, App as AntApp, Button, InputNumber, Space, Switch, Table, Tag } from 'antd';
import { Copy, KeyRound, RefreshCw, ShieldCheck, Terminal } from 'lucide-react';
import { api } from '../api/client';
import { useAppStore } from '../store/useAppStore';

const ENDPOINTS = [
  { method: 'GET', path: '/api/v1/health', desc: '检查本地 Control API 存活与版本状态' },
  { method: 'GET', path: '/api/v1/profiles', desc: '获取全部浏览器窗口列表（已自动脱敏代理凭据）' },
  { method: 'POST', path: '/api/v1/profiles', desc: '快速创建新的指纹隔离浏览器窗口' },
  { method: 'POST', path: '/api/v1/profiles/:id/open', desc: '启动指定指纹隔离窗口并返回 PID 与 CDP 端口' },
  { method: 'POST', path: '/api/v1/profiles/:id/close', desc: '安全关闭运行中的浏览器窗口' },
  { method: 'POST', path: '/api/v1/profiles/:id/clone', desc: '克隆指定窗口并生成全新噪声指纹' },
  { method: 'GET', path: '/api/v1/profiles/:id/cdp', desc: '获取运行中窗口本机 CDP WebSocket 调试地址' },
  { method: 'POST', path: '/api/v1/profiles/:id/hot-swap-proxy', desc: '运行中零重启热切代理线路或切为直连' },
  { method: 'GET', path: '/api/v1/tabs', desc: '聚合列出全部运行中隔离窗口的实时打开标签页（兼容 /api/tabs）' },
  { method: 'GET', path: '/api/v1/system/integrity', desc: '实时核验 redb 事务库与 DPAPI 密文完整性（兼容 /api/system/integrity，零明文）' },
];

export const ApiMcpPage: React.FC = () => {
  const { message } = AntApp.useApp();
  const { bootstrap, refreshState } = useAppStore();

  const status = bootstrap?.controlApi;
  const [port, setPort] = useState<number>(status?.port || 17890);
  const [busy, setBusy] = useState(false);
  const [mcpSnippet, setMcpSnippet] = useState('');

  useEffect(() => {
    if (status?.port) setPort(status.port);
  }, [status?.port]);

  useEffect(() => {
    void api
      .getMcpConfigSnippet()
      .then((s) => {
        if (s) setMcpSnippet(s);
      })
      .catch(() => {});
  }, [status?.port, status?.running]);

  const handleToggle = async (enabled: boolean) => {
    setBusy(true);
    try {
      await api.setControlApiEnabled(enabled, port);
      await refreshState();
      message.success(enabled ? `本地 Control API 已监听 127.0.0.1:${port}` : '已关闭本地 Control API');
    } catch (e) {
      message.error(String(e));
    } finally {
      setBusy(false);
    }
  };

  return (
    <div className="luma-page-scroll">
      <Alert
        type="info"
        showIcon
        icon={<ShieldCheck size={17} />}
        style={{ marginBottom: 16, borderRadius: 10 }}
        message="本地自动化安全基线：默认关闭 · 仅绑定 127.0.0.1 · 强制 Bearer Token"
        description="本地 Control API 仅接受本机回环连接，强制恒定时间 Bearer Token 与 Host/Origin 校验；Bearer Token 由 Windows DPAPI 加密持久化，前端永不展示明文。"
      />

      <div
        className="luma-surface-card"
        style={{
          padding: '16px 18px',
          marginBottom: 16,
          display: 'flex',
          flexDirection: 'column',
          gap: 14,
        }}
      >
        <div
          style={{
            display: 'flex',
            alignItems: 'center',
            justifyContent: 'space-between',
            flexWrap: 'wrap',
            gap: 12,
          }}
        >
          <div>
            <div style={{ fontSize: 15, fontWeight: 650, display: 'flex', alignItems: 'center', gap: 8 }}>
              <span>本地 HTTP Control API</span>
              <Tag color={status?.running ? 'green' : 'default'} style={{ margin: 0 }}>
                {status?.running ? '运行中' : '已关闭'}
              </Tag>
            </div>
            <div className="tabular-nums" style={{ fontSize: 12.5, color: 'var(--luma-text-muted)', marginTop: 3 }}>
              接口地址：{status?.endpoint || `http://127.0.0.1:${port}/api/v1`}
            </div>
          </div>

          <Space size={10}>
            <InputNumber
              addonBefore="端口"
              min={1024}
              max={65535}
              style={{ width: 150 }}
              value={port}
              onChange={(v) => setPort(Number(v) || 17890)}
            />
            <Switch
              data-testid="control-api-switch"
              checked={Boolean(status?.enabled)}
              loading={busy}
              checkedChildren="开启"
              unCheckedChildren="关闭"
              onChange={(v) => void handleToggle(v)}
            />
          </Space>
        </div>

        <div
          className="luma-subtle-box"
          style={{
            padding: '10px 14px',
            display: 'flex',
            alignItems: 'center',
            justifyContent: 'space-between',
            flexWrap: 'wrap',
            gap: 10,
          }}
        >
          <div style={{ display: 'flex', alignItems: 'center', gap: 8 }}>
            <KeyRound size={15} color="var(--luma-accent)" />
            <span style={{ fontSize: 13 }}>
              Bearer Token 状态：{status?.hasToken ? '••••••••••••••••••••（DPAPI 加密托管）' : '尚未生成'}
            </span>
          </div>
          <Space size={8}>
            <Button
              size="small"
              icon={<Copy size={13} />}
              disabled={!status?.hasToken}
              onClick={async () => {
                try {
                  await api.copyControlApiToken();
                  message.success('Bearer Token 已通过安全通道复制到剪贴板');
                } catch (e) {
                  message.error(String(e));
                }
              }}
            >
              复制 Token
            </Button>
            <Button
              size="small"
              data-testid="control-api-rotate-btn"
              icon={<RefreshCw size={13} />}
              onClick={async () => {
                await api.rotateControlApiToken();
                await refreshState();
                message.success('已轮换并重新加密生成新的 Bearer Token');
              }}
            >
              轮换 Token
            </Button>
          </Space>
        </div>
      </div>

      {/* MCP Config Card */}
      <div className="luma-surface-card" style={{ padding: '16px 18px', marginBottom: 16 }}>
        <div
          style={{
            display: 'flex',
            alignItems: 'center',
            justifyContent: 'space-between',
            marginBottom: 10,
          }}
        >
          <div style={{ display: 'flex', alignItems: 'center', gap: 8 }}>
            <Terminal size={16} color="var(--luma-accent)" />
            <span style={{ fontSize: 14.5, fontWeight: 650 }}>AI Agent MCP 一键接入（lumactl.exe mcp）</span>
          </div>
          <Button
            size="small"
            type="primary"
            ghost
            icon={<Copy size={13} />}
            onClick={async () => {
              const snippet =
                mcpSnippet ||
                JSON.stringify(
                  {
                    mcpServers: {
                      lumabrowse: {
                        command: 'lumactl.exe',
                        args: ['mcp'],
                      },
                    },
                  },
                  null,
                  2
                );
              await api.copyToClipboard(snippet).catch(() => navigator.clipboard?.writeText(snippet));
              message.success('已复制 MCP 客户端配置 JSON');
            }}
          >
            复制 MCP JSON
          </Button>
        </div>
        <pre
          className="luma-subtle-box luma-selectable"
          style={{
            margin: 0,
            padding: '12px 14px',
            fontSize: 12,
            overflowX: 'auto',
            lineHeight: 1.55,
          }}
        >
          {mcpSnippet ||
            JSON.stringify(
              {
                mcpServers: {
                  lumabrowse: {
                    command: 'lumactl.exe',
                    args: ['mcp'],
                    env: {
                      LUMA_API_URL: `http://127.0.0.1:${port}/api/v1`,
                      LUMA_API_TOKEN: '<从上方复制 Bearer Token>',
                    },
                  },
                },
              },
              null,
              2
            )}
        </pre>
      </div>

      {/* REST API Cheat Sheet */}
      <div className="luma-surface-card" style={{ padding: '14px 16px' }}>
        <div style={{ fontSize: 14.5, fontWeight: 650, marginBottom: 10 }}>常用 REST 控制接口</div>
        <Table
          rowKey="path"
          size="small"
          pagination={false}
          dataSource={ENDPOINTS}
          columns={[
            {
              title: '方法',
              dataIndex: 'method',
              width: 80,
              render: (m: string) => (
                <Tag color={m === 'GET' ? 'green' : 'blue'} style={{ margin: 0 }}>
                  {m}
                </Tag>
              ),
            },
            {
              title: '接口路径',
              dataIndex: 'path',
              width: 260,
              render: (p: string) => <code className="luma-selectable">{p}</code>,
            },
            { title: '说明', dataIndex: 'desc' },
          ]}
        />
      </div>
    </div>
  );
};
