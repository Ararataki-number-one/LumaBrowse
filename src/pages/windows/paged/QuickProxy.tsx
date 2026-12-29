import { ArrowDownUp, Plus } from 'lucide-react';
import { Select } from '../../../components/WindowControls';
import { Badge, Button, Input, Popover, Switch } from '../../../components/ui';
import type { RowProps } from './types';

export function renderQuickProxy(row: RowProps, matchedRoute: ReturnType<RowProps['lookupRoute']>) {
  const {
    p,
    session,
    quickProxyId,
    setQuickProxyId,
    quickProxyRouteId,
    setQuickProxyRouteId,
    quickProxyCustom,
    setQuickProxyCustom,
    quickProxySyncGeo,
    setQuickProxySyncGeo,
    quickProxyBusy,
    routes,
    handleQuickProxyApply,
  } = row;
  const running = Boolean(session);
  const isQuickProxyOpen = quickProxyId === p.id;
  const quickProxyTrigger = (
    <button
      type="button"
      className="luma-chain-node clickable"
      data-testid={`quick-proxy-btn-${p.id}`}
      title={running ? '运行中快速热切代理' : '快速分配 / 切换代理 IP'}
      onClick={(e) => {
        e.stopPropagation();
        if (isQuickProxyOpen) {
          setQuickProxyId(null);
        } else {
          setQuickProxyId(p.id);
          setQuickProxyRouteId(matchedRoute ? matchedRoute.id : '');
          setQuickProxyCustom('');
        }
      }}
      aria-label="切换代理"
    >
      <Plus size={12} strokeWidth={2.2} />
    </button>
  );

  return isQuickProxyOpen ? (
    <Popover
      open
      onOpenChange={(open) => {
        if (!open) setQuickProxyId(null);
      }}
      align="start"
      trigger={quickProxyTrigger}
      content={
        <div
          data-testid={`quick-proxy-popover-${p.id}`}
          className="w-[292px] flex flex-col gap-2.5"
          onClick={(e) => e.stopPropagation()}
        >
          <div className="flex items-center justify-between gap-2">
            <span className="inline-flex items-center gap-1.5 text-[12.5px] font-semibold text-ink">
              <ArrowDownUp className="h-3.5 w-3.5 text-accent" />
              {running ? '运行中零重启热切代理' : '快捷绑定 / 切换代理'}
            </span>
            <Badge variant={running ? 'success' : 'default'}>
              {session?.bridge ? session.bridge.mode.toUpperCase() : p.proxyDisplay ? '已绑定' : '直连'}
            </Badge>
          </div>
          <Select
            size="sm"
            allowClear
            className="w-full"
            placeholder="从代理 IP 库选择线路"
            value={quickProxyRouteId || null}
            onValueChange={(v) => {
              setQuickProxyRouteId(v || '');
              if (v) setQuickProxyCustom('');
            }}
            options={routes.map((r) => ({
              value: r.id,
              label: `${r.name} · ${r.addressDisplay}${r.countryCode ? ` [${r.countryCode}]` : ''}`,
            }))}
          />
          <Input
            size="sm"
            data-testid="quick-swap-input"
            placeholder="或粘贴代理：http/socks5://ip:port"
            value={quickProxyCustom}
            onChange={(e) => {
              setQuickProxyCustom(e.target.value);
              if (e.target.value.trim()) setQuickProxyRouteId('');
            }}
            onKeyDown={(e) => {
              if (e.key === 'Enter') void handleQuickProxyApply(p, false);
            }}
          />
          {!running && (
            <div className="flex items-center justify-between text-[12px] text-ink-secondary">
              <span>按线路同步时区与语言</span>
              <Switch
                size="sm"
                aria-label="按线路同步时区与语言"
                checked={quickProxySyncGeo}
                onCheckedChange={setQuickProxySyncGeo}
              />
            </div>
          )}
          <div className="flex items-center justify-between gap-2">
            <Button
              size="xs"
              variant="outline"
              data-testid="quick-swap-direct-btn"
              loading={quickProxyBusy}
              onClick={() => void handleQuickProxyApply(p, true)}
            >
              切为直连
            </Button>
            <Button
              size="xs"
              variant="primary"
              data-testid="quick-swap-apply-btn"
              loading={quickProxyBusy}
              onClick={() => void handleQuickProxyApply(p, false)}
            >
              {running ? '立即热切' : '确认绑定'}
            </Button>
          </div>
        </div>
      }
    />
  ) : (
    quickProxyTrigger
  );
}
