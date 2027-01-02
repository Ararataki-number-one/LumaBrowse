import { guardAction } from '../../runtime/actions';
import { Activity, Check, Cpu, Globe, Plus, ShieldCheck, X } from 'lucide-react';
import { api } from '../../api/client';
import type { EngineFamily } from '../../api/types';
import {
  Badge,
  Button,
  Input,
  Popover,
  SegmentedTabs,
  Select,
  Separator,
  Switch,
  toast,
} from '../../components/ui';
import { cn } from '../../lib/cn';
import { KEEP_PROXY_SENTINEL } from '../../theme/tokens';

import { SCENE_PRESETS } from './presets';
import { type ProfileEditorPageModel } from './useProfileEditorPageModel';

export function BasicSettings({ model }: { model: ProfileEditorPageModel }) {
  const {
    bootstrap,
    editingProfileId,
    refreshState,
    existingProfile,
    config,
    setConfig,
    batchCount,
    setBatchCount,
    routeOptions,
    selectedRouteId,
    setSelectedRouteId,
    customProxyInput,
    setCustomProxyInput,
    syncGeo,
    setSyncGeo,
    deleteTplName,
    setDeleteTplName,
    activeSceneId,
    probingCustomProxy,
    tagInputVal,
    setTagInputVal,
    handleProbeCustomProxy,
    applyScenePreset,
    chromiumEngine,
    camoucatEngine,
    servoEngine,
    allTagOptions,
    noiseStrategy,
    handleApplyNoiseStrategy,
    addCustomTag,
  } = model;

  const engines = [
    {
      id: 'chromium' as EngineFamily,
      title: 'Chromium / Chrome',
      ready: Boolean(chromiumEngine?.available),
      meta: chromiumEngine?.available
        ? `${chromiumEngine.detectedName || 'Chromium'} ${chromiumEngine.version}`
        : '可在内核中心一键安装',
      tag: '主力推荐',
    },
    {
      id: 'camoucat' as EngineFamily,
      title: 'Camoucat (Gecko)',
      ready: Boolean(camoucatEngine?.available),
      meta: camoucatEngine?.available
        ? `Camoucat ${camoucatEngine.version}`
        : 'C++ Gecko 高风控内核',
      tag: '高风控',
    },
    {
      id: 'servo' as EngineFamily,
      title: 'Servo (Rust)',
      ready: Boolean(servoEngine?.available),
      meta: servoEngine?.available
        ? `Servo ${servoEngine.version || 'Rust'}`
        : 'Rust 并行 + 46 项指纹',
      tag: 'Rust 实验',
    },
  ];

  return (
    <>
      {/* Section 1: Basic Identity & Scene Presets */}
      <section id="ed-sec-basic" className="flex flex-col gap-4">
        <div className="flex flex-col gap-0.5">
          <h3 className="m-0 text-[14px] font-semibold text-ink">基础信息与一键场景</h3>
          <p className="m-0 text-[12px] text-ink-muted leading-relaxed">
            填写窗口标识或套用业务场景预设，底层 46 项指纹自动保持跨层一致性。
          </p>
        </div>

        {/* Scene Presets */}
        <div className="flex flex-wrap items-center gap-1.5">
          <span className="text-[12px] text-ink-muted mr-0.5">一键场景：</span>
          {SCENE_PRESETS.map((preset) => (
            <button
              key={preset.id}
              type="button"
              data-testid={`scene-preset-${preset.id}`}
              onClick={() => void applyScenePreset(preset)}
              className={cn(
                'inline-flex h-7 items-center rounded-full px-3 text-[12px] font-medium transition-colors cursor-pointer',
                activeSceneId === preset.id
                  ? 'bg-accent-soft text-accent'
                  : 'bg-subtle text-ink-secondary hover:bg-hover hover:text-ink'
              )}
            >
              {preset.label}
            </button>
          ))}
        </div>

        {/* Custom Templates Bar */}
        {(bootstrap?.templates?.length ?? 0) > 0 && (
          <div data-testid="custom-templates-bar" className="flex flex-wrap items-center gap-1.5">
            <span className="text-[12px] text-ink-muted mr-0.5">我的模板：</span>
            {(bootstrap?.templates ?? []).map((tpl) => (
              <span
                key={tpl.name}
                className="inline-flex h-6 items-center gap-1 rounded-full bg-subtle px-2.5 text-[11.5px] text-ink-secondary hover:bg-hover"
              >
                <button
                  type="button"
                  onClick={() => {
                    setConfig(structuredClone({ ...tpl, name: config.name }));
                    toast.success(`已套用自定义模板「${tpl.name}」`);
                  }}
                  className="cursor-pointer hover:text-ink"
                >
                  {tpl.name}
                </button>
                <Popover
                  open={deleteTplName === tpl.name}
                  onOpenChange={(open) => setDeleteTplName(open ? tpl.name : null)}
                  align="start"
                  trigger={
                    <button
                      type="button"
                      aria-label={`删除模板 ${tpl.name}`}
                      className="inline-flex opacity-65 hover:opacity-100 hover:text-danger cursor-pointer"
                    >
                      <X className="h-3 w-3" />
                    </button>
                  }
                  content={
                    <div style={{ width: 196 }} className="flex flex-col gap-2">
                      <div className="text-[12px] font-semibold text-ink">
                        删除模板「{tpl.name}」？
                      </div>
                      <div className="flex justify-end gap-1.5">
                        <Button size="xs" variant="outline" onClick={() => setDeleteTplName(null)}>
                          取消
                        </Button>
                        <Button
                          size="xs"
                          variant="danger"
                          onClick={guardAction(async () => {
                            setDeleteTplName(null);
                            await api.deleteTemplate(tpl.name);
                            await refreshState();
                            toast.success(`已删除模板「${tpl.name}」`);
                          })}
                        >
                          删除
                        </Button>
                      </div>
                    </div>
                  }
                />
              </span>
            ))}
          </div>
        )}

        {/* Name & Batch Count */}
        <div
          className={cn(
            'grid gap-3',
            editingProfileId > 0 ? 'grid-cols-1' : 'grid-cols-1 sm:grid-cols-4'
          )}
        >
          <div className={cn('flex flex-col gap-1.5', editingProfileId === 0 && 'sm:col-span-3')}>
            <label className="text-[12px] font-medium text-ink">窗口名称</label>
            <Input
              data-testid="editor-name-input"
              placeholder="例如：Amazon JP 旗舰店 01"
              value={config.name}
              onChange={(e) => setConfig((prev) => ({ ...prev, name: e.target.value }))}
            />
          </div>
          {editingProfileId === 0 && (
            <div className="flex flex-col gap-1.5">
              <label className="text-[12px] font-medium text-ink">批量创建数</label>
              <Input
                type="number"
                min={1}
                max={100}
                className="tabular-nums"
                value={String(batchCount)}
                onChange={(e) =>
                  setBatchCount(Math.max(1, Math.min(100, Number(e.target.value) || 1)))
                }
              />
            </div>
          )}
        </div>

        {/* Project & Note */}
        <div className="grid grid-cols-1 sm:grid-cols-2 gap-3">
          <div className="flex flex-col gap-1.5">
            <label className="text-[12px] font-medium text-ink">所属项目</label>
            <Select
              aria-label="所属项目"
              className="w-full"
              value={config.group || '__default__'}
              onValueChange={(v) =>
                setConfig((prev) => ({
                  ...prev,
                  group: !v || v === '__default__' ? '' : v,
                }))
              }
              options={(bootstrap?.projects ?? [{ name: '', label: '默认项目' }]).map((pr) => ({
                value: pr.name || '__default__',
                label: pr.label,
              }))}
            />
          </div>
          <div className="flex flex-col gap-1.5">
            <label className="text-[12px] font-medium text-ink">业务备注</label>
            <Input
              placeholder="业务用途或店铺标识"
              value={config.note}
              onChange={(e) => setConfig((prev) => ({ ...prev, note: e.target.value }))}
            />
          </div>
        </div>

        {/* Tags */}
        <div className="flex flex-col gap-2">
          <label className="text-[12px] font-medium text-ink">分类标签</label>
          <div className="flex flex-wrap items-center gap-1.5">
            {config.tags.map((t) => (
              <span
                key={t}
                className="inline-flex h-6 items-center gap-1 rounded-full bg-accent-soft px-2.5 text-[11.5px] font-medium text-accent"
              >
                <span>{t}</span>
                <button
                  type="button"
                  aria-label={`移除标签 ${t}`}
                  onClick={() =>
                    setConfig((prev) => ({
                      ...prev,
                      tags: prev.tags.filter((x) => x !== t),
                    }))
                  }
                  className="cursor-pointer hover:opacity-75"
                >
                  <X className="h-3 w-3" />
                </button>
              </span>
            ))}
            <div className="flex items-center gap-1">
              <Input
                size="sm"
                style={{ width: 144 }}
                placeholder="输入标签回车"
                value={tagInputVal}
                onChange={(e) => setTagInputVal(e.target.value)}
                onKeyDown={(e) => {
                  if (e.key === 'Enter') {
                    e.preventDefault();
                    addCustomTag();
                  }
                }}
              />
              <Button size="sm" variant="outline" aria-label="添加标签" onClick={addCustomTag}>
                <Plus className="h-3.5 w-3.5" />
              </Button>
            </div>
            {allTagOptions
              .filter((t) => !config.tags.includes(t))
              .slice(0, 6)
              .map((t) => (
                <button
                  key={t}
                  type="button"
                  onClick={() => setConfig((prev) => ({ ...prev, tags: [...prev.tags, t] }))}
                  className="h-6 rounded-full bg-subtle px-2.5 text-[11.5px] text-ink-muted hover:bg-hover hover:text-ink cursor-pointer"
                >
                  + {t}
                </button>
              ))}
          </div>
        </div>
      </section>

      {/* Section 2: Independent Browser Kernel (Balanced 3-Column Row) */}
      <section id="ed-sec-engine" className="border-t border-hairline pt-6 flex flex-col gap-3">
        <div className="flex items-center gap-2">
          <Cpu className="h-4 w-4 text-accent" />
          <h3 className="m-0 text-[14px] font-semibold text-ink">独立内核引擎</h3>
        </div>
        <div className="grid grid-cols-1 sm:grid-cols-3 gap-2.5">
          {engines.map((eng) => {
            const active = config.runtime === eng.id;
            return (
              <button
                key={eng.id}
                type="button"
                onClick={() => setConfig((prev) => ({ ...prev, runtime: eng.id }))}
                className={cn(
                  'flex flex-col gap-1.5 rounded-[10px] border p-3 text-left transition-colors cursor-pointer',
                  active
                    ? 'border-accent bg-accent-soft'
                    : 'border-transparent bg-subtle/60 hover:bg-hover'
                )}
              >
                <div className="flex items-center justify-between gap-2">
                  <span className="text-[12.5px] font-semibold text-ink truncate">{eng.title}</span>
                  <span
                    className={cn(
                      'inline-flex h-4 w-4 shrink-0 items-center justify-center rounded-full',
                      active ? 'bg-accent text-white' : 'border border-strong bg-canvas'
                    )}
                  >
                    {active && <Check className="h-2.5 w-2.5" strokeWidth={3} />}
                  </span>
                </div>
                <div className="text-[11.5px] text-ink-secondary leading-relaxed">
                  {eng.meta}
                </div>
                <div className="flex items-center gap-1.5 pt-0.5 text-[11px] text-ink-muted">
                  <span
                    className={cn(
                      'h-1.5 w-1.5 rounded-full',
                      eng.ready ? 'bg-success' : 'bg-ink-muted'
                    )}
                  />
                  <span>{eng.ready ? '已就绪' : '未安装'}</span>
                  <span>·</span>
                  <span>{eng.tag}</span>
                </div>
              </button>
            );
          })}
        </div>
      </section>

      {/* Section 3: Proxy & Noise Strategy */}
      <section id="ed-sec-proxy" className="border-t border-hairline pt-6 flex flex-col gap-3.5">
        <div className="flex flex-wrap items-center justify-between gap-2">
          <div className="flex items-center gap-2">
            <Globe className="h-4 w-4 text-accent" />
            <h3 className="m-0 text-[14px] font-semibold text-ink">代理出口与底层防追踪</h3>
          </div>
          {existingProfile?.hasProxyAuth && config.proxy === KEEP_PROXY_SENTINEL && (
            <div className="flex items-center gap-2">
              <Badge variant="success">
                <ShieldCheck className="h-3 w-3" />
                <span>已保留 DPAPI 加密代理</span>
              </Badge>
              <button
                type="button"
                onClick={() => {
                  setConfig((prev) => ({ ...prev, proxy: '' }));
                  setCustomProxyInput('');
                  setSelectedRouteId('');
                }}
                className="text-[12px] text-danger hover:underline cursor-pointer"
              >
                清除代理
              </button>
            </div>
          )}
        </div>

        <div className="flex flex-col gap-2.5">
          <div className="flex flex-col gap-1.5">
            <label className="text-[12px] font-medium text-ink">代理 IP 库线路（推荐）</label>
            <Select
              allowClear
              data-testid="editor-route-select"
              aria-label="从代理库选择线路"
              className="w-full"
              placeholder="直连本机网络，或从代理 IP 库选择独立线路"
              value={selectedRouteId || null}
              onValueChange={(v) => {
                setSelectedRouteId(v || '');
                if (v) setCustomProxyInput('');
              }}
              options={routeOptions}
            />
          </div>

          <div className="flex flex-col gap-1.5">
            <label className="text-[12px] font-medium text-ink">自定义代理地址</label>
            <div className="flex items-center gap-2">
              <Input
                containerClassName="flex-1"
                data-testid="editor-custom-proxy-input"
                placeholder="粘贴自定义代理（socks5://user:pass@ip:port 或 http://...）"
                value={customProxyInput}
                onChange={(e) => {
                  setCustomProxyInput(e.target.value);
                  if (e.target.value.trim()) setSelectedRouteId('');
                }}
              />
              <Button
                size="md"
                variant="outline"
                data-testid="editor-probe-proxy-btn"
                loading={probingCustomProxy}
                disabled={!customProxyInput.trim()}
                onClick={() => void handleProbeCustomProxy()}
              >
                <Activity className="h-3.5 w-3.5" />
                <span>探活同步</span>
              </Button>
            </div>
          </div>
        </div>

        {/* Grouped Quiet Tonal Controls (macOS / Linear style) */}
        <div className="rounded-[10px] bg-subtle/60 px-4 py-1 flex flex-col">
          <div className="flex items-center justify-between gap-3 py-2.5">
            <div className="min-w-0">
              <div className="text-[12.5px] font-medium text-ink">按出口地区自动对齐时区与语言</div>
              <div className="text-[11.5px] text-ink-muted leading-relaxed">
                切换代理线路后自动同步地理时区与首选语言列表
              </div>
            </div>
            <Switch
              size="sm"
              aria-label="按代理地区对齐时区与语言"
              checked={syncGeo}
              onCheckedChange={setSyncGeo}
            />
          </div>

          <Separator />

          <div className="flex flex-wrap items-center justify-between gap-3 py-2.5">
            <div className="min-w-0">
              <div className="text-[12.5px] font-medium text-ink">C++ 底层噪点策略</div>
              <div className="text-[11.5px] text-ink-muted leading-relaxed">
                在多号防关联与高兼容零噪点直通间一键切换
              </div>
            </div>
            <div data-testid="noise-strategy-toggle">
              <SegmentedTabs
                value={noiseStrategy}
                onValueChange={(v) => handleApplyNoiseStrategy(v as 'balanced' | 'zero_noise')}
                items={[
                  { value: 'balanced', label: '均衡防追踪（推荐）' },
                  { value: 'zero_noise', label: '高兼容零噪点直通' },
                ]}
              />
            </div>
          </div>
        </div>
      </section>
    </>
  );
}
