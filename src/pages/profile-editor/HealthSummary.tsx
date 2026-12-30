import { AlertTriangle, CheckCircle2, RefreshCw, ShieldCheck, Sparkles } from 'lucide-react';
import { useState } from 'react';
import { api } from '../../api/client';
import type { EnvironmentAuditReport } from '../../api/types';
import { OsIcon } from '../../components/BrandLogo';
import { Badge, Button, Separator, toast } from '../../components/ui';
import { cn } from '../../lib/cn';

import { type ProfileEditorPageModel } from './useProfileEditorPageModel';

export function HealthSummary({ model }: { model: ProfileEditorPageModel }) {
  const {
    auditExpanded,
    setAuditExpanded,
    editingProfileId,
    config,
    fp,
    kernelMeta,
    fpConflicts,
    handleAutoAlignConflicts,
    proxyPreviewLabel,
    hasErrorConflict,
  } = model;
  const [audit, setAudit] = useState<{ draft: typeof config; report: EnvironmentAuditReport }>();
  const deepAudit = audit?.draft === config ? audit.report : null;
  const [auditing, setAuditing] = useState(false);

  const handleRunDeepAudit = async (draft = config) => {
    setAuditing(true);
    try {
      const report = await api.auditProfileEnvironment(
        editingProfileId > 0 ? editingProfileId : null,
        draft,
        editingProfileId > 0
      );
      setAudit({ draft, report });
      toast.info(`环境防关联体检得分：${report.score}/100 (${report.grade})`);
    } catch (e) {
      toast.error(String(e));
    } finally {
      setAuditing(false);
    }
  };
  return (
    <>
      {/* Right Sticky Live Health Audit & Fingerprint Summary */}
      <aside className="sticky top-0 flex flex-col gap-3">
        {/* Plain-Language Green/Amber/Red Live Consistency Audit Card */}
        {fp.enabled && (
          <div
            data-testid={fpConflicts.length > 0 ? 'fp-audit-banner' : 'fp-audit-ok'}
            data-conflict-count={fpConflicts.length}
            className={cn(
              'rounded-[12px] border p-3.5 flex flex-col gap-2',
              fpConflicts.length === 0
                ? 'border-success/35 bg-success-soft'
                : hasErrorConflict
                  ? 'border-danger/35 bg-danger-soft'
                  : 'border-warning/35 bg-warning-soft'
            )}
          >
            <div className="flex items-center justify-between gap-2">
              <span
                className={cn(
                  'inline-flex items-center gap-1.5 text-[12.5px] font-semibold',
                  fpConflicts.length === 0
                    ? 'text-success'
                    : hasErrorConflict
                      ? 'text-danger'
                      : 'text-warning'
                )}
              >
                {fpConflicts.length === 0 ? (
                  <>
                    <CheckCircle2 className="h-4 w-4 shrink-0" />
                    <span>指纹一致性体检通过（0 冲突）</span>
                  </>
                ) : (
                  <>
                    <AlertTriangle className="h-4 w-4 shrink-0" />
                    <span>发现 {fpConflicts.length} 项指纹冲突隐患</span>
                  </>
                )}
              </span>
              {fpConflicts.length > 0 && (
                <button
                  type="button"
                  onClick={() => setAuditExpanded((v) => !v)}
                  className="text-[11.5px] font-medium text-accent hover:underline cursor-pointer"
                >
                  {auditExpanded ? '收起' : '展开'}
                </button>
              )}
            </div>

            {fpConflicts.length > 0 && (
              <>
                {auditExpanded && (
                  <div className="flex flex-col gap-1.5">
                    {fpConflicts.map((c) => (
                      <div
                        key={c.id}
                        data-testid={`fp-conflict-${c.id}`}
                        className="rounded-[8px] border border-hairline bg-canvas px-2.5 py-2 text-[11.5px] leading-snug"
                      >
                        <div className="flex items-center gap-1.5 font-semibold text-ink">
                          <Badge
                            variant={c.severity === 'error' ? 'danger' : 'warning'}
                            className="py-0 text-[10px]"
                          >
                            {c.severity === 'error' ? '高危' : '警告'}
                          </Badge>
                          <span>{c.title}</span>
                        </div>
                        <div className="mt-1 text-ink-secondary">{c.detail}</div>
                      </div>
                    ))}
                  </div>
                )}
                <Button
                  size="sm"
                  variant="primary"
                  className="w-full"
                  data-testid="fp-auto-align-btn"
                  onClick={handleAutoAlignConflicts}
                >
                  <Sparkles className="h-3.5 w-3.5" />
                  <span>一键全部自动对齐 ({fpConflicts.length} 项)</span>
                </Button>
              </>
            )}
          </div>
        )}

        {/* 100-Point Anti-Detect Deep Audit Score Card */}
        <div
          data-testid="env-audit-score-card"
          className="rounded-[12px] border border-hairline bg-canvas p-3.5 flex flex-col gap-2.5"
        >
          <div className="flex items-center justify-between gap-2">
            <span className="inline-flex items-center gap-1.5 text-[12.5px] font-semibold text-ink">
              <ShieldCheck className="h-4 w-4 text-accent" />
              <span>防关联 100 分体检实验室</span>
            </span>
            <Button
              size="xs"
              variant="outline"
              data-testid="run-env-audit-btn"
              loading={auditing}
              onClick={() => void handleRunDeepAudit()}
            >
              <RefreshCw className="h-3 w-3" />
              <span>一键体检打分</span>
            </Button>
          </div>
          {deepAudit ? (
            <div className="flex flex-col gap-2">
              <div className="flex items-center justify-between gap-2">
                <div className="flex items-center gap-1.5">
                  <span
                    data-testid="env-audit-score-value"
                    className="tabular-nums text-[14px] font-semibold text-ink"
                  >
                    {deepAudit.score} / 100
                  </span>
                  <Badge
                    variant={
                      deepAudit.score >= 85
                        ? 'success'
                        : deepAudit.score >= 70
                          ? 'warning'
                          : 'danger'
                    }
                  >
                    等级 {deepAudit.grade}
                  </Badge>
                  {deepAudit.liveVerified && <Badge variant="accent">含实机运行态复验</Badge>}
                </div>
                {deepAudit.fixableCount > 0 && (
                  <Button
                    size="xs"
                    variant="primary"
                    onClick={() => {
                      void handleRunDeepAudit(handleAutoAlignConflicts());
                    }}
                  >
                    修复 {deepAudit.fixableCount} 项
                  </Button>
                )}
              </div>
              <div className="h-1.5 overflow-hidden rounded-full bg-subtle">
                <div
                  style={{ width: `${deepAudit.score}%` }}
                  className={cn(
                    'h-full rounded-full transition-[width] duration-150',
                    deepAudit.score >= 85
                      ? 'bg-success'
                      : deepAudit.score >= 70
                        ? 'bg-warning'
                        : 'bg-danger'
                  )}
                />
              </div>
              <div className="flex flex-col gap-1">
                {deepAudit.checks.map((item) => (
                  <div
                    key={item.id}
                    className="flex items-center justify-between gap-2 rounded-[6px] bg-subtle/60 px-2 py-1 text-[11px]"
                  >
                    <span className="truncate text-ink">{item.title}</span>
                    <Badge
                      variant={
                        item.status === 'pass'
                          ? 'success'
                          : item.status === 'warn'
                            ? 'warning'
                            : 'danger'
                      }
                      className="tabular-nums shrink-0"
                    >
                      {item.score}/{item.maxScore}
                    </Badge>
                  </div>
                ))}
              </div>
            </div>
          ) : (
            <div className="text-[11.5px] text-ink-muted leading-relaxed">
              点击上方按钮综合评估 WebRTC、DNS 隔离、UA/Client Hints、地域时区、Canvas/WebGL 熵值与自动化特征（10 维 100 分）。
            </div>
          )}
        </div>

        {/* Live Environment Summary Card */}
        <div className="rounded-[12px] border border-hairline bg-subtle/60 p-4 flex flex-col gap-3">
          <div className="flex items-center justify-between gap-2">
            <span className="text-[13.5px] font-semibold text-ink">实时环境摘要</span>
            <Badge variant={fp.enabled ? 'success' : 'default'}>
              {fp.enabled ? '46 项指纹已防护' : '原生模式'}
            </Badge>
          </div>

          <div className="flex flex-col gap-2 text-[12px]">
            <div className="flex items-center justify-between gap-2">
              <span className="text-ink-muted">实际内核</span>
              <span className="font-semibold text-ink text-right">{kernelMeta.shortBadge}</span>
            </div>
            <div className="flex items-center justify-between gap-2">
              <span className="text-ink-muted">指纹模式</span>
              <span className="text-ink-secondary text-right">{kernelMeta.modeTag}</span>
            </div>
            <div className="flex items-center justify-between gap-2">
              <span className="text-ink-muted">系统身份</span>
              <span className="inline-flex items-center gap-1.5 font-medium text-ink">
                <OsIcon os={fp.os} size={13} />
                {fp.os.toUpperCase()} {fp.osVersion}
              </span>
            </div>
            <div className="flex items-start justify-between gap-2">
              <span className="text-ink-muted shrink-0">出口代理</span>
              <span
                data-testid="editor-summary-proxy"
                className="font-medium text-ink text-right break-words"
              >
                {proxyPreviewLabel}
              </span>
            </div>
            <div className="flex items-center justify-between gap-2">
              <span className="text-ink-muted">时区 / 语言</span>
              <span className="text-ink-secondary text-right">
                {fp.timezone} · {fp.languages[0] || 'auto'}
              </span>
            </div>
            <div className="flex items-center justify-between gap-2">
              <span className="text-ink-muted">屏幕 / 硬件</span>
              <span className="tabular-nums text-ink-secondary text-right">
                {fp.screenWidth}×{fp.screenHeight} · {fp.cpuCores}C/{fp.deviceMemory}G
              </span>
            </div>
            <div className="flex items-center justify-between gap-2">
              <span className="text-ink-muted">WebRTC / 端口防护</span>
              <span className="text-ink-secondary text-right">
                {fp.webrtc} · {fp.portScanProtection ? '已防护' : '关闭'}
              </span>
            </div>
            <div className="flex items-center justify-between gap-2">
              <span className="text-ink-muted">噪点矩阵</span>
              <span className="text-ink-secondary text-right">
                Canvas({fp.canvas}) / Audio({fp.audio})
              </span>
            </div>

            <Separator />

            <div>
              <div className="text-[11px] text-ink-muted mb-0.5">WebGL Renderer</div>
              <div className="text-[11.5px] text-ink-secondary leading-snug break-words">
                {kernelMeta.isFingerprintPatched
                  ? fp.webglImage === 'real' && fp.webglMetadata === 'real'
                    ? '宿主机真实 GPU 直通（C++ 未开启 WebGL 噪点）'
                    : `C++ 底层真实硬件 GPU + 确定性噪点（seed ${fp.seed}）`
                  : fp.webglRenderer}
              </div>
            </div>
            <div>
              <div className="text-[11px] text-ink-muted mb-0.5">User-Agent</div>
              <div className="text-[11.5px] text-ink-secondary leading-snug break-words">
                {fp.userAgent}
              </div>
            </div>
          </div>
        </div>
      </aside>
    </>
  );
}
