import { ShieldCheck } from 'lucide-react';
import type { DetectedEngine, InstalledKernel } from '../../api/types';
import { Badge } from '../../components/ui';
import { formatBytes } from '../../theme/tokens';

interface KernelHealthProps {
  activeChromium?: DetectedEngine;
  activeServo?: DetectedEngine;
  activeFpKernel?: InstalledKernel;
}

export function KernelHealth({ activeChromium, activeServo, activeFpKernel }: KernelHealthProps) {
  return (
    <section
      data-testid="kernel-health-panel"
      className="rounded-[12px] border border-hairline bg-canvas p-4 flex flex-col gap-2.5"
    >
      <div className="flex flex-wrap items-center justify-between gap-2">
        <div className="flex flex-wrap items-center gap-2">
          <ShieldCheck
            className={
              activeChromium?.isFingerprintPatched
                ? 'h-4 w-4 text-success'
                : 'h-4 w-4 text-accent'
            }
          />
          <span className="text-[14px] font-semibold text-ink">内核指纹健康体检</span>
          <Badge variant={activeChromium?.isFingerprintPatched ? 'success' : 'accent'}>
            {activeChromium?.isFingerprintPatched
              ? `C++ 底层指纹核激活 · ${activeChromium.version}`
              : `CDP + Stealth 回退模式 · ${activeChromium?.detectedName || 'Chromium'} ${activeChromium?.version || ''}`}
          </Badge>
        </div>
        {activeFpKernel && (
          <span className="tabular-nums text-[11.5px] text-ink-muted">
            磁盘占用 {formatBytes(activeFpKernel.diskSizeBytes || 0)} · SHA-256{' '}
            {activeFpKernel.sha256 ? `${activeFpKernel.sha256.slice(0, 12)}…` : '已校验'}
          </span>
        )}
      </div>
      <p className="m-0 text-[12px] text-ink-secondary leading-relaxed">
        {activeChromium?.isFingerprintPatched
          ? '当前已命中真 C++ 指纹内核：Canvas、WebGL、Audio、ClientRects、Fonts、HardwareConcurrency、Timezone 与 Accept-Language 全部由 Blink/Skia 底层原生直出，自动停用冲突 JS 原型链覆写以保持环境一致性。'
          : activeFpKernel
            ? '当前已手动切换为本机浏览器（CDP + Stealth 注入模式）；本机已安装 C++ 指纹版 Fingerprint-Chromium，可在下方「多版本内核快速切换」中一键切回底层指纹核。'
            : '当前本机尚未安装 C++ 指纹版 Fingerprint-Chromium，系统正以持久 CDP + Stealth 注入模式运行本机浏览器。建议从下方目录一键下载安装 Fingerprint-Chromium 获得底层防关联能力。'}
      </p>
      <div className="flex flex-wrap gap-1.5">
        {[
          { label: '--fingerprint=<seed>', ok: Boolean(activeChromium?.isFingerprintPatched) },
          {
            label: '--fingerprint-platform / brand=Chrome',
            ok: Boolean(activeChromium?.isFingerprintPatched),
          },
          {
            label: '--fingerprint-hardware-concurrency',
            ok: Boolean(activeChromium?.isFingerprintPatched),
          },
          {
            label: '--timezone / --lang / --accept-lang',
            ok: Boolean(activeChromium?.isFingerprintPatched),
          },
          { label: '--disable-non-proxied-udp (WebRTC 防泄漏)', ok: true },
          {
            label: activeChromium?.isFingerprintPatched
              ? '原生隐身（无 AutomationControlled 横幅）'
              : '--disable-blink-features=AutomationControlled',
            ok: true,
          },
          {
            label: 'Servo Rust 46 项指纹 (--userscripts + prefs.json + WebRTC/时区/地理)',
            ok: Boolean(activeServo?.available),
          },
        ].map((item) => (
          <Badge key={item.label} variant={item.ok ? 'success' : 'default'}>
            {item.ok ? '✓ ' : '○ '}
            {item.label}
          </Badge>
        ))}
      </div>
    </section>
  );
}
