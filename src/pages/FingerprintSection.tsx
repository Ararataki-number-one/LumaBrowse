import { Dices } from 'lucide-react';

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

/**
 * Masks any proxy string so plaintext proxy credentials NEVER echo into the summary card DOM.
 */

type Props = Pick<ProfileEditorPageModel, 'updateFp' | 'handleRandomize' | 'fp'>;
export default function FingerprintSection({ updateFp, handleRandomize, fp }: Props) {
  return (
    <div className="border-t border-hairline p-4 flex flex-col gap-3.5">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <label className="inline-flex items-center gap-2 text-[12.5px] font-medium text-ink cursor-pointer">
          <Switch size="sm" checked={fp.enabled} onCheckedChange={(v) => updateFp('enabled', v)} />
          <span>启用底层抗关联指纹保护</span>
        </label>
        <div className="flex items-center gap-1.5">
          <Button size="xs" variant="outline" onClick={() => void handleRandomize(fp.os, 'hardware')}>
            仅随机硬件/显卡
          </Button>
          <Button
            size="xs"
            variant="outline"
            className="border-accent/35 text-accent hover:bg-accent-soft"
            onClick={() => void handleRandomize(fp.os, 'all')}
          >
            <Dices className="h-3 w-3" />
            <span>重新随机全部 46 项</span>
          </Button>
        </div>
      </div>

      {/* Group 1: OS & Version */}
      <div className="grid grid-cols-2 sm:grid-cols-4 gap-2.5">
        <div className="flex flex-col gap-1">
          <span className="text-[11.5px] text-ink-secondary">操作系统</span>
          <Select
            size="sm"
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
        </div>
        <div className="flex flex-col gap-1">
          <span className="text-[11.5px] text-ink-secondary">系统版本</span>
          <Input
            size="sm"
            value={fp.osVersion}
            onChange={(e) => updateFp('osVersion', e.target.value)}
          />
        </div>
        <div className="flex flex-col gap-1">
          <span className="text-[11.5px] text-ink-secondary">浏览器主版本</span>
          <Select
            size="sm"
            data-testid="fp-browser-version-select"
            className="w-full"
            value={fp.browserVersion}
            onValueChange={(v) => {
              if (v) updateFp('browserVersion', v);
            }}
            options={['159', '150', '148', '146', '144', '140', '134'].map((v) => ({
              value: v,
              label: `v${v}`,
            }))}
          />
        </div>
        <div className="flex flex-col gap-1">
          <span className="text-[11.5px] text-ink-secondary">指纹种子 (Seed)</span>
          <Input
            size="sm"
            type="number"
            min={1}
            className="tabular-nums"
            value={String(fp.seed)}
            onChange={(e) => updateFp('seed', Number(e.target.value) || 1)}
          />
        </div>
      </div>

      {/* UA & Platform */}
      <div className="grid grid-cols-1 sm:grid-cols-[130px_1fr_130px] gap-2.5">
        <div className="flex flex-col gap-1">
          <span className="text-[11.5px] text-ink-secondary">UA 模式</span>
          <Select
            size="sm"
            className="w-full"
            value={fp.userAgentMode}
            onValueChange={(v) => {
              if (v) updateFp('userAgentMode', v as FingerprintConfig['userAgentMode']);
            }}
            options={[
              { value: 'auto', label: '自动对齐' },
              { value: 'custom', label: '自定义' },
            ]}
          />
        </div>
        <div className="flex flex-col gap-1">
          <span className="text-[11.5px] text-ink-secondary">User-Agent</span>
          <Input
            size="sm"
            data-testid="fp-ua-input"
            value={fp.userAgent}
            onChange={(e) => updateFp('userAgent', e.target.value)}
          />
        </div>
        <div className="flex flex-col gap-1">
          <span className="text-[11.5px] text-ink-secondary">Platform</span>
          <Input
            size="sm"
            data-testid="fp-platform-input"
            value={fp.platform}
            onChange={(e) => updateFp('platform', e.target.value)}
          />
        </div>
      </div>

      {/* Geo, Timezone, Language, WebRTC */}
      <div className="grid grid-cols-1 sm:grid-cols-2 lg:grid-cols-4 gap-2.5">
        <div className="flex flex-col gap-1">
          <span className="text-[11.5px] text-ink-secondary">时区模式 / 时区</span>
          <div className="flex gap-1">
            <Select
              size="sm"
              className="w-[44%]"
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
              size="sm"
              className="w-[56%]"
              value={fp.timezone}
              onValueChange={(v) => {
                if (v) updateFp('timezone', v);
              }}
              options={TIMEZONE_PRESETS.map((tz) => ({ value: tz, label: tz }))}
            />
          </div>
        </div>
        <div className="flex flex-col gap-1">
          <span className="text-[11.5px] text-ink-secondary">语言模式 / 语言</span>
          <div className="flex gap-1">
            <Select
              size="sm"
              className="w-[42%]"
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
              size="sm"
              containerClassName="w-[58%]"
              className="w-[58%]"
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
        </div>
        <div className="flex flex-col gap-1">
          <span className="text-[11.5px] text-ink-secondary">WebRTC 策略</span>
          <Select
            size="sm"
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
        </div>
        <div className="flex flex-col gap-1">
          <span className="text-[11.5px] text-ink-secondary">地理位置权限</span>
          <Select
            size="sm"
            className="w-full"
            value={fp.geolocationMode}
            onValueChange={(v) => {
              if (v) {
                updateFp('geolocationMode', v as FingerprintConfig['geolocationMode']);
              }
            }}
            options={[
              { value: 'prompt', label: '询问（匹配代理）' },
              { value: 'ip', label: '按 IP 自动填充' },
              { value: 'custom', label: '自定义经纬度' },
              { value: 'block', label: '拒绝访问' },
            ]}
          />
        </div>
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

      {/* Screen & Hardware */}
      <div className="grid grid-cols-2 sm:grid-cols-4 gap-2.5">
        <div className="flex flex-col gap-1">
          <span className="text-[11.5px] text-ink-secondary">屏幕模式</span>
          <Select
            size="sm"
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
        </div>
        <div className="flex flex-col gap-1">
          <span className="text-[11.5px] text-ink-secondary">分辨率预设</span>
          <Select
            size="sm"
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
        </div>
        <div className="flex flex-col gap-1">
          <span className="text-[11.5px] text-ink-secondary">CPU / 内存</span>
          <div className="flex gap-1">
            <Select
              size="sm"
              className="w-1/2"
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
              size="sm"
              className="w-1/2"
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
        </div>
        <div className="flex flex-col gap-1">
          <span className="text-[11.5px] text-ink-secondary">缩放 DPR / 色深</span>
          <div className="flex gap-1">
            <Select
              size="sm"
              className="w-1/2"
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
              size="sm"
              className="w-1/2"
              value={String(fp.colorDepth)}
              onValueChange={(v) => {
                if (v) updateFp('colorDepth', Number(v));
              }}
              options={[24, 30, 32].map((n) => ({
                value: String(n),
                label: `${n}bit`,
              }))}
            />
          </div>
        </div>
      </div>

      {/* Noise Matrix */}
      <div className="grid grid-cols-2 sm:grid-cols-4 gap-2.5">
        <div className="flex flex-col gap-1">
          <span className="text-[11.5px] text-ink-secondary">Canvas 指纹</span>
          <Select
            size="sm"
            className="w-full"
            value={fp.canvas}
            onValueChange={(v) => {
              if (v) updateFp('canvas', v as FingerprintConfig['canvas']);
            }}
            options={[
              { value: 'noise', label: '确定性噪点' },
              { value: 'real', label: '真实' },
              { value: 'block', label: '屏蔽读取' },
            ]}
          />
        </div>
        <div className="flex flex-col gap-1">
          <span className="text-[11.5px] text-ink-secondary">WebGL 图像 / 元数据</span>
          <div className="flex gap-1">
            <Select
              size="sm"
              className="w-1/2"
              value={fp.webglImage}
              onValueChange={(v) => {
                if (v) updateFp('webglImage', v as FingerprintConfig['webglImage']);
              }}
              options={[
                { value: 'noise', label: '噪点' },
                { value: 'real', label: '真实' },
              ]}
            />
            <Select
              size="sm"
              className="w-1/2"
              value={fp.webglMetadata}
              onValueChange={(v) => {
                if (v) updateFp('webglMetadata', v as FingerprintConfig['webglMetadata']);
              }}
              options={[
                { value: 'custom', label: '伪装' },
                { value: 'real', label: '真实' },
              ]}
            />
          </div>
        </div>
        <div className="flex flex-col gap-1">
          <span className="text-[11.5px] text-ink-secondary">Audio / ClientRects</span>
          <div className="flex gap-1">
            <Select
              size="sm"
              className="w-1/2"
              value={fp.audio}
              onValueChange={(v) => {
                if (v) updateFp('audio', v as FingerprintConfig['audio']);
              }}
              options={[
                { value: 'noise', label: '噪点' },
                { value: 'real', label: '真实' },
              ]}
            />
            <Select
              size="sm"
              className="w-1/2"
              value={fp.clientRects}
              onValueChange={(v) => {
                if (v) updateFp('clientRects', v as FingerprintConfig['clientRects']);
              }}
              options={[
                { value: 'noise', label: '噪点' },
                { value: 'real', label: '真实' },
              ]}
            />
          </div>
        </div>
        <div className="flex flex-col gap-1">
          <span className="text-[11.5px] text-ink-secondary">媒体设备 / 语音库</span>
          <div className="flex gap-1">
            <Select
              size="sm"
              className="w-1/2"
              value={fp.mediaDevices}
              onValueChange={(v) => {
                if (v) updateFp('mediaDevices', v as FingerprintConfig['mediaDevices']);
              }}
              options={[
                { value: 'noise', label: '噪点' },
                { value: 'real', label: '真实' },
                { value: 'block', label: '隐藏' },
              ]}
            />
            <Select
              size="sm"
              className="w-1/2"
              value={fp.speechVoices}
              onValueChange={(v) => {
                if (v) updateFp('speechVoices', v as FingerprintConfig['speechVoices']);
              }}
              options={[
                { value: 'noise', label: '噪点' },
                { value: 'real', label: '真实' },
              ]}
            />
          </div>
        </div>
      </div>

      {/* WebGL Strings */}
      <div className="grid grid-cols-1 sm:grid-cols-3 gap-2.5">
        <div className="flex flex-col gap-1">
          <span className="text-[11.5px] text-ink-secondary">WebGL Vendor</span>
          <Input
            size="sm"
            value={fp.webglVendor}
            onChange={(e) => updateFp('webglVendor', e.target.value)}
          />
        </div>
        <div className="sm:col-span-2 flex flex-col gap-1">
          <span className="text-[11.5px] text-ink-secondary">WebGL Renderer</span>
          <Input
            size="sm"
            value={fp.webglRenderer}
            onChange={(e) => updateFp('webglRenderer', e.target.value)}
          />
        </div>
      </div>

      {/* Device / MAC / DNT / Fonts */}
      <div className="grid grid-cols-2 sm:grid-cols-4 gap-2.5">
        <div className="flex flex-col gap-1">
          <span className="text-[11.5px] text-ink-secondary">设备名称 (Hostname)</span>
          <Input
            size="sm"
            value={fp.deviceName}
            onChange={(e) => updateFp('deviceName', e.target.value)}
          />
        </div>
        <div className="flex flex-col gap-1">
          <span className="text-[11.5px] text-ink-secondary">MAC 地址标识</span>
          <Input
            size="sm"
            value={fp.macAddress}
            onChange={(e) => updateFp('macAddress', e.target.value)}
          />
        </div>
        <div className="flex flex-col gap-1">
          <span className="text-[11.5px] text-ink-secondary">Do Not Track</span>
          <Select
            size="sm"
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
        </div>
        <div className="flex flex-col gap-1">
          <span className="text-[11.5px] text-ink-secondary">字体伪装模式</span>
          <Select
            size="sm"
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
        </div>
      </div>

      <div className="flex flex-wrap gap-5 pt-1">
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
  );
}
