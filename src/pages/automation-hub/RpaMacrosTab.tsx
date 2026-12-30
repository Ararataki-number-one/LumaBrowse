import { guardAction } from '../../runtime/actions';
import { useState } from 'react';
import { Play, Plus, Trash2 } from 'lucide-react';
import {
  flagshipApi,
  type RpaMacro,
  type RpaRunReport,
  type RpaStep,
} from '../../api/flagshipClient';
import { Badge, Button, Input, Select, toast } from '../../components/ui';

interface RpaMacrosProps {
  active: boolean;
  selectedIds: number[];
  macros: RpaMacro[];
  loadMacros: () => Promise<void>;
}

export function RpaMacrosTab({ active, selectedIds, macros, loadMacros }: RpaMacrosProps) {
  const [macroName, setMacroName] = useState('');
  const [macroDesc, setMacroDesc] = useState('');
  const [stepKind, setStepKind] = useState<RpaStep['type']>('openUrl');
  const [stepVal1, setStepVal1] = useState('https://example.com');
  const [stepVal2, setStepVal2] = useState('');
  const [draftSteps, setDraftSteps] = useState<RpaStep[]>([]);
  const [staggerMs, setStaggerMs] = useState('250');
  const [rpaBusy, setRpaBusy] = useState(false);
  const [rpaReport, setRpaReport] = useState<RpaRunReport | null>(null);

  const addDraftStep = () => {
    const v1 = stepVal1.trim();
    const v2 = stepVal2.trim();
    if (stepKind === 'openUrl') {
      if (!v1) return;
      setDraftSteps((prev) => [...prev, { type: 'openUrl', url: v1, waitMs: 500 }]);
    } else if (stepKind === 'wait') {
      if (!v1) return;
      setDraftSteps((prev) => [...prev, { type: 'wait', selector: v1, timeoutMs: 8000 }]);
    } else if (stepKind === 'click') {
      if (!v1) return;
      setDraftSteps((prev) => [...prev, { type: 'click', selector: v1 }]);
    } else if (stepKind === 'type') {
      if (!v1) return;
      setDraftSteps((prev) => [
        ...prev,
        { type: 'type', selector: v1, text: v2, clear: true, pressEnter: false },
      ]);
    } else if (stepKind === 'eval') {
      if (!v1) return;
      setDraftSteps((prev) => [...prev, { type: 'eval', expression: v1 }]);
    } else if (stepKind === 'sleep') {
      const ms = Math.max(100, Number(v1) || 1000);
      setDraftSteps((prev) => [...prev, { type: 'sleep', ms }]);
    }
    setStepVal2('');
  };

  const handleSaveMacro = async () => {
    if (!macroName.trim() || draftSteps.length === 0) {
      toast.warning('请填写宏名称并至少添加 1 个步骤');
      return;
    }
    try {
      await flagshipApi.saveMacro({
        id: '',
        name: macroName.trim(),
        description: macroDesc.trim(),
        steps: draftSteps,
        updatedAt: 0,
      });
      setMacroName('');
      setMacroDesc('');
      setDraftSteps([]);
      await loadMacros();
      toast.success('已保存 RPA 宏脚本');
    } catch (e) {
      toast.error(String(e));
    }
  };

  const handleRunMacro = async (macroId: string) => {
    if (selectedIds.length === 0) {
      toast.warning('请先在上方或同步器中勾选至少 1 个运行中窗口');
      return;
    }
    setRpaBusy(true);
    try {
      const rep = await flagshipApi.runMacro(macroId, selectedIds, Number(staggerMs) || 200);
      setRpaReport(rep);
      toast.success(`RPA 宏「${rep.macroName}」执行完毕：${rep.succeeded}/${rep.total} 成功`);
    } catch (e) {
      toast.error(String(e));
    } finally {
      setRpaBusy(false);
    }
  };

  if (!active) return null;
  return (
    <section data-testid="rpa-macros-panel" className="flex flex-col gap-3.5">
      <div className="rounded-[12px] border border-hairline bg-canvas p-4 flex flex-col gap-3">
        <div className="text-[14px] font-semibold text-ink">创建轻量化 RPA 自动化宏</div>
        <div className="grid grid-cols-1 md:grid-cols-2 gap-2">
          <Input
            size="sm"
            data-testid="rpa-macro-name-input"
            placeholder="宏名称（如：每日后台巡检签到）"
            value={macroName}
            onChange={(e) => setMacroName(e.target.value)}
          />
          <Input
            size="sm"
            placeholder="简要说明（可选）"
            value={macroDesc}
            onChange={(e) => setMacroDesc(e.target.value)}
          />
        </div>

        <div className="flex flex-wrap items-center gap-1.5">
          <div style={{ width: 132 }}>
            <Select
              size="sm"
              aria-label="步骤动作类型"
              className="w-full"
              value={stepKind}
              onValueChange={(v) => {
                if (v) setStepKind(v as RpaStep['type']);
              }}
              options={[
                { value: 'openUrl', label: '打开网址' },
                { value: 'wait', label: '等待元素' },
                { value: 'click', label: '点击元素' },
                { value: 'type', label: '填入文本' },
                { value: 'eval', label: '执行 JS' },
                { value: 'sleep', label: '等待毫秒' },
              ]}
            />
          </div>
          <Input
            size="sm"
            containerClassName="flex-1"
            placeholder={
              stepKind === 'openUrl'
                ? 'URL（https://...）'
                : stepKind === 'sleep'
                  ? '等待毫秒数（如 1000）'
                  : stepKind === 'eval'
                    ? 'JS 表达式'
                    : 'CSS selector（如 #login-btn）'
            }
            value={stepVal1}
            onChange={(e) => setStepVal1(e.target.value)}
          />
          {stepKind === 'type' && (
            <Input
              size="sm"
              containerClassName="flex-1"
              placeholder="要填入的文本内容"
              value={stepVal2}
              onChange={(e) => setStepVal2(e.target.value)}
            />
          )}
          <Button size="xs" variant="outline" onClick={addDraftStep}>
            <Plus className="h-3 w-3" />
            <span>添加步骤</span>
          </Button>
          <Button
            size="xs"
            variant="primary"
            disabled={draftSteps.length === 0 || !macroName.trim()}
            onClick={() => void handleSaveMacro()}
          >
            <span>保存宏 ({draftSteps.length} 步)</span>
          </Button>
        </div>

        {draftSteps.length > 0 && (
          <div className="flex flex-col gap-1">
            {draftSteps.map((st, idx) => (
              <div
                key={idx}
                className="flex items-center justify-between gap-2 rounded-[8px] border border-hairline bg-subtle/60 px-2.5 py-1.5 text-[11.5px]"
              >
                <span className="font-mono text-ink truncate">
                  {idx + 1}. {JSON.stringify(st)}
                </span>
                <Button
                  size="icon-xs"
                  variant="ghost"
                  aria-label="移除步骤"
                  onClick={() => setDraftSteps((prev) => prev.filter((_, i) => i !== idx))}
                >
                  <Trash2 className="h-3 w-3" />
                </Button>
              </div>
            ))}
          </div>
        )}
      </div>

      {/* Saved Macros List */}
      <div className="rounded-[12px] border border-hairline bg-canvas p-4 flex flex-col gap-2.5">
        <div className="flex flex-wrap items-center justify-between gap-2">
          <span className="text-[14px] font-semibold text-ink">
            已保存宏脚本 ({macros.length})
          </span>
          <div className="flex items-center gap-1.5 text-[12px] text-ink-secondary">
            <span>多窗错峰间隔 (ms)</span>
            <Input
              size="sm"
              style={{ width: 84 }}
              type="number"
              value={staggerMs}
              onChange={(e) => setStaggerMs(e.target.value)}
            />
          </div>
        </div>

        {macros.length === 0 ? (
          <div className="text-[12px] text-ink-muted py-2">
            暂未保存宏脚本，可在上方快速编排并保存，随后一键在多窗口中错峰回放。
          </div>
        ) : (
          macros.map((m) => (
            <div
              key={m.id}
              className="flex flex-wrap items-center justify-between gap-2 rounded-[10px] border border-hairline bg-subtle/60 px-3.5 py-2.5"
            >
              <div className="min-w-0 flex-1">
                <div className="flex items-center gap-1.5 text-[13px] font-semibold text-ink">
                  <span>{m.name}</span>
                  <Badge variant="accent">{m.steps.length} 步</Badge>
                </div>
                {m.description && (
                  <div className="text-[11.5px] text-ink-muted mt-0.5">{m.description}</div>
                )}
              </div>
              <div className="flex items-center gap-1.5 shrink-0">
                <Button
                  size="xs"
                  variant="primary"
                  loading={rpaBusy}
                  onClick={() => void handleRunMacro(m.id)}
                >
                  <Play className="h-3 w-3" />
                  <span>多窗回放</span>
                </Button>
                <Button
                  size="icon-xs"
                  variant="ghost"
                  aria-label="删除宏"
                  className="text-danger"
                  onClick={guardAction(async () => {
                    await flagshipApi.deleteMacro(m.id);
                    await loadMacros();
                    toast.success('已删除宏脚本');
                  })}
                >
                  <Trash2 className="h-3.5 w-3.5" />
                </Button>
              </div>
            </div>
          ))
        )}

        {rpaReport && (
          <div className="rounded-[10px] border border-hairline bg-subtle/60 p-3 flex flex-col gap-1.5">
            <div className="text-[12px] font-semibold text-ink tabular-nums">
              宏回放结果「{rpaReport.macroName}」：{rpaReport.succeeded}/{rpaReport.total}{' '}
              成功 · {rpaReport.elapsedMs}ms
            </div>
            <div className="flex flex-wrap gap-1.5">
              {rpaReport.outcomes.map((o) => (
                <Badge key={o.profileId} variant={o.ok ? 'success' : 'danger'}>
                  #{o.profileId} {o.completedSteps}/{o.totalSteps} 步{' '}
                  {o.ok ? `(${o.elapsedMs}ms)` : o.error}
                </Badge>
              ))}
            </div>
          </div>
        )}
      </div>
    </section>
  );
}
