import { Dices } from 'lucide-react';
import type { ReactNode } from 'react';
import type { FingerprintConfig } from '../api/types';
import { Button, Input, Select, Switch } from '../components/ui';
import type { ProfileEditorPageModel } from './profile-editor/useProfileEditorPageModel';

const TIMEZONE_PRESETS = [
  'Asia/Tokyo',
  'America/New_York',
  'America/Los_Angeles',
  'America/Chicago',
  'Europe/London',
  'Europe/Berlin',
  'Europe/Paris',
  'Europe/Amsterdam',
  'Asia/Singapore',
  'Asia/Hong_Kong',
  'Asia/Shanghai',
  'Asia/Seoul',
  'Australia/Sydney',
  'America/Toronto',
];

const RESOLUTION_PRESETS = [
  { label: '1920 × 1080 (FHD)', w: 1920, h: 1080 },
  { label: '2560 × 1440 (2K)', w: 2560, h: 1440 },
  { label: '1440 × 900 (Mac)', w: 1440, h: 900 },
  { label: '1536 × 864 (Laptop)', w: 1536, h: 864 },
  { label: '1366 × 768 (HD)', w: 1366, h: 768 },
  { label: '3840 × 2160 (4K)', w: 3840, h: 2160 },
];

const BROWSER_VERSIONS = ['159', '158', '150', '148', '146', '144', '140', '134'];

function Field({ label, children }: { label: string; children: ReactNode }) {
  return (
    <div className="flex flex-col gap-1.5 min-w-0">
      <span className="text-[12px] font-medium text-ink-secondary">{label}</span>
      {children}
    </div>
  );
}

type Props = Pick<ProfileEditorPageModel, 'updateFp' | 'handleRandomize' | 'fp'>;

export default function FingerprintSection({ updateFp, handleRandomize, fp }: Props) {
  return (
    <div className="flex flex-col gap-5">
      {/* Master Enable & Randomize Strip */}
      <div className="flex flex-wrap items-center justify-between gap-2 rounded-[10px] bg-subtle/60 px-3.5 py-2.5">
        <label className="inline-flex items-center gap-2 text-[12.5px] font-medium text-ink cursor-pointer">
          <Switch size="sm" checked={fp.enabled} onCheckedChange={(v) => updateFp('enabled', v)} />
          <span>启用底层抗关联指纹保护</span>
        </label>
        <div className="flex items-center gap-1.5">
          <Button size="xs" variant="outline" onClick={() => void handleRandomize(fp.os, 'hardware')}>
            仅随机硬件/显卡
          </Button>
          <Button size="xs" variant="secondary" onClick={() => void handleRandomize(fp.os, 'all')}>
            <Dices className="h-3 w-3" />
            <span>重新随机全部 46 项</span>
          </Button>
        </div>
      </div>

      {/* Sub-group A: OS Identity, Locale & Network Privacy */}
      <div className="flex flex-col gap-3.5">
        <div className="text-[12.5px] font-semibold text-ink">系统身份、地域与网络隐私</div>

        <div className="grid grid-cols-1 sm:grid-cols-2 gap-3">
          <Field label="操作系统">
            <Select
              className="w-full"
              value={fp.os}
              onValueChange={(v) => {
                if (v) void handleRandomize(v as FingerprintConfig['os'], 'all');
              }}
              options={[
                { value: 'windows', label: 'Windows' },
                { value: 'macos', label: 'macOS' },
                { value: 'linux', label: 'Linux' },
                { value: 'android', label: 'Android' },
                { value: 'ios', label: 'iOS' },
              ]}
            />
          </Field>
          <Field label="系统版本">
            <Input value={fp.osVersion} onChange={(e) => updateFp('osVersion', e.target.value)} />
          </Field>
          <Field label="浏览器主版本">
            <Select
              data-testid="fp-browser-version-select"
              className="w-full"
              value={fp.browserVersion}
              onValueChange={(v) => {
                if (v) updateFp('browserVersion', v);
              }}
              options={BROWSER_VERSIONS.map((v) => ({ value: v, label: `Chromium v${v}` }))}
            />
          </Field>
          <Field label="确定性指纹种子 (Seed)">
            <Input
              type="number"
              min={1}
              className="tabular-nums"
              value={String(fp.seed)}
              onChange={(e) => updateFp('seed', Number(e.target.value) || 1)}
            />
          </Field>
        </div>

        <div className="grid grid-cols-1 sm:grid-cols-2 gap-3">
          <Field label="UA 生成模式">
            <Select
              className="w-full"
              value={fp.userAgentMode}
              onValueChange={(v) => {
                if (v) updateFp('userAgentMode', v as FingerprintConfig['userAgentMode']);
              }}
              options={[
                { value: 'auto', label: '自动与内核/系统对齐' },
                { value: 'custom', label: '手动自定义' },
              ]}
            />
          </Field>
          <Field label="Navigator Platform">
            <Input
              data-testid="fp-platform-input"
              value={fp.platform}
              onChange={(e) => updateFp('platform', e.target.value)}
            />
          </Field>
        </div>

        <Field label="User-Agent 字符串">
          <Input
            data-testid="fp-ua-input"
            className="font-mono text-[12px]"
            value={fp.userAgent}
            onChange={(e) => updateFp('userAgent', e.target.value)}
          />
        </Field>

        <div className="grid grid-cols-1 sm:grid-cols-2 gap-3">
          <Field label="时区策略与时区">
            <div className="flex gap-2">
              <Select
                className="w-24 shrink-0"
                value={fp.timezoneMode}
                onValueChange={(v) => {
                  if (v) updateFp('timezoneMode', v as FingerprintConfig['timezoneMode']);
                }}
                options={[
                  { value: 'ip', label: '随 IP' },
                  { value: 'custom', label: '自定义' },
                  { value: 'system', label: '本机' },
                ]}
              />
              <Select
                className="flex-1 min-w-0"
                value={fp.timezone}
                onValueChange={(v) => {
                  if (v) updateFp('timezone', v);
                }}
                options={TIMEZONE_PRESETS.map((tz) => ({ value: tz, label: tz }))}
              />
            </div>
          </Field>
          <Field label="语言策略与偏好列表">
            <div className="flex gap-2">
              <Select
                className="w-24 shrink-0"
                value={fp.languageMode}
                onValueChange={(v) => {
                  if (v) updateFp('languageMode', v as FingerprintConfig['languageMode']);
                }}
                options={[
                  { value: 'ip', label: '随 IP' },
                  { value: 'custom', label: '自定义' },
                  { value: 'system', label: '本机' },
                ]}
              />
              <Input
                containerClassName="flex-1 min-w-0"
                value={fp.languages.join(', ')}
                onChange={(e) =>
                  updateFp(
                    'languages',
                    e.target.value
                      .split(',')
                      .map((s) => s.trim())
                      .filter(Boolean)
                  )
                }
              />
            </div>
          </Field>
          <Field label="WebRTC 泄漏防护">
            <Select
              data-testid="fp-webrtc-select"
              className="w-full"
              value={fp.webrtc}
              onValueChange={(v) => {
                if (v) updateFp('webrtc', v as FingerprintConfig['webrtc']);
              }}
              options={[
                { value: 'disabled', label: '禁用防泄漏（推荐）' },
                { value: 'proxy_only', label: '仅走代理 UDP' },
                { value: 'replace', label: '替换出口 IP' },
                { value: 'real', label: '真实本机' },
              ]}
            />
          </Field>
          <Field label="地理位置权限">
            <Select
              className="w-full"
              value={fp.geolocationMode}
              onValueChange={(v) => {
                if (v) updateFp('geolocationMode', v as FingerprintConfig['geolocationMode']);
              }}
              options={[
                { value: 'prompt', label: '询问（匹配代理）' },
                { value: 'ip', label: '按 IP 自动填充' },
                { value: 'custom', label: '自定义经纬度' },
                { value: 'block', label: '拒绝访问' },
              ]}
            />
          </Field>
        </div>

        {fp.geolocationMode === 'custom' && (
          <div className="grid grid-cols-3 gap-2.5">
            <Input
              size="sm"
              type="number"
              placeholder="纬度"
              value={String(fp.geoLatitude)}
              onChange={(e) => updateFp('geoLatitude', Number(e.target.value) || 0)}
            />
            <Input
              size="sm"
              type="number"
              placeholder="经度"
              value={String(fp.geoLongitude)}
              onChange={(e) => updateFp('geoLongitude', Number(e.target.value) || 0)}
            />
            <Input
              size="sm"
              type="number"
              placeholder="精度 (m)"
              value={String(fp.geoAccuracy)}
              onChange={(e) => updateFp('geoAccuracy', Number(e.target.value) || 35)}
            />
          </div>
        )}

        {fp.webrtc === 'replace' && (
          <div className="grid grid-cols-2 gap-2.5">
            <Input
              size="sm"
              placeholder="公网 IP"
              value={fp.webrtcPublicIp}
              onChange={(e) => updateFp('webrtcPublicIp', e.target.value)}
            />
            <Input
              size="sm"
              placeholder="内网 IP"
              value={fp.webrtcLocalIp}
              onChange={(e) => updateFp('webrtcLocalIp', e.target.value)}
            />
          </div>
        )}
      </div>

      {/* Sub-group B: Hardware, Screen, WebGL & Protection Matrix */}
      <div id="ed-sec-fp-hardware" className="border-t border-hairline pt-5 flex flex-col gap-3.5">
        <div className="text-[12.5px] font-semibold text-ink">屏幕、硬件、WebGL 与防追踪矩阵</div>

        <div className="grid grid-cols-1 sm:grid-cols-2 gap-3">
          <Field label="屏幕模式">
            <Select
              className="w-full"
              value={fp.screenMode}
              onValueChange={(v) => {
                if (v) updateFp('screenMode', v as FingerprintConfig['screenMode']);
              }}
              options={[
                { value: 'custom', label: '自定义分辨率' },
                { value: 'real', label: '跟随显示器' },
              ]}
            />
          </Field>
          <Field label="分辨率预设">
            <Select
              className="w-full"
              value={`${fp.screenWidth}x${fp.screenHeight}`}
              onValueChange={(val) => {
                if (!val) return;
                const [w, h] = val.split('x').map(Number);
                if (w && h) {
                  updateFp('screenWidth', w);
                  updateFp('screenHeight', h);
                }
              }}
              options={RESOLUTION_PRESETS.map((r) => ({
                value: `${r.w}x${r.h}`,
                label: r.label,
              }))}
            />
          </Field>
          <Field label="CPU 核心 / 设备内存">
            <div className="grid grid-cols-2 gap-2">
              <Select
                className="w-full"
                value={String(fp.cpuCores)}
                onValueChange={(v) => {
                  if (v) updateFp('cpuCores', Number(v));
                }}
                options={[2, 4, 6, 8, 10, 12, 16, 20, 24, 32].map((n) => ({
                  value: String(n),
                  label: `${n} 核`,
                }))}
              />
              <Select
                className="w-full"
                value={String(fp.deviceMemory)}
                onValueChange={(v) => {
                  if (v) updateFp('deviceMemory', Number(v));
                }}
                options={[0.25, 0.5, 1, 2, 4, 8].map((n) => ({
                  value: String(n),
                  label: `${n} GB`,
                }))}
              />
            </div>
          </Field>
          <Field label="缩放 DPR / 色彩深度">
            <div className="grid grid-cols-2 gap-2">
              <Select
                className="w-full"
                value={String(fp.devicePixelRatio)}
                onValueChange={(v) => {
                  if (v) updateFp('devicePixelRatio', Number(v));
                }}
                options={[1, 1.25, 1.5, 2, 3].map((n) => ({
                  value: String(n),
                  label: `${n}x`,
                }))}
              />
              <Select
                className="w-full"
                value={String(fp.colorDepth)}
                onValueChange={(v) => {
                  if (v) updateFp('colorDepth', Number(v));
                }}
                options={[24, 30, 32].map((n) => ({
                  value: String(n),
                  label: `${n} bit`,
                }))}
              />
            </div>
          </Field>
        </div>

        {/* Protection Matrix in Soft Tonal Well */}
        <div className="rounded-[10px] bg-subtle/50 p-3.5 grid grid-cols-1 sm:grid-cols-2 gap-3">
          <Field label="Canvas 指纹">
            <Select
              size="sm"
              className="w-full"
              value={fp.canvas}
              onValueChange={(v) => {
                if (v) updateFp('canvas', v as FingerprintConfig['canvas']);
              }}
              options={[
                { value: 'noise', label: '确定性噪点（推荐）' },
                { value: 'real', label: '真实直通' },
                { value: 'block', label: '屏蔽读取' },
              ]}
            />
          </Field>
          <Field label="WebGL 图像 / 元数据">
            <div className="grid grid-cols-2 gap-2">
              <Select
                size="sm"
                className="w-full"
                value={fp.webglImage}
                onValueChange={(v) => {
                  if (v) updateFp('webglImage', v as FingerprintConfig['webglImage']);
                }}
                options={[
                  { value: 'noise', label: '图像噪点' },
                  { value: 'real', label: '图像真实' },
                ]}
              />
              <Select
                size="sm"
                className="w-full"
                value={fp.webglMetadata}
                onValueChange={(v) => {
                  if (v) updateFp('webglMetadata', v as FingerprintConfig['webglMetadata']);
                }}
                options={[
                  { value: 'custom', label: '元数据伪装' },
                  { value: 'real', label: '元数据真实' },
                ]}
              />
            </div>
          </Field>
          <Field label="Audio / ClientRects">
            <div className="grid grid-cols-2 gap-2">
              <Select
                size="sm"
                className="w-full"
                value={fp.audio}
                onValueChange={(v) => {
                  if (v) updateFp('audio', v as FingerprintConfig['audio']);
                }}
                options={[
                  { value: 'noise', label: '音频噪点' },
                  { value: 'real', label: '音频真实' },
                ]}
              />
              <Select
                size="sm"
                className="w-full"
                value={fp.clientRects}
                onValueChange={(v) => {
                  if (v) updateFp('clientRects', v as FingerprintConfig['clientRects']);
                }}
                options={[
                  { value: 'noise', label: '矩形噪点' },
                  { value: 'real', label: '矩形真实' },
                ]}
              />
            </div>
          </Field>
          <Field label="媒体设备 / 语音库">
            <div className="grid grid-cols-2 gap-2">
              <Select
                size="sm"
                className="w-full"
                value={fp.mediaDevices}
                onValueChange={(v) => {
                  if (v) updateFp('mediaDevices', v as FingerprintConfig['mediaDevices']);
                }}
                options={[
                  { value: 'noise', label: '设备噪点' },
                  { value: 'real', label: '设备真实' },
                  { value: 'block', label: '隐藏设备' },
                ]}
              />
              <Select
                size="sm"
                className="w-full"
                value={fp.speechVoices}
                onValueChange={(v) => {
                  if (v) updateFp('speechVoices', v as FingerprintConfig['speechVoices']);
                }}
                options={[
                  { value: 'noise', label: '语音对齐' },
                  { value: 'real', label: '语音真实' },
                ]}
              />
            </div>
          </Field>
        </div>

        <div className="grid grid-cols-1 sm:grid-cols-2 gap-3">
          <Field label="WebGL Vendor">
            <Input
              value={fp.webglVendor}
              onChange={(e) => updateFp('webglVendor', e.target.value)}
            />
          </Field>
          <Field label="字体伪装模式">
            <Select
              className="w-full"
              value={fp.fontsMode}
              onValueChange={(v) => {
                if (v) updateFp('fontsMode', v as FingerprintConfig['fontsMode']);
              }}
              options={[
                { value: 'custom', label: '白名单字体集' },
                { value: 'real', label: '真实系统字体' },
              ]}
            />
          </Field>
        </div>

        <Field label="WebGL Renderer">
          <Input
            className="font-mono text-[12px]"
            value={fp.webglRenderer}
            onChange={(e) => updateFp('webglRenderer', e.target.value)}
          />
        </Field>

        <div className="grid grid-cols-1 sm:grid-cols-3 gap-3">
          <Field label="设备名称 (Hostname)">
            <Input value={fp.deviceName} onChange={(e) => updateFp('deviceName', e.target.value)} />
          </Field>
          <Field label="MAC 地址标识">
            <Input
              className="font-mono text-[12px]"
              value={fp.macAddress}
              onChange={(e) => updateFp('macAddress', e.target.value)}
            />
          </Field>
          <Field label="Do Not Track">
            <Select
              className="w-full"
              value={fp.doNotTrack}
              onValueChange={(v) => {
                if (v) updateFp('doNotTrack', v as FingerprintConfig['doNotTrack']);
              }}
              options={[
                { value: 'default', label: '默认（不发送）' },
                { value: 'on', label: '开启 (1)' },
                { value: 'off', label: '关闭 (0)' },
              ]}
            />
          </Field>
        </div>

        <div className="flex flex-wrap gap-6 pt-1">
          <label className="inline-flex items-center gap-2 text-[12.5px] text-ink cursor-pointer">
            <Switch
              size="sm"
              checked={fp.portScanProtection}
              onCheckedChange={(v) => updateFp('portScanProtection', v)}
            />
            <span>本机端口扫描防护</span>
          </label>
          <label className="inline-flex items-center gap-2 text-[12.5px] text-ink cursor-pointer">
            <Switch
              size="sm"
              checked={fp.hardwareAcceleration}
              onCheckedChange={(v) => updateFp('hardwareAcceleration', v)}
            />
            <span>启用 GPU 硬件加速</span>
          </label>
        </div>
      </div>
    </div>
  );
}
