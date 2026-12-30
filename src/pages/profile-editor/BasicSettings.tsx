import { guardAction } from '../../runtime/actions';
import {
  Activity,
  Check,
  Cpu,
  Dices,
  Download,
  Globe,
  Plus,
  ShieldCheck,
  Upload,
  X,
} from 'lucide-react';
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
    handleRandomize,
    fp,
    chromiumEngine,
    camoucatEngine,
    servoEngine,
    allTagOptions,
    noiseStrategy,
    handleApplyNoiseStrategy,
    handleOpenExportPreset,
    handleOpenImportPreset,
    addCustomTag,
  } = model;
  return (
    <>
      {/* Quick Mode Card */}
      <section className="rounded-[12px] border border-hairline bg-canvas p-4 flex flex-col gap-3.5">
        <div className="flex flex-wrap items-start justify-between gap-2.5">
          <div>
            <h2 className="m-0 text-[15px] font-semibold text-ink">基础环境与 46 项指纹配置</h2>
            <p className="m-0 mt-0.5 text-[12px] text-ink-muted">
              填写名称、选择真实独立内核与代理即可开箱使用；底层 46 项指纹自动保持一致性。
            </p>
          </div>
          <div className="flex flex-wrap items-center gap-1.5">
            {(bootstrap?.templates?.length ?? 0) > 0 && (
              <Select
                size="sm"
                placeholder="套用已存模板"
                aria-label="套用已存模板"
                className="w-[148px]"
                value={null}
                onValueChange={(name) => {
                  if (!name) return;
                  const found = bootstrap?.templates.find((t) => t.name === name);
                  if (found) {
                    setConfig(structuredClone({ ...found, name: config.name }));
                    toast.success(`已套用模板「${name}」`);
                  }
                }}
                options={(bootstrap?.templates ?? []).map((t) => ({
                  value: t.name,
                  label: t.name,
                }))}
              />
            )}
            <Button
              size="xs"
              variant="outline"
              data-testid="fp-preset-import-btn"
              onClick={handleOpenImportPreset}
            >
              <Upload className="h-3 w-3" />
              <span>导入预设</span>
            </Button>
            <Button
              size="xs"
              variant="outline"
              data-testid="fp-preset-export-btn"
              onClick={handleOpenExportPreset}
            >
              <Download className="h-3 w-3" />
              <span>导出预设</span>
            </Button>
            <Button size="xs" variant="secondary" onClick={() => void handleRandomize(fp.os, 'all')}>
              <Dices className="h-3.5 w-3.5" />
              <span>随机指纹</span>
            </Button>
          </div>
        </div>

        {/* Scene Presets */}
        <div className="flex flex-wrap items-center gap-1.5">
          <span className="text-[11.5px] text-ink-muted">一键场景预设：</span>
          {SCENE_PRESETS.map((preset) => (
            <button
              key={preset.id}
              type="button"
              data-testid={`scene-preset-${preset.id}`}
              onClick={() => void applyScenePreset(preset)}
              className={cn(
                'inline-flex h-6 items-center rounded-full border px-2.5 text-[11.5px] font-medium transition-colors cursor-pointer',
                activeSceneId === preset.id
                  ? 'bg-accent-soft border-accent/35 text-accent'
                  : 'bg-subtle border-hairline text-ink-secondary hover:bg-hover hover:text-ink'
              )}
            >
              {preset.label}
            </button>
          ))}
        </div>

        {/* Custom Templates Bar */}
        {(bootstrap?.templates?.length ?? 0) > 0 && (
          <div data-testid="custom-templates-bar" className="flex flex-wrap items-center gap-1.5">
            <span className="text-[11.5px] text-ink-muted">我的自定义模板：</span>
            {(bootstrap?.templates ?? []).map((tpl) => (
              <span
                key={tpl.name}
                className="inline-flex h-6 items-center gap-1 rounded-full bg-subtle border border-hairline px-2 text-[11.5px] text-ink-secondary hover:bg-hover"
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
                    <div className="w-[196px] flex flex-col gap-2">
                      <div className="text-[12px] font-semibold text-ink">删除模板「{tpl.name}」？</div>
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
            editingProfileId > 0 ? 'grid-cols-1' : 'grid-cols-1 sm:grid-cols-[1fr_132px]'
          )}
        >
          <div className="flex flex-col gap-1">
            <label className="text-[12px] font-medium text-ink">窗口名称</label>
            <Input
              data-testid="editor-name-input"
              placeholder="例如：Amazon JP 旗舰店 01"
              value={config.name}
              onChange={(e) => setConfig((prev) => ({ ...prev, name: e.target.value }))}
            />
          </div>
          {editingProfileId === 0 && (
            <div className="flex flex-col gap-1">
              <label className="text-[12px] font-medium text-ink">批量创建数</label>
              <Input
                type="number"
                min={1}
                max={100}
                className="tabular-nums"
                value={String(batchCount)}
                onChange={(e) => setBatchCount(Math.max(1, Math.min(100, Number(e.target.value) || 1)))}
              />
            </div>
          )}
        </div>

        {/* Project, Tags, Note */}
        <div className="grid grid-cols-1 sm:grid-cols-3 gap-3">
          <div className="flex flex-col gap-1">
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
          <div className="flex flex-col gap-1">
            <label className="text-[12px] font-medium text-ink">备注</label>
            <Input
              placeholder="业务用途或店铺标识"
              value={config.note}
              onChange={(e) => setConfig((prev) => ({ ...prev, note: e.target.value }))}
            />
          </div>
          <div className="flex flex-col gap-1">
            <label className="text-[12px] font-medium text-ink">添加标签</label>
            <div className="flex items-center gap-1">
              <Input
                containerClassName="flex-1"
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
              <Button size="icon" variant="outline" aria-label="添加标签" onClick={addCustomTag}>
                <Plus className="h-3.5 w-3.5" />
              </Button>
            </div>
          </div>
        </div>

        {(config.tags.length > 0 || allTagOptions.length > 0) && (
          <div className="flex flex-wrap items-center gap-1.5">
            {config.tags.map((t) => (
              <span
                key={t}
                className="inline-flex items-center gap-1 rounded-full bg-accent-soft border border-accent/30 px-2 py-0.5 text-[11px] font-medium text-accent"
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
                  <X className="h-2.5 w-2.5" />
                </button>
              </span>
            ))}
            {allTagOptions
              .filter((t) => !config.tags.includes(t))
              .slice(0, 8)
              .map((t) => (
                <button
                  key={t}
                  type="button"
                  onClick={() => setConfig((prev) => ({ ...prev, tags: [...prev.tags, t] }))}
                  className="rounded-full bg-subtle border border-hairline px-2 py-0.5 text-[11px] text-ink-muted hover:bg-hover hover:text-ink cursor-pointer"
                >
                  + {t}
                </button>
              ))}
          </div>
        )}

        <Separator />

        {/* Engine Selection */}
        <div className="flex flex-col gap-2">
          <div className="flex items-center gap-1.5 text-[12.5px] font-semibold text-ink">
            <Cpu className="h-3.5 w-3.5 text-accent" />
            <span>真实独立内核引擎</span>
          </div>
          <div className="grid grid-cols-1 sm:grid-cols-2 gap-2.5">
            {(
              [
                {
                  id: 'chromium' as EngineFamily,
                  title: 'Fingerprint-Chromium / Chrome',
                  desc: chromiumEngine?.available
                    ? `就绪 · ${chromiumEngine.detectedName || 'Chromium'} ${chromiumEngine.version}`
                    : '未检测到本地 Chromium 内核，可前往内核中心一键下载',
                },
                {
                  id: 'camoucat' as EngineFamily,
                  title: 'Camoucat (Gecko C++ 高风控)',
                  desc: camoucatEngine?.available
                    ? `就绪 · Camoucat ${camoucatEngine.version}`
                    : '可选 Gecko 底层指纹内核（内核中心支持在线安装）',
                },
                {
                  id: 'servo' as EngineFamily,
                  title: 'Servo (Rust 原生并行 + 46 项指纹)',
                  desc: servoEngine?.available
                    ? `就绪 · Servo ${servoEngine.version || 'Rust'}（46 项指纹注入 + 代理桥 + 定时更新/维修）`
                    : 'Rust 并行排版与 46 项指纹引擎（内核中心支持一键安装与定时更新）',
                },
              ] as const
            ).map((eng) => {
              const active = config.runtime === eng.id;
              return (
                <button
                  key={eng.id}
                  type="button"
                  onClick={() => setConfig((prev) => ({ ...prev, runtime: eng.id }))}
                  className={cn(
                    'flex items-start gap-2.5 rounded-[10px] border p-3 text-left transition-all cursor-pointer',
                    active
                      ? 'border-accent bg-accent-soft/60'
                      : 'border-hairline bg-subtle/50 hover:border-strong'
                  )}
                >
                  <span
                    className={cn(
                      'mt-0.5 inline-flex h-4 w-4 shrink-0 items-center justify-center rounded-full border',
                      active ? 'border-accent bg-accent text-white' : 'border-strong bg-canvas'
                    )}
                  >
                    {active && <Check className="h-2.5 w-2.5" strokeWidth={3} />}
                  </span>
                  <div className="min-w-0">
                    <div className="text-[12.5px] font-semibold text-ink">{eng.title}</div>
                    <div className="mt-0.5 text-[11.5px] text-ink-secondary">{eng.desc}</div>
                  </div>
                </button>
              );
            })}
          </div>
        </div>

        <Separator />

        {/* Proxy & Noise Strategy */}
        <div className="flex flex-col gap-2.5">
          <div className="flex flex-wrap items-center justify-between gap-2">
            <span className="inline-flex items-center gap-1.5 text-[12.5px] font-semibold text-ink">
              <Globe className="h-3.5 w-3.5 text-accent" />
              <span>独立代理出口（支持本地桥接认证与运行中热切）</span>
            </span>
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
                  className="text-[11.5px] text-danger hover:underline cursor-pointer"
                >
                  清除代理
                </button>
              </div>
            )}
          </div>

          <div className="grid grid-cols-1 sm:grid-cols-2 gap-2.5">
            <Select
              allowClear
              data-testid="editor-route-select"
              aria-label="从代理库选择线路"
              className="w-full"
              placeholder="从代理 IP 库选择线路（推荐）"
              value={selectedRouteId || null}
              onValueChange={(v) => {
                setSelectedRouteId(v || '');
                if (v) setCustomProxyInput('');
              }}
              options={routeOptions}
            />
            <div className="flex items-center gap-1.5">
              <Input
                containerClassName="flex-1"
                data-testid="editor-custom-proxy-input"
                placeholder="或粘贴自定义代理（socks5://user:pass@ip:port）"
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

          <div className="flex items-center justify-between text-[12px] text-ink-secondary">
            <span>选择代理库线路后自动按出口地区对齐时区与语言指纹</span>
            <Switch
              size="sm"
              aria-label="按代理地区对齐时区与语言"
              checked={syncGeo}
              onCheckedChange={setSyncGeo}
            />
          </div>

          <Separator />

          <div className="flex flex-wrap items-center justify-between gap-2">
            <div>
              <div className="text-[12.5px] font-semibold text-ink">C++ 底层噪点策略快捷切换</div>
              <div className="text-[11.5px] text-ink-muted">
                在多号防关联与高兼容零噪点直通模式间一键切换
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
