import React, { useCallback, useEffect, useState } from 'react';
import { open as openDialog } from '@tauri-apps/plugin-dialog';
import {
  CheckCircle2,
  Compass,
  FolderInput,
  KeyRound,
  Loader2,
  MapPin,
  Play,
  RefreshCw,
  ShieldCheck,
  Smartphone,
} from 'lucide-react';
import { rollcallApi, type RollCallStatusSnapshot } from '../api/rollcallClient';
import { isTauriRuntime } from '../api/client';
import { Badge, Button, Input, Switch, toast } from '../components/ui';
import { LoginSmsModal } from './roll-call/LoginSmsModal';
import { MapPickerModal } from './roll-call/MapPickerModal';
import { ScheduleNotifySection } from './roll-call/ScheduleNotifySection';

const STATUS_LABELS: Record<string, { label: string; tone: 'success' | 'warning' | 'danger' | 'default' }> = {
  success: { label: '签到成功', tone: 'success' },
  already_checked: { label: '今日已签到', tone: 'success' },
  probe_ok: { label: '预检命中围栏', tone: 'success' },
  vacation: { label: '假期跳过', tone: 'default' },
  no_plan: { label: '今日无计划', tone: 'default' },
  skipped: { label: '已跳过', tone: 'default' },
  out_of_range: { label: '不在学校围栏内', tone: 'warning' },
  error: { label: '执行失败', tone: 'danger' },
};

export const RollCallPage: React.FC = () => {
  const [snap, setSnap] = useState<RollCallStatusSnapshot | null>(null);
  const [loading, setLoading] = useState(true);
  const [busyOp, setBusyOp] = useState<string | null>(null);
  const [lon, setLon] = useState('');
  const [lat, setLat] = useState('');
  const [address, setAddress] = useState('');
  const [jitterM, setJitterM] = useState('200');
  const [loginOpen, setLoginOpen] = useState(false);
  const [mapOpen, setMapOpen] = useState(false);

  const loadStatus = useCallback(async () => {
    try {
      const next = await rollcallApi.getStatus();
      setSnap(next);
      setLon(next.config.longitude);
      setLat(next.config.latitude);
      setAddress(next.config.actualLocation);
      setJitterM(String(next.config.locationJitterM));
    } catch (e) {
      toast.error(String(e));
    } finally {
      setLoading(false);
    }
  }, []);

  useEffect(() => {
    void loadStatus();
  }, [loadStatus]);

  const handleToggleAuto = async (checked: boolean) => {
    try {
      const next = await rollcallApi.updateConfig({ autoEnabled: checked });
      setSnap(next);
      toast.success(checked ? '已开启每日后台自动晚点名签到' : '已暂停自动晚点名签到');
    } catch (e) {
      toast.error(String(e));
    }
  };

  const handleSaveLocation = async (nextLon = lon, nextLat = lat, nextAddr = address) => {
    setBusyOp('save-loc');
    try {
      const next = await rollcallApi.updateConfig({
        longitude: nextLon.trim(),
        latitude: nextLat.trim(),
        actualLocation: nextAddr.trim(),
        locationJitterM: Math.max(0, Number(jitterM) || 0),
      });
      setSnap(next);
      setLon(next.config.longitude);
      setLat(next.config.latitude);
      setAddress(next.config.actualLocation);
      toast.success('打卡位置与抖动设置已保存');
    } catch (e) {
      toast.error(String(e));
    } finally {
      setBusyOp(null);
    }
  };

  const handleProbe = async () => {
    setBusyOp('probe');
    try {
      const res = await rollcallApi.probe();
      if (res.ok) toast.success(res.message);
      else toast.error(res.message);
      await loadStatus();
    } catch (e) {
      toast.error(String(e));
    } finally {
      setBusyOp(null);
    }
  };

  const handleCheckin = async () => {
    setBusyOp('checkin');
    try {
      const res = await rollcallApi.runNow(false);
      if (res.ok) toast.success(res.message);
      else toast.error(res.message);
      await loadStatus();
    } catch (e) {
      toast.error(String(e));
    } finally {
      setBusyOp(null);
    }
  };

  const handleImportFzu = async () => {
    if (!isTauriRuntime()) {
      toast.error('请在桌面客户端中使用本地目录导入');
      return;
    }
    const picked = await openDialog({ directory: true, title: '选择 fzu-auto-checkin 或其 server/data 目录' });
    if (typeof picked !== 'string' || !picked) return;
    setBusyOp('import');
    try {
      const next = await rollcallApi.importFzuDir(picked);
      setSnap(next);
      setLon(next.config.longitude);
      setLat(next.config.latitude);
      setAddress(next.config.actualLocation);
      setJitterM(String(next.config.locationJitterM));
      toast.success('已成功导入并 DPAPI 加密保存 fzu-auto-checkin 配置');
    } catch (e) {
      toast.error(String(e));
    } finally {
      setBusyOp(null);
    }
  };

  if (loading || !snap) {
    return (
      <div className="flex h-full items-center justify-center text-ink-secondary gap-2">
        <Loader2 className="h-4 w-4 animate-spin text-accent" />
        <span className="text-[13px]">正在加载晚点名签到模块…</span>
      </div>
    );
  }

  return (
    <div className="mx-auto space-y-4 p-5" style={{ maxWidth: 1120 }} data-testid="roll-call-page">
      <div className="flex flex-wrap items-center justify-between gap-3 rounded-[12px] border border-hairline bg-canvas p-4">
        <div className="space-y-1">
          <div className="flex items-center gap-2">
            <ShieldCheck className="h-5 w-5 text-accent" />
            <h1 className="text-[16px] font-semibold text-ink">晚点名自动签到（校内 / 校外随时随地）</h1>
            <Badge variant={snap.todayDone ? 'success' : snap.activeVacation ? 'default' : 'warning'}>
              {snap.todayDone
                ? `今日已签到 (${snap.todayDate})`
                : snap.activeVacation
                  ? `假期跳过 · ${snap.activeVacation}`
                  : `待签到 (${snap.todayDate})`}
            </Badge>
          </div>
          <p className="text-[12px] text-ink-secondary">
            原生 Rust 引擎内嵌运行（零外部进程、凭据本机 DPAPI 加密），支持校外 IP 短信二次验证、高德地图选点，并与手机端「元婴期院士」P2P 加密互通。
          </p>
        </div>

        <div className="flex flex-wrap items-center gap-2">
          <div className="flex items-center gap-2 rounded-[9px] border border-hairline bg-subtle px-3 py-1.5">
            <span className="text-[12px] font-medium text-ink">每日自动签到</span>
            <Switch checked={snap.config.autoEnabled} onCheckedChange={handleToggleAuto} />
          </div>
          <Button variant="secondary" size="sm" disabled={busyOp !== null} onClick={handleImportFzu}>
            <FolderInput className="h-3.5 w-3.5 mr-1.5" />
            导入 fzu-auto-checkin
          </Button>
          <Button variant="secondary" size="sm" disabled={busyOp !== null} onClick={handleProbe}>
            {busyOp === 'probe' ? (
              <Loader2 className="h-3.5 w-3.5 mr-1.5 animate-spin" />
            ) : (
              <Compass className="h-3.5 w-3.5 mr-1.5" />
            )}
            定位预检（不真打卡）
          </Button>
          <Button size="sm" disabled={busyOp !== null} onClick={handleCheckin}>
            {busyOp === 'checkin' ? (
              <Loader2 className="h-3.5 w-3.5 mr-1.5 animate-spin" />
            ) : (
              <Play className="h-3.5 w-3.5 mr-1.5" />
            )}
            立即签到
          </Button>
        </div>
      </div>

      <div className="grid grid-cols-1 lg:grid-cols-2 gap-4">
        <div className="rounded-[12px] border border-hairline bg-canvas p-4 space-y-3">
          <div className="flex items-center justify-between">
            <div className="flex items-center gap-2 text-[13.5px] font-semibold text-ink">
              <KeyRound className="h-4 w-4 text-accent" />
              账号与校外认证凭据
            </div>
            <Badge variant={snap.hasCredential ? 'success' : 'warning'}>
              {snap.hasCredential ? '凭据就绪' : '待登录'}
            </Badge>
          </div>
          <div className="grid grid-cols-2 gap-2 text-[12px]">
            <div className="rounded-[8px] border border-hairline bg-subtle p-2.5">
              <div className="text-ink-muted">学号 / 密码</div>
              <div className="mt-0.5 font-medium text-ink">
                {snap.config.username || '未填写'} {snap.config.hasPassword ? '· 密码已加密' : ''}
              </div>
            </div>
            <div className="rounded-[8px] border border-hairline bg-subtle p-2.5">
              <div className="text-ink-muted">晚点名 Token</div>
              <div className="mt-0.5 font-mono text-ink">
                {snap.config.hasToken ? snap.config.tokenPreview : '待获取'}
              </div>
            </div>
          </div>
          <div className="flex flex-wrap items-center justify-between gap-2 pt-1">
            <span className="text-[11.5px] text-ink-muted flex items-center gap-1">
              <Smartphone className="h-3.5 w-3.5" />
              手机端配对后可一键同步此配置与 Token
            </span>
            <div className="flex gap-2">
              <Button size="sm" variant="secondary" onClick={() => void loadStatus()}>
                <RefreshCw className="h-3.5 w-3.5 mr-1" />
                刷新
              </Button>
              <Button size="sm" onClick={() => setLoginOpen(true)}>
                打开登录 / 短信验证弹窗
              </Button>
            </div>
          </div>
        </div>

        <div className="rounded-[12px] border border-hairline bg-canvas p-4 space-y-3">
          <div className="flex items-center justify-between">
            <div className="flex items-center gap-2 text-[13.5px] font-semibold text-ink">
              <MapPin className="h-4 w-4 text-accent" />
              签到坐标与随机抖动（GCJ-02）
            </div>
            <Button size="sm" variant="secondary" onClick={() => setMapOpen(true)}>
              在地图上选点
            </Button>
          </div>
          <div className="grid grid-cols-3 gap-2">
            <div>
              <div className="text-[11.5px] text-ink-secondary mb-1">经度 (lon)</div>
              <Input value={lon} onChange={(e) => setLon(e.target.value)} placeholder="119.20463" />
            </div>
            <div>
              <div className="text-[11.5px] text-ink-secondary mb-1">纬度 (lat)</div>
              <Input value={lat} onChange={(e) => setLat(e.target.value)} placeholder="26.04920" />
            </div>
            <div>
              <div className="text-[11.5px] text-ink-secondary mb-1">随机抖动(米)</div>
              <Input value={jitterM} onChange={(e) => setJitterM(e.target.value)} placeholder="200" />
            </div>
          </div>
          <div>
            <div className="text-[11.5px] text-ink-secondary mb-1">上报地点文字</div>
            <Input
              value={address}
              onChange={(e) => setAddress(e.target.value)}
              placeholder="旗山校区 福建省福州市闽侯县乌龙江北大道2号靠近福州大学旗山校区生活区X号楼"
            />
          </div>
          <div className="flex justify-end">
            <Button size="sm" disabled={busyOp === 'save-loc'} onClick={() => void handleSaveLocation()}>
              保存位置设置
            </Button>
          </div>
        </div>
      </div>

      <ScheduleNotifySection config={snap.config} onUpdated={() => void loadStatus()} />

      <div className="rounded-[12px] border border-hairline bg-canvas p-4 space-y-2">
        <div className="flex items-center justify-between">
          <div className="flex items-center gap-2 text-[13.5px] font-semibold text-ink">
            <CheckCircle2 className="h-4 w-4 text-accent" />
            最近运行与预检记录
          </div>
          {snap.state.dayCache && (
            <span className="text-[11.5px] text-ink-secondary">
              今日学校时段：{snap.state.dayCache.start || '-'} ~ {snap.state.dayCache.end || '-'} · 围栏 {snap.state.dayCache.polygonCount} 个
            </span>
          )}
        </div>
        {snap.recentRuns.length === 0 ? (
          <div className="rounded-[8px] border border-dashed border-hairline py-6 text-center text-[12px] text-ink-muted">
            暂无执行记录。完成登录与地图选点后，先点击「定位预检」验证坐标命中校园围栏即可。
          </div>
        ) : (
          <div className="space-y-2">
            {snap.recentRuns.slice(0, 10).map((run) => {
              const meta = STATUS_LABELS[run.status] ?? { label: run.status, tone: 'default' as const };
              return (
                <div key={run.id} className="rounded-[9px] border border-hairline bg-subtle p-3 space-y-1">
                  <div className="flex flex-wrap items-center justify-between gap-2 text-[12px]">
                    <div className="flex items-center gap-2">
                      <Badge variant={meta.tone}>{meta.label}</Badge>
                      <span className="font-mono text-ink-secondary">{run.mode}</span>
                      {run.campus && <span className="text-ink font-medium">{run.campus}</span>}
                    </div>
                    <span className="font-mono text-[11px] text-ink-muted">
                      {new Date(run.startedAtMs).toLocaleString()}
                    </span>
                  </div>
                  {run.error && <div className="text-[12px] text-danger">{run.error}</div>}
                  {run.logs.length > 0 && (
                    <div className="text-[11.5px] text-ink-secondary leading-relaxed">
                      {run.logs.slice(-2).join(' · ')}
                    </div>
                  )}
                </div>
              );
            })}
          </div>
        )}
      </div>

      <LoginSmsModal
        open={loginOpen}
        initialUsername={snap.config.username}
        initialPendingSms={snap.pendingSms}
        onClose={() => setLoginOpen(false)}
        onAuthenticated={() => void loadStatus()}
      />
      <MapPickerModal
        open={mapOpen}
        initialLon={lon}
        initialLat={lat}
        initialAddress={address}
        onClose={() => setMapOpen(false)}
        onConfirm={(nextLon, nextLat, nextAddr) => {
          setLon(nextLon);
          setLat(nextLat);
          setAddress(nextAddr);
          void handleSaveLocation(nextLon, nextLat, nextAddr);
        }}
      />
    </div>
  );
};
