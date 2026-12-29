import { useState } from 'react';
import { ArrowLeft, ArrowRight, Plus, RefreshCw, Send } from 'lucide-react';
import {
  flagshipApi,
  type SyncBroadcastAction,
  type SyncBroadcastReport,
} from '../../api/flagshipClient';
import { Badge, Button, Input, Separator, Switch, toast } from '../../components/ui';

interface SynchronizerProps {
  active: boolean;
  selectedIds: number[];
}

export function SynchronizerTab({ active, selectedIds }: SynchronizerProps) {
  const [humanize, setHumanize] = useState(true);
  const [syncUrl, setSyncUrl] = useState('https://example.com');
  const [syncClickSel, setSyncClickSel] = useState('');
  const [syncTypeSel, setSyncTypeSel] = useState('input');
  const [syncTypeText, setSyncTypeText] = useState('');
  const [splitLines, setSplitLines] = useState(false);
  const [syncBusy, setSyncBusy] = useState(false);
  const [syncReport, setSyncReport] = useState<SyncBroadcastReport | null>(null);

  const runSync = async (action: SyncBroadcastAction) => {
    if (selectedIds.length === 0) {
      toast.warning('请先勾选至少 1 个运行中的窗口');
      return;
    }
    setSyncBusy(true);
    try {
      const rep = await flagshipApi.syncBroadcast(selectedIds, action, humanize);
      setSyncReport(rep);
      toast.success(`群控完成：${rep.succeeded}/${rep.total} 成功（耗时 ${rep.elapsedMs}ms）`);
    } catch (e) {
      toast.error(String(e));
    } finally {
      setSyncBusy(false);
    }
  };

  if (!active) return null;
  return (
    <section
      data-testid="synchronizer-panel"
      className="rounded-[12px] border border-hairline bg-canvas p-4 flex flex-col gap-3.5"
    >
      <div className="flex flex-wrap items-center justify-between gap-2">
        <div>
          <div className="text-[14px] font-semibold text-ink">多窗口群控同步广播</div>
          <div className="text-[11.5px] text-ink-muted">
            一键同步网址跳转、元素点击、滚动、刷新与分页文本分发；内置随机微抖动防止机械同频风控。
          </div>
        </div>
        <label className="flex items-center gap-2 text-[12px] text-ink cursor-pointer">
          <Switch
            size="sm"
            aria-label="开启防风控拟人抖动"
            data-testid="sync-humanize-switch"
            checked={humanize}
            onCheckedChange={setHumanize}
          />
          <span>防风控拟人抖动（30–120ms 错峰 + ±2px 偏移）</span>
        </label>
      </div>

      <Separator />

      {/* URL Broadcast & Quick Nav */}
      <div className="flex flex-wrap items-center gap-1.5">
        <Input
          size="sm"
          containerClassName="flex-1"
          data-testid="sync-url-input"
          placeholder="输入群控跳转 URL（如 https://example.com）"
          value={syncUrl}
          onChange={(e) => setSyncUrl(e.target.value)}
        />
        <Button
          size="xs"
          variant="primary"
          loading={syncBusy}
          onClick={() => void runSync({ type: 'openUrl', url: syncUrl.trim() })}
        >
          <Send className="h-3 w-3" />
          <span>同步打开</span>
        </Button>
        <Button
          size="xs"
          variant="outline"
          disabled={syncBusy}
          onClick={() => void runSync({ type: 'newTab', url: syncUrl.trim() || 'about:blank' })}
        >
          <Plus className="h-3 w-3" />
          <span>同步新标签</span>
        </Button>
        <Button
          size="icon-xs"
          variant="outline"
          aria-label="同步后退"
          onClick={() => void runSync({ type: 'history', delta: -1 })}
        >
          <ArrowLeft className="h-3 w-3" />
        </Button>
        <Button
          size="icon-xs"
          variant="outline"
          aria-label="同步前进"
          onClick={() => void runSync({ type: 'history', delta: 1 })}
        >
          <ArrowRight className="h-3 w-3" />
        </Button>
        <Button
          size="icon-xs"
          variant="outline"
          aria-label="同步刷新"
          onClick={() => void runSync({ type: 'reload' })}
        >
          <RefreshCw className="h-3 w-3" />
        </Button>
      </div>

      {/* Click & Scroll Broadcast */}
      <div className="flex flex-wrap items-center gap-1.5">
        <Input
          size="sm"
          containerClassName="flex-1"
          placeholder="同步点击：输入 CSS 选择器（如 #submit）或按钮文本"
          value={syncClickSel}
          onChange={(e) => setSyncClickSel(e.target.value)}
        />
        <Button
          size="xs"
          variant="outline"
          loading={syncBusy}
          onClick={() => {
            const v = syncClickSel.trim();
            if (!v) return;
            const isCss = /^[#.\[]/.test(v) || v.includes('>');
            void runSync({
              type: 'click',
              selector: isCss ? v : undefined,
              text: isCss ? undefined : v,
            });
          }}
        >
          <span>同步点击元素</span>
        </Button>
        <Button
          size="xs"
          variant="outline"
          onClick={() => void runSync({ type: 'scroll', deltaX: 0, deltaY: 480 })}
        >
          向下滚动
        </Button>
        <Button
          size="xs"
          variant="outline"
          onClick={() => void runSync({ type: 'scroll', deltaX: 0, deltaY: -480 })}
        >
          向上滚动
        </Button>
      </div>

      {/* Type / Per-Window Split-Line Text Broadcast */}
      <div className="flex flex-col gap-2">
        <div className="flex flex-wrap items-center gap-1.5">
          <Input
            size="sm"
            style={{ width: 200 }}
            placeholder="目标输入框 CSS selector"
            value={syncTypeSel}
            onChange={(e) => setSyncTypeSel(e.target.value)}
          />
          <label className="flex items-center gap-1.5 text-[12px] text-ink-secondary cursor-pointer">
            <Switch
              size="sm"
              aria-label="按行拆分不同文本分发给每个窗口"
              checked={splitLines}
              onCheckedChange={setSplitLines}
            />
            <span>按行拆分（每行依次分发给不同窗口）</span>
          </label>
          <Button
            size="xs"
            variant="primary"
            loading={syncBusy}
            onClick={() =>
              void runSync({
                type: 'type',
                selector: syncTypeSel.trim() || 'input',
                text: syncTypeText,
                splitLines,
                clear: true,
                pressEnter: false,
              })
            }
          >
            <span>同步输入文本</span>
          </Button>
        </div>
        <textarea
          rows={2}
          placeholder={
            splitLines
              ? '每行一条内容，将按顺序依次填入每个勾选的窗口...'
              : '输入要同步填入所有勾选窗口的文本...'
          }
          value={syncTypeText}
          onChange={(e) => setSyncTypeText(e.target.value)}
          className="w-full rounded-[8px] border border-hairline bg-subtle/60 p-2 text-[12px] text-ink"
        />
      </div>

      {syncReport && (
        <div className="rounded-[10px] border border-hairline bg-subtle/60 p-3 flex flex-col gap-1.5">
          <div className="text-[12px] font-semibold text-ink tabular-nums">
            最近一次群控结果：{syncReport.succeeded}/{syncReport.total} 成功 · 耗时{' '}
            {syncReport.elapsedMs}ms
          </div>
          <div className="flex flex-wrap gap-1.5">
            {syncReport.outcomes.map((o) => (
              <Badge key={o.profileId} variant={o.ok ? 'success' : 'danger'}>
                #{o.profileId} {o.ok ? `OK (+${o.delayMs}ms)` : o.error}
              </Badge>
            ))}
          </div>
        </div>
      )}
    </section>
  );
}
