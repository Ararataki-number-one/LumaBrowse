import React, { useState } from 'react';
import { Bell, CalendarOff, Clock, Plus, Send, Trash2 } from 'lucide-react';
import {
  rollcallApi,
  type RollCallConfigView,
  type RollCallVacationRange,
} from '../../api/rollcallClient';
import { Button, Input, toast } from '../../components/ui';

interface ScheduleNotifySectionProps {
  config: RollCallConfigView;
  onUpdated: () => void;
}

export const ScheduleNotifySection: React.FC<ScheduleNotifySectionProps> = ({
  config,
  onUpdated,
}) => {
  const [windowStart, setWindowStart] = useState(config.schedule.windowStart);
  const [windowEnd, setWindowEnd] = useState(config.schedule.windowEnd);
  const [timesText, setTimesText] = useState(config.schedule.times.join(', '));
  const [timeJitter, setTimeJitter] = useState(String(config.schedule.timeJitterMinutes));
  const [vacName, setVacName] = useState('');
  const [vacStart, setVacStart] = useState('');
  const [vacEnd, setVacEnd] = useState('');
  const [notifyType, setNotifyType] = useState(config.notify.notifyType || 'none');
  const [notifySecret, setNotifySecret] = useState('');
  const [saving, setSaving] = useState(false);

  const saveSchedule = async () => {
    const times = timesText
      .split(/[,，\s]+/)
      .map((s) => s.trim())
      .filter(Boolean);
    setSaving(true);
    try {
      await rollcallApi.updateConfig({
        schedule: {
          windowStart: windowStart.trim() || '21:30',
          windowEnd: windowEnd.trim() || '23:59',
          times: times.length > 0 ? times : ['21:35', '22:15', '23:00'],
          timeJitterMinutes: Math.max(0, Number(timeJitter) || 0),
        },
      });
      toast.success('定时签到计划已保存');
      onUpdated();
    } catch (e) {
      toast.error(String(e));
    } finally {
      setSaving(false);
    }
  };

  const addVacation = async () => {
    if (!vacStart.trim() || !vacEnd.trim()) {
      toast.error('请填写起止日期（YYYY-MM-DD）');
      return;
    }
    const next: RollCallVacationRange[] = [
      ...config.skipRanges,
      { name: vacName.trim() || '离校假期', start: vacStart.trim(), end: vacEnd.trim() },
    ];
    try {
      await rollcallApi.updateConfig({ skipRanges: next });
      setVacName('');
      setVacStart('');
      setVacEnd('');
      toast.success('已添加假期跳过区间');
      onUpdated();
    } catch (e) {
      toast.error(String(e));
    }
  };

  const removeVacation = async (idx: number) => {
    const next = config.skipRanges.filter((_, i) => i !== idx);
    try {
      await rollcallApi.updateConfig({ skipRanges: next });
      onUpdated();
    } catch (e) {
      toast.error(String(e));
    }
  };

  const saveNotify = async () => {
    setSaving(true);
    try {
      const patch: Record<string, string> = { notifyType };
      if (notifySecret.trim()) {
        if (notifyType === 'serverchan') patch.serverchanKey = notifySecret.trim();
        if (notifyType === 'pushplus') patch.pushplusToken = notifySecret.trim();
        if (notifyType === 'bark') patch.barkUrl = notifySecret.trim();
        if (notifyType === 'wecom') patch.wecomWebhook = notifySecret.trim();
      }
      await rollcallApi.updateConfig(patch);
      setNotifySecret('');
      toast.success('推送配置已加密保存');
      onUpdated();
    } catch (e) {
      toast.error(String(e));
    } finally {
      setSaving(false);
    }
  };

  const testNotify = async () => {
    try {
      const res = await rollcallApi.testNotify();
      toast.success(res.message);
    } catch (e) {
      toast.error(String(e));
    }
  };

  return (
    <div className="grid grid-cols-1 lg:grid-cols-2 gap-4">
      <div className="rounded-[12px] border border-hairline bg-canvas p-4 space-y-3">
        <div className="flex items-center gap-2 text-[13.5px] font-semibold text-ink">
          <Clock className="h-4 w-4 text-accent" />
          每日自动调度与假期跳过（北京时间 UTC+8）
        </div>
        <div className="grid grid-cols-3 gap-2">
          <div>
            <div className="text-[11.5px] text-ink-secondary mb-1">窗口开始</div>
            <Input value={windowStart} onChange={(e) => setWindowStart(e.target.value)} placeholder="21:30" />
          </div>
          <div>
            <div className="text-[11.5px] text-ink-secondary mb-1">窗口结束</div>
            <Input value={windowEnd} onChange={(e) => setWindowEnd(e.target.value)} placeholder="23:59" />
          </div>
          <div>
            <div className="text-[11.5px] text-ink-secondary mb-1">随机抖动(分)</div>
            <Input value={timeJitter} onChange={(e) => setTimeJitter(e.target.value)} placeholder="5" />
          </div>
        </div>
        <div>
          <div className="text-[11.5px] text-ink-secondary mb-1">多档定时时刻（逗号分隔，已签自动跳过）</div>
          <Input
            value={timesText}
            onChange={(e) => setTimesText(e.target.value)}
            placeholder="21:35, 22:15, 23:00"
          />
        </div>
        <div className="flex justify-end">
          <Button size="sm" disabled={saving} onClick={saveSchedule}>
            保存调度计划
          </Button>
        </div>

        <div className="border-t border-hairline pt-3 space-y-2">
          <div className="flex items-center gap-1.5 text-[12px] font-medium text-ink">
            <CalendarOff className="h-3.5 w-3.5 text-ink-secondary" />
            假期跳过区间（区间内不打卡、不推送）
          </div>
          {config.skipRanges.length > 0 && (
            <div className="space-y-1">
              {config.skipRanges.map((r, i) => (
              <div
                key={`${r.start}-${r.end}-${i}`}
                className="flex items-center justify-between rounded-[7px] border border-hairline bg-subtle px-2.5 py-1.5 text-[12px]"
              >
                  <span className="text-ink">
                    {r.name} · <span className="font-mono text-ink-secondary">{r.start} ~ {r.end}</span>
                  </span>
                  <button
                    type="button"
                    onClick={() => removeVacation(i)}
                    className="text-ink-muted hover:text-danger cursor-pointer"
                  >
                    <Trash2 className="h-3.5 w-3.5" />
                  </button>
                </div>
              ))}
            </div>
          )}
          <div className="grid grid-cols-3 gap-1.5">
            <Input value={vacName} onChange={(e) => setVacName(e.target.value)} placeholder="假期名" />
            <Input value={vacStart} onChange={(e) => setVacStart(e.target.value)} placeholder="2027-01-15" />
            <Input value={vacEnd} onChange={(e) => setVacEnd(e.target.value)} placeholder="2027-02-25" />
          </div>
          <Button size="sm" variant="secondary" onClick={addVacation}>
            <Plus className="h-3.5 w-3.5 mr-1" />
            添加假期区间
          </Button>
        </div>
      </div>

      <div className="rounded-[12px] border border-hairline bg-canvas p-4 space-y-3">
        <div className="flex items-center gap-2 text-[13.5px] font-semibold text-ink">
          <Bell className="h-4 w-4 text-accent" />
          结果通知推送（可选）
        </div>
        <div className="flex flex-wrap gap-1.5">
          {[
            { id: 'none', label: '仅本地记录' },
            { id: 'serverchan', label: 'Server酱' },
            { id: 'pushplus', label: 'PushPlus' },
            { id: 'bark', label: 'Bark' },
            { id: 'wecom', label: '企业微信' },
          ].map((ch) => (
            <button
              key={ch.id}
              type="button"
              onClick={() => setNotifyType(ch.id)}
              className={`rounded-[7px] px-2.5 py-1 text-[12px] cursor-pointer ${
                notifyType === ch.id
                  ? 'bg-accent text-white font-medium'
                  : 'border border-hairline bg-subtle text-ink-secondary hover:text-ink'
              }`}
            >
              {ch.label}
            </button>
          ))}
        </div>
        {notifyType !== 'none' && (
          <div className="space-y-1.5">
            <div className="text-[11.5px] text-ink-secondary">
              {notifyType === 'serverchan'
                ? 'Server酱 SendKey（已配置留空则保留原值）'
                : notifyType === 'pushplus'
                  ? 'PushPlus Token'
                  : notifyType === 'bark'
                    ? 'Bark 完整推送 URL'
                    : '企业微信机器人 Webhook URL'}
            </div>
            <Input
              type="password"
              value={notifySecret}
              onChange={(e) => setNotifySecret(e.target.value)}
              placeholder="输入密钥 / Webhook 地址（DPAPI 加密）"
            />
          </div>
        )}
        <div className="flex items-center justify-between pt-1">
          <span className="text-[11.5px] text-ink-muted">
            状态：
            {notifyType === 'none'
              ? '未开启外部推送'
              : (notifyType === 'serverchan' && config.notify.hasServerchanKey) ||
                  (notifyType === 'pushplus' && config.notify.hasPushplusToken) ||
                  (notifyType === 'bark' && config.notify.barkUrlSet) ||
                  (notifyType === 'wecom' && config.notify.wecomWebhookSet)
                ? '已加密保存凭据'
                : '待填写密钥'}
          </span>
          <div className="flex gap-2">
            <Button size="sm" variant="secondary" disabled={notifyType === 'none'} onClick={testNotify}>
              <Send className="h-3.5 w-3.5 mr-1" />
              推送测试
            </Button>
            <Button size="sm" disabled={saving} onClick={saveNotify}>
              保存推送设置
            </Button>
          </div>
        </div>
      </div>
    </div>
  );
};
