import React, { useCallback, useEffect, useState } from 'react';
import {
  Alert,
  App as AntApp,
  Button,
  Input,
  Modal,
  Popconfirm,
  Progress,
  Select,
  Skeleton,
  Space,
  Tag,
} from 'antd';
import {
  CheckCircle2,
  Cpu,
  Download,
  FolderArchive,
  RefreshCw,
  Settings2,
  ShieldCheck,
  Trash2,
  XCircle,
} from 'lucide-react';
import { api, isTauriRuntime } from '../api/client';
import type { CatalogKernel, EngineFamily } from '../api/types';
import { useAppStore } from '../store/useAppStore';
import { SYSTEM_KERNEL_ID, formatBytes, formatEta } from '../theme/tokens';

export const KernelsPage: React.FC = () => {
  const { message } = AntApp.useApp();
  const { bootstrap, kernelDownloads, refreshState } = useAppStore();

  const [catalog, setCatalog] = useState<CatalogKernel[]>([]);
  const [catalogLoading, setCatalogLoading] = useState(false);

  // Custom exe path modal
  const [pathModalFamily, setPathModalFamily] = useState<EngineFamily | null>(null);
  const [customPathVal, setCustomPathVal] = useState('');

  // Local zip import modal
  const [zipModalOpen, setZipModalOpen] = useState(false);
  const [zipFamily, setZipFamily] = useState<EngineFamily>('chromium');
  const [zipName, setZipName] = useState('Fingerprint-Chromium Local');
  const [zipVersion, setZipVersion] = useState('150');
  const [zipPath, setZipPath] = useState('');
  const [zipBusy, setZipBusy] = useState(false);

  const loadCatalog = useCallback(
    async (force = false) => {
      setCatalogLoading(true);
      try {
        const list = await api.fetchKernelCatalog(force);
        setCatalog(list || []);
      } catch (e) {
        message.error(`拉取内核目录失败：${String(e)}`);
      } finally {
        setCatalogLoading(false);
      }
    },
    [message]
  );

  useEffect(() => {
    void loadCatalog(false);
  }, [loadCatalog]);

  const detected = bootstrap?.detectedEngines ?? [];
  const installed = bootstrap?.installedKernels ?? [];
  const activeMap = bootstrap?.prefs.activeKernels ?? {};
  const activeChromium = detected.find((e) => e.family === 'chromium');
  const activeFpKernel = installed.find(
    (k) => k.family === 'chromium' && k.isFingerprintPatched
  );

  const handleInstallCatalog = async (kernel: CatalogKernel) => {
    try {
      message.info(`开始流式下载 ${kernel.name} (${kernel.version})...`);
      await api.installKernelFromCatalog(kernel);
      await refreshState();
      message.success(`内核「${kernel.name}」安装完成并已就绪`);
    } catch (e) {
      const msg = String(e);
      if (msg.includes('取消')) {
        message.warning('已取消内核下载并清理临时文件');
      } else {
        message.error(`安装内核失败：${msg}`);
      }
    }
  };

  const handleCancelDownload = async (kernelId: string) => {
    try {
      await api.cancelKernelDownload(kernelId);
      message.info('正在中断下载并清理分片...');
    } catch (e) {
      message.error(String(e));
    }
  };

  const handleSaveCustomPath = async () => {
    if (!pathModalFamily) return;
    try {
      await api.setCustomEnginePath(pathModalFamily, customPathVal.trim());
      setPathModalFamily(null);
      await refreshState();
      message.success('已更新自定义内核可执行文件路径');
    } catch (e) {
      message.error(String(e));
    }
  };

  const handlePickZip = async () => {
    if (!isTauriRuntime()) return;
    const { open } = await import('@tauri-apps/plugin-dialog');
    const selected = await open({
      title: '选择本地内核 .zip 压缩包',
      filters: [{ name: 'Kernel ZIP', extensions: ['zip'] }],
    });
    if (selected && !Array.isArray(selected)) {
      setZipPath(selected);
    }
  };

  const handleInstallZip = async () => {
    if (!zipPath.trim()) {
      message.warning('请选择或输入本地 .zip 路径');
      return;
    }
    setZipBusy(true);
    try {
      await api.installKernelFromZip(
        zipFamily,
        zipName.trim() || 'Local Kernel',
        zipVersion.trim() || 'custom',
        zipPath.trim()
      );
      setZipModalOpen(false);
      setZipPath('');
      await refreshState();
      message.success('已成功解压并登记本地真实内核');
    } catch (e) {
      message.error(String(e));
    } finally {
      setZipBusy(false);
    }
  };

  return (
    <div className="luma-page-scroll">
      <Alert
        type="info"
        showIcon
        icon={<ShieldCheck size={17} />}
        style={{ marginBottom: 16, borderRadius: 10 }}
        message="零 WebView2 假浏览壳 · 真实独立内核引擎"
        description="每个隔离窗口均以独立外部进程 + 独立数据目录 + 独立代理桥接启动：默认优先使用 C++ 底层指纹版 Fingerprint-Chromium，其次无缝调用本机 Chrome / Edge / Brave（持久 CDP + 深度 Stealth 注入），并支持高风控场景可选 Camoucat (Gecko C++)。"
      />

      {/* Section 1: Detected Local Engines */}
      <div
        style={{
          display: 'flex',
          alignItems: 'center',
          justifyContent: 'space-between',
          marginBottom: 10,
        }}
      >
        <span style={{ fontSize: 15, fontWeight: 650 }}>本机已探测内核引擎</span>
        <Button size="small" icon={<FolderArchive size={13} />} onClick={() => setZipModalOpen(true)}>
          导入本地 .zip 内核包
        </Button>
      </div>

      <div
        style={{
          display: 'grid',
          gridTemplateColumns: 'repeat(auto-fit, minmax(320px, 1fr))',
          gap: 12,
          marginBottom: 20,
        }}
      >
        {detected.map((eng) => (
          <div
            key={eng.family}
            className="luma-surface-card"
            style={{ padding: '14px 16px', display: 'flex', flexDirection: 'column', gap: 10 }}
          >
            <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', gap: 8 }}>
              <div style={{ display: 'flex', alignItems: 'center', gap: 8 }}>
                <Cpu size={17} color="var(--luma-accent)" />
                <span style={{ fontWeight: 650, fontSize: 14.5 }}>{eng.name}</span>
              </div>
              <Tag color={eng.available ? 'green' : 'default'} style={{ margin: 0 }}>
                {eng.available ? `可用 · ${eng.version || '就绪'}` : '未安装'}
              </Tag>
            </div>
            <div style={{ fontSize: 12, color: 'var(--luma-text-secondary)', wordBreak: 'break-all' }}>
              {eng.available
                ? `${eng.detectedName || eng.name} — ${eng.path}`
                : '暂未在本机探测到该内核，可从下方官方目录一键下载或指定本地 .exe 路径。'}
            </div>
            {eng.fallbackNotice && (
              <Alert
                type="warning"
                showIcon
                data-testid={`kernel-fallback-notice-${eng.family}`}
                message={eng.fallbackNotice}
                style={{ padding: '6px 10px', fontSize: 12 }}
              />
            )}
            <div style={{ display: 'flex', flexWrap: 'wrap', gap: 6 }}>
              {eng.isFingerprintPatched && (
                <Tag color="blue" style={{ margin: 0, fontSize: 11 }}>
                  C++ 底层指纹补丁
                </Tag>
              )}
              {eng.capabilities.map((cap) => (
                <Tag key={cap} style={{ margin: 0, fontSize: 11 }}>
                  {cap}
                </Tag>
              ))}
            </div>
            <div style={{ display: 'flex', justifyContent: 'flex-end' }}>
              <Button
                size="small"
                icon={<Settings2 size={13} />}
                onClick={() => {
                  setPathModalFamily(eng.family);
                  setCustomPathVal(eng.customPath || eng.path || '');
                }}
              >
                指定自定义 .exe 路径
              </Button>
            </div>
          </div>
        ))}
      </div>

      {/* Section 1.5: Kernel Fingerprint Health Check */}
      <div
        className="luma-surface-card"
        data-testid="kernel-health-panel"
        style={{
          padding: '14px 16px',
          marginBottom: 20,
          display: 'flex',
          flexDirection: 'column',
          gap: 10,
        }}
      >
        <div
          style={{
            display: 'flex',
            alignItems: 'center',
            justifyContent: 'space-between',
            flexWrap: 'wrap',
            gap: 8,
          }}
        >
          <div style={{ display: 'flex', alignItems: 'center', gap: 8 }}>
            <ShieldCheck
              size={16}
              color={activeChromium?.isFingerprintPatched ? 'var(--luma-success)' : 'var(--luma-accent)'}
            />
            <span style={{ fontSize: 14.5, fontWeight: 650 }}>内核指纹健康体检</span>
            <Tag
              color={activeChromium?.isFingerprintPatched ? 'green' : 'blue'}
              style={{ margin: 0 }}
            >
              {activeChromium?.isFingerprintPatched
                ? `C++ 底层指纹核激活 · ${activeChromium.version}`
                : `CDP + Stealth 回退模式 · ${activeChromium?.detectedName || 'Chromium'} ${activeChromium?.version || ''}`}
            </Tag>
          </div>
          {activeFpKernel && (
            <span className="tabular-nums" style={{ fontSize: 12, color: 'var(--luma-text-muted)' }}>
              磁盘占用 {formatBytes(activeFpKernel.diskSizeBytes || 0)} · SHA-256{' '}
              {activeFpKernel.sha256 ? `${activeFpKernel.sha256.slice(0, 12)}…` : '已校验'}
            </span>
          )}
        </div>
        <div style={{ fontSize: 12.5, color: 'var(--luma-text-secondary)', lineHeight: 1.55 }}>
          {activeChromium?.isFingerprintPatched
            ? '当前已命中真 C++ 指纹内核：Canvas、WebGL、Audio、ClientRects、Fonts、HardwareConcurrency、Timezone 与 Accept-Language 全部由 Blink/Skia 底层原生直出，自动停用冲突 JS 原型链覆写以杜绝 CreepJS/Worker 穿帮。'
            : activeFpKernel
              ? '当前已手动切换为本机浏览器（CDP + Stealth 注入模式）；本机已安装 C++ 指纹版 Fingerprint-Chromium，可在下方「多版本内核快速切换」中一键切回零 JS 谎言底层指纹核。'
              : '当前本机尚未安装 C++ 指纹版 Fingerprint-Chromium，系统正以持久 CDP + Stealth 注入模式运行本机浏览器。建议从下方目录一键下载安装 Fingerprint-Chromium 获得零 JS 谎言的底层防关联能力。'}
        </div>
        <div style={{ display: 'flex', flexWrap: 'wrap', gap: 6 }}>
          {[
            { label: '--fingerprint=<seed>', ok: Boolean(activeChromium?.isFingerprintPatched) },
            { label: '--fingerprint-platform / brand=Chrome', ok: Boolean(activeChromium?.isFingerprintPatched) },
            { label: '--fingerprint-hardware-concurrency', ok: Boolean(activeChromium?.isFingerprintPatched) },
            { label: '--timezone / --lang / --accept-lang', ok: Boolean(activeChromium?.isFingerprintPatched) },
            { label: '--disable-non-proxied-udp (WebRTC 防泄漏)', ok: true },
            { label: '--disable-blink-features=AutomationControlled', ok: true },
          ].map((item) => (
            <Tag
              key={item.label}
              color={item.ok ? 'green' : 'default'}
              style={{ margin: 0, fontSize: 11.5 }}
            >
              {item.ok ? '✓ ' : '○ '}
              {item.label}
            </Tag>
          ))}
        </div>
      </div>

      {/* Section 2: Installed Managed & Switchable Local Kernels */}
      {(installed.length > 0 || activeChromium?.systemPath) && (
        <div style={{ marginBottom: 20 }} data-testid="switchable-kernels-section">
          <div style={{ fontSize: 15, fontWeight: 650, marginBottom: 10 }}>
            多版本内核快速切换 ({installed.length + (activeChromium?.systemPath ? 1 : 0)})
          </div>
          <div style={{ display: 'flex', flexDirection: 'column', gap: 8 }}>
            {installed.map((k) => {
              const isActive =
                activeMap[k.family] === k.id ||
                (!activeMap[k.family] &&
                  detected.find((d) => d.family === k.family)?.activeKernelId === k.id);
              return (
                <div
                  key={k.id}
                  data-testid={`kernel-row-${k.id}`}
                  className="luma-subtle-box"
                  style={{
                    padding: '11px 14px',
                    display: 'flex',
                    alignItems: 'center',
                    justifyContent: 'space-between',
                    gap: 12,
                  }}
                >
                  <div style={{ minWidth: 0, flex: 1 }}>
                    <div style={{ fontWeight: 600, display: 'flex', alignItems: 'center', gap: 8, flexWrap: 'wrap' }}>
                      <span>
                        {k.name} · v{k.version}
                      </span>
                      <Tag color={k.family === 'camoucat' ? 'purple' : 'blue'} style={{ margin: 0 }}>
                        {k.family}
                      </Tag>
                      {k.isFingerprintPatched && (
                        <Tag icon={<ShieldCheck size={11} />} color="green" style={{ margin: 0 }}>
                          C++ 指纹内核
                        </Tag>
                      )}
                      {k.sha256 && (
                        <Tag color="cyan" style={{ margin: 0 }}>
                          SHA-256 已校验
                        </Tag>
                      )}
                      {isActive && (
                        <Tag
                          data-testid={`kernel-active-tag-${k.id}`}
                          icon={<CheckCircle2 size={11} />}
                          color="processing"
                          style={{ margin: 0 }}
                        >
                          当前默认激活
                        </Tag>
                      )}
                    </div>
                    <div
                      className="tabular-nums"
                      title={k.executable}
                      style={{
                        fontSize: 11.5,
                        color: 'var(--luma-text-muted)',
                        marginTop: 3,
                        overflow: 'hidden',
                        textOverflow: 'ellipsis',
                        whiteSpace: 'nowrap',
                      }}
                    >
                      {k.executable}
                      {k.diskSizeBytes ? ` · 占用 ${formatBytes(k.diskSizeBytes)}` : ''}
                      {k.sha256 ? ` · SHA256 ${k.sha256.slice(0, 16)}…` : ''}
                    </div>
                  </div>
                  <Space size={6} style={{ flexShrink: 0 }}>
                    {!isActive && (
                      <Button
                        size="small"
                        type="primary"
                        ghost
                        data-testid={`activate-kernel-${k.id}`}
                        onClick={async () => {
                          await api.setActiveKernel(k.family, k.id);
                          await refreshState();
                          message.success(`已设为 ${k.family} 默认激活内核`);
                        }}
                      >
                        设为默认
                      </Button>
                    )}
                    <Popconfirm
                      title={`删除托管内核「${k.name}」？`}
                      onConfirm={async () => {
                        await api.removeInstalledKernel(k.id);
                        await refreshState();
                        message.success('已删除托管内核');
                      }}
                    >
                      <Button
                        size="small"
                        danger
                        aria-label={`卸载内核 ${k.name}`}
                        icon={<Trash2 size={13} />}
                      />
                    </Popconfirm>
                  </Space>
                </div>
              );
            })}
            {activeChromium?.systemPath && (
              <div
                data-testid="kernel-row-system-chromium"
                className="luma-subtle-box"
                style={{
                  padding: '11px 14px',
                  display: 'flex',
                  alignItems: 'center',
                  justifyContent: 'space-between',
                  gap: 12,
                  flexWrap: 'wrap',
                }}
              >
                <div>
                  <div style={{ fontWeight: 600, display: 'flex', alignItems: 'center', gap: 8, flexWrap: 'wrap' }}>
                    <span>
                      本机系统内核 · {activeChromium.systemName || 'Chromium'}{' '}
                      {activeChromium.systemVersion ? `v${activeChromium.systemVersion}` : ''}
                    </span>
                    <Tag color="default" style={{ margin: 0 }}>
                      chromium · CDP + Stealth
                    </Tag>
                    {(activeMap.chromium === SYSTEM_KERNEL_ID ||
                      activeChromium.activeKernelId === SYSTEM_KERNEL_ID) && (
                      <Tag
                        data-testid="kernel-active-tag-system"
                        icon={<CheckCircle2 size={11} />}
                        color="processing"
                        style={{ margin: 0 }}
                      >
                        当前默认激活
                      </Tag>
                    )}
                  </div>
                  <div className="tabular-nums" style={{ fontSize: 11.5, color: 'var(--luma-text-muted)', marginTop: 3 }}>
                    {activeChromium.systemPath}
                  </div>
                </div>
                {activeMap.chromium !== SYSTEM_KERNEL_ID &&
                  activeChromium.activeKernelId !== SYSTEM_KERNEL_ID && (
                    <Button
                      size="small"
                      data-testid="activate-kernel-system"
                      onClick={async () => {
                        await api.setActiveKernel('chromium', SYSTEM_KERNEL_ID);
                        await refreshState();
                        message.success(
                          `已切换默认 Chromium 为本机 ${activeChromium.systemName || 'Chrome'}`
                        );
                      }}
                    >
                      切换为默认
                    </Button>
                  )}
              </div>
            )}
          </div>
        </div>
      )}

      {/* Section 3: Online GitHub Releases Catalog */}
      <div
        style={{
          display: 'flex',
          alignItems: 'center',
          justifyContent: 'space-between',
          marginBottom: 10,
        }}
      >
        <span style={{ fontSize: 15, fontWeight: 650 }}>官方独立内核在线目录</span>
        <Button
          size="small"
          icon={<RefreshCw size={13} />}
          loading={catalogLoading}
          onClick={() => void loadCatalog(true)}
        >
          刷新 GitHub Releases
        </Button>
      </div>

      <div style={{ display: 'flex', flexDirection: 'column', gap: 10 }}>
        {catalogLoading && catalog.length === 0 && (
          <>
            {[0, 1].map((idx) => (
              <div key={idx} className="luma-surface-card" style={{ padding: '14px 16px' }}>
                <Skeleton active title={{ width: '42%' }} paragraph={{ rows: 2 }} />
              </div>
            ))}
          </>
        )}
        {catalog.map((item) => {
          const dl = kernelDownloads[item.id];
          const isInstalled = installed.some((k) => k.id === item.id);
          return (
            <div
              key={item.id}
              className="luma-surface-card"
              style={{ padding: '14px 16px', display: 'flex', flexDirection: 'column', gap: 8 }}
            >
              <div
                style={{
                  display: 'flex',
                  alignItems: 'center',
                  justifyContent: 'space-between',
                  gap: 12,
                  flexWrap: 'wrap',
                }}
              >
                <div>
                  <div style={{ display: 'flex', alignItems: 'center', gap: 8, flexWrap: 'wrap' }}>
                    <span style={{ fontWeight: 650, fontSize: 14 }}>{item.name}</span>
                    <Tag className="tabular-nums" style={{ margin: 0 }}>
                      v{item.version}
                    </Tag>
                    {item.recommended && (
                      <Tag color="blue" style={{ margin: 0 }}>
                        推荐
                      </Tag>
                    )}
                    <Tag style={{ margin: 0 }}>{item.sizeHint}</Tag>
                    <Tag color={item.source === 'github-live' ? 'green' : 'default'} style={{ margin: 0 }}>
                      {item.source === 'github-live' ? 'GitHub 实时源' : '内置镜像目录'}
                    </Tag>
                  </div>
                  <div style={{ fontSize: 12, color: 'var(--luma-text-secondary)', marginTop: 4 }}>
                    {item.notes}
                  </div>
                </div>
                <Space size={6}>
                  {dl && !dl.done && (
                    <Button
                      size="small"
                      danger
                      data-testid={`cancel-dl-btn-${item.id}`}
                      icon={<XCircle size={13} />}
                      onClick={() => void handleCancelDownload(item.id)}
                    >
                      取消下载
                    </Button>
                  )}
                  <Button
                    type={item.recommended ? 'primary' : 'default'}
                    icon={<Download size={14} />}
                    data-testid={`install-catalog-btn-${item.id}`}
                    disabled={Boolean(dl && !dl.done) || isInstalled}
                    onClick={() => void handleInstallCatalog(item)}
                  >
                    {isInstalled ? '已安装' : dl && !dl.done ? `${dl.stage} ${dl.percent}%` : '下载并安装'}
                  </Button>
                </Space>
              </div>
              {dl && !dl.done && (
                <div data-testid={`kernel-dl-progress-${item.id}`}>
                  <Progress
                    percent={dl.percent}
                    size="small"
                    status="active"
                    format={() => {
                      const speed =
                        dl.speedBytesPerSec && dl.speedBytesPerSec > 0
                          ? ` · ${formatBytes(dl.speedBytesPerSec)}/s`
                          : '';
                      const eta = formatEta(dl.etaSeconds);
                      return `${dl.stage} · ${formatBytes(dl.downloadedBytes)}${
                        dl.totalBytes ? ` / ${formatBytes(dl.totalBytes)}` : ''
                      }${speed}${eta ? ` · ${eta}` : ''}`;
                    }}
                  />
                </div>
              )}
              {dl?.error && <Alert type="error" message={dl.error} showIcon />}
            </div>
          );
        })}
      </div>

      <Modal
        title={`自定义 ${pathModalFamily === 'camoucat' ? 'Camoucat' : 'Chromium'} 可执行文件路径`}
        open={Boolean(pathModalFamily)}
        onCancel={() => setPathModalFamily(null)}
        onOk={() => void handleSaveCustomPath()}
        okText="保存路径"
      >
        <Input
          placeholder="例如 C:\Program Files\Google\Chrome\Application\chrome.exe（留空恢复自动探测）"
          value={customPathVal}
          onChange={(e) => setCustomPathVal(e.target.value)}
        />
      </Modal>

      <Modal
        title="导入本地内核 .zip 压缩包"
        open={zipModalOpen}
        onCancel={() => setZipModalOpen(false)}
        onOk={() => void handleInstallZip()}
        confirmLoading={zipBusy}
        okText="解压并安装"
      >
        <Space direction="vertical" style={{ width: '100%' }} size={10}>
          <Select
            style={{ width: '100%' }}
            value={zipFamily}
            onChange={setZipFamily}
            options={[
              { value: 'chromium', label: 'Chromium / Fingerprint-Chromium' },
              { value: 'camoucat', label: 'Camoucat (Gecko)' },
            ]}
          />
          <Input
            placeholder="显示名称"
            value={zipName}
            onChange={(e) => setZipName(e.target.value)}
          />
          <Input
            placeholder="版本号（如 150.0.7871.186）"
            value={zipVersion}
            onChange={(e) => setZipVersion(e.target.value)}
          />
          <Space.Compact style={{ width: '100%' }}>
            <Input
              placeholder="本地 .zip 压缩包路径"
              value={zipPath}
              onChange={(e) => setZipPath(e.target.value)}
            />
            <Button onClick={() => void handlePickZip()}>浏览</Button>
          </Space.Compact>
        </Space>
      </Modal>
    </div>
  );
};
