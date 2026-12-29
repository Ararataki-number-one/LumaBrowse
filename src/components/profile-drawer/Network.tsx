import { useMemo, useState } from 'react';
import { ArrowDownUp, Globe, ShieldCheck } from 'lucide-react';
import { api } from '../../api/client';
import { useAppStore } from '../../store/useAppStore';
import { useTelemetryStore } from '../../store/useTelemetryStore';
import { COUNTRY_NAMES, findRouteForProfile, formatBytes, inferCountryCode } from '../../theme/tokens';
import { CountryFlagCircle } from '../BrandLogo';
import { Badge, Button, Input, Select, toast } from '../ui';
import type { DrawerProps } from './types';

export function Network({ profile, runningSession }: DrawerProps) {
  const inspectorProfileId = profile.id;
  const routes = useAppStore((s) => s.bootstrap?.routes);
  const refreshState = useAppStore((s) => s.refreshState);
  const liveBridge = useTelemetryStore((s) =>
    inspectorProfileId ? s.trafficByProfileId[inspectorProfileId] : undefined
  );
  const [selectedRouteId, setSelectedRouteId] = useState<string>('');
  const [customProxy, setCustomProxy] = useState('');
  const [swapping, setSwapping] = useState(false);

  const matchedRoute = useMemo(
    () => (routes ? findRouteForProfile(profile, routes) : null),
    [routes, profile]
  );

  const bridge = liveBridge ?? runningSession?.bridge;
  const countryCode = inferCountryCode(profile, matchedRoute);
  const handleApplyProxy = async (directMode = false) => {
    setSwapping(true);
    try {
      if (runningSession) {
        if (directMode) {
          await api.hotSwapProxy(profile.id, '', false);
          toast.success('运行中已零重启切换为直连网络');
        } else if (selectedRouteId) {
          await api.hotSwapProxy(profile.id, selectedRouteId, true);
          toast.success('运行中已零重启热切代理线路');
        } else if (customProxy.trim()) {
          await api.hotSwapProxy(profile.id, customProxy.trim(), false);
          setCustomProxy('');
          toast.success('运行中已零重启切换自定义代理');
        } else {
          toast.warning('请选择代理库线路或输入新代理地址');
          return;
        }
      } else {
        if (directMode) {
          await api.saveProfile(profile.id, { ...profile.config, proxy: '' }, 1);
          toast.success('已切换为直连网络');
        } else if (selectedRouteId) {
          await api.assignProxiesToProfiles([profile.id], [selectedRouteId], false, false);
          toast.success('已绑定所选代理线路');
        } else if (customProxy.trim()) {
          await api.saveProfile(profile.id, { ...profile.config, proxy: customProxy.trim() }, 1);
          setCustomProxy('');
          toast.success('已更新自定义代理');
        } else {
          toast.warning('请选择代理库线路或输入新代理地址');
          return;
        }
      }
      await refreshState();
    } catch (e) {
      toast.error(String(e));
    } finally {
      setSwapping(false);
    }
  };

  return (
    <div className="flex flex-col gap-3">
      <div className="rounded-[10px] bg-subtle border border-hairline p-3">
        <div className="flex items-center justify-between gap-2 mb-1.5">
          <span className="text-[11.5px] text-ink-muted">当前绑定出口线路</span>
          {profile.hasProxyAuth && (
            <Badge variant="success">
              <ShieldCheck className="h-3 w-3" />
              <span>DPAPI 凭据保护</span>
            </Badge>
          )}
        </div>
        <div className="flex items-center gap-2">
          {countryCode ? (
            <CountryFlagCircle code={countryCode} size={18} />
          ) : (
            <Globe className="h-4 w-4 text-ink-secondary" />
          )}
          <span className="text-[13px] font-semibold text-ink">
            {profile.proxyDisplay || '本机网络（自动跟随 Windows 系统代理）'}
          </span>
          {countryCode && <Badge>{COUNTRY_NAMES[countryCode] || countryCode}</Badge>}
        </div>
      </div>

      {bridge && (
        <div className="grid grid-cols-3 gap-2">
          <div className="rounded-[9px] bg-subtle border border-hairline px-3 py-2">
            <div className="text-[11px] text-ink-muted">本地桥接端口</div>
            <div className="mt-0.5 text-[13.5px] font-semibold tabular-nums text-ink">
              127.0.0.1:{bridge.port}
            </div>
          </div>
          <div className="rounded-[9px] bg-subtle border border-hairline px-3 py-2">
            <div className="text-[11px] text-ink-muted">实时上行 / 下行</div>
            <div className="mt-0.5 text-[13px] font-semibold tabular-nums text-ink">
              ↑ {formatBytes(bridge.bytesUp)} · ↓{' '}
              {formatBytes(bridge.bytesDown)}
            </div>
          </div>
          <div className="rounded-[9px] bg-subtle border border-hairline px-3 py-2">
            <div className="text-[11px] text-ink-muted">活跃 / 累计连接</div>
            <div className="mt-0.5 text-[13.5px] font-semibold tabular-nums text-ink">
              {bridge.active} / {bridge.connections}
            </div>
          </div>
        </div>
      )}

      <div className="rounded-[10px] bg-canvas border border-hairline p-3.5 flex flex-col gap-2.5">
        <div className="flex items-center gap-1.5 text-[13px] font-semibold text-ink">
          <ArrowDownUp className="h-3.5 w-3.5 text-accent" />
          <span>{runningSession ? '运行中零重启热切代理' : '快速更换或绑定代理线路'}</span>
        </div>
        <Select
          allowClear
          className="w-full"
          placeholder="从代理 IP 库选择线路（支持 DPAPI 加密凭据安全下发）"
          value={selectedRouteId || null}
          onValueChange={(v) => setSelectedRouteId(v || '')}
          options={(routes || []).map((r) => ({
            value: r.id,
            label: `${r.name} · ${r.addressDisplay}${
              r.lastLatencyMs ? ` (${r.lastLatencyMs}ms)` : ''
            }`,
          }))}
        />
        <Input
          placeholder="或直接粘贴临时代理（http/socks5://user:pass@host:port 或 ip:port:user:pass）"
          value={customProxy}
          onChange={(e) => setCustomProxy(e.target.value)}
        />
        <div className="flex items-center gap-2 pt-0.5">
          <Button
            variant="primary"
            loading={swapping}
            onClick={() => void handleApplyProxy(false)}
          >
            {runningSession ? '立即热切代理' : '保存代理'}
          </Button>
          <Button
            variant="outline"
            loading={swapping}
            onClick={() => void handleApplyProxy(true)}
          >
            切换为直连
          </Button>
        </div>
      </div>
    </div>
  );
}
