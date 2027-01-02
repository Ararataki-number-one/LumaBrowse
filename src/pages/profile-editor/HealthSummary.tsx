import React, { useState } from 'react';
import { AlertTriangle, CheckCircle2, RefreshCw, ShieldCheck, Sparkles } from 'lucide-react';
import { api } from '../../api/client';
import type { EnvironmentAuditReport } from '../../api/types';
import { OsIcon } from '../../components/BrandLogo';
import { Badge, Button, Separator, toast } from '../../components/ui';
import { cn } from '../../lib/cn';

import { type ProfileEditorPageModel } from './useProfileEditorPageModel';

const DeepAuditResult = React.lazy(() => import('./DeepAuditResult'));

export function HealthSummary({
  model,
  inline = false,
}: {
  model: ProfileEditorPageModel;
  inline?: boolean;
}) {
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

  const rows: Array<{ label: string; value: React.ReactNode; testId?: string }> = [
    { label: '实际内核', value: <span className="font-medium text-ink">{kernelMeta.shortBadge}</span> },
    { label: '指纹引擎', value: kernelMeta.modeTag },
    {
      label: '系统身份',
      value: (
        <span className="inline-flex items-center gap-1.5 font-medium text-ink">
          <OsIcon os={fp.os} size={13} />
          <span>
            {fp.os.toUpperCase()} {fp.osVersion}
          </span>
        </span>
      ),
    },
    {
      label: '出口代理',
      testId: 'editor-summary-proxy',
      value: <span className="font-medium text-ink break-words">{proxyPreviewLabel}</span>,
    },
    { label: '时区语言', value: `${fp.timezone} · ${fp.languages[0] || 'auto'}` },
    {
      label: '屏幕硬件',
      value: (
        <span className="tabular-nums">
          {fp.screenWidth}×{fp.screenHeight} · {fp.cpuCores}C/{fp.deviceMemory}G
        </span>
      ),
    },
    { label: '网络防护', value: `${fp.webrtc} · ${fp.portScanProtection ? '端口已防护' : '默认'}` },
    { label: '噪点矩阵', value: `Canvas(${fp.canvas}) / Audio(${fp.audio})` },
  ];

  return (
    <div className={cn('flex flex-col gap-4', inline && 'rounded-[10px] bg-subtle/50 p-4')}>
      {/* 1. Consistency & 100-Point Lab Block */}
      <div className="flex flex-col gap-2.5">
        {fp.enabled && (
          <div
            data-testid={fpConflicts.length > 0 ? 'fp-audit-banner' : 'fp-audit-ok'}
            data-conflict-count={fpConflicts.length}
            className={cn(
              'rounded-[8px] px-3 py-2.5 flex flex-col gap-2',
              fpConflicts.length === 0
                ? 'bg-success-soft'
                : hasErrorConflict
                  ? 'bg-danger-soft'
                  : 'bg-warning-soft'
            )}
          >
            <div className="flex items-center justify-between gap-2">
              <span
                className={cn(
                  'inline-flex items-center gap-1.5 text-[12px] font-semibold',
                  fpConflicts.length === 0
                    ? 'text-success'
                    : hasErrorConflict
                      ? 'text-danger'
                      : 'text-warning'
                )}
              >
                {fpConflicts.length === 0 ? (
                  <>
                    <CheckCircle2 className="h-3.5 w-3.5 shrink-0" />
                    <span>一致性体检通过 · 0 冲突</span>
                  </>
                ) : (
                  <>
                    <AlertTriangle className="h-3.5 w-3.5 shrink-0" />
                    <span>发现 {fpConflicts.length} 项指纹冲突</span>
                  </>
                )}
              </span>
              {fpConflicts.length > 0 && (
                <button
                  type="button"
                  onClick={() => setAuditExpanded((v) => !v)}
                  className="text-[11.5px] font-medium text-accent hover:underline cursor-pointer"
                >
                  {auditExpanded ? '收起' : '详情'}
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
                        className="rounded-[7px] bg-canvas px-2.5 py-2 text-[11.5px] leading-relaxed"
                      >
                        <div className="flex items-center gap-1.5 font-semibold text-ink">
                          <Badge
                            variant={c.severity === 'error' ? 'danger' : 'warning'}
                            className="py-0 text-[10.5px]"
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

        {/* 100-Point Deep Audit */}
        <div data-testid="env-audit-score-card" className="flex flex-col gap-2">
          <div className="flex items-center justify-between gap-2">
            <span className="inline-flex items-center gap-1.5 text-[12.5px] font-semibold text-ink">
              <ShieldCheck className="h-3.5 w-3.5 text-accent" />
              <span>100 分深度体检</span>
            </span>
            <Button
              size="xs"
              variant="outline"
              data-testid="run-env-audit-btn"
              loading={auditing}
              onClick={() => void handleRunDeepAudit()}
            >
              <RefreshCw className="h-3 w-3" />
              <span>一键体检</span>
            </Button>
          </div>

          {deepAudit ? (
            <React.Suspense fallback={null}>
              <DeepAuditResult
                report={deepAudit}
                onFix={() => void handleRunDeepAudit(handleAutoAlignConflicts())}
              />
            </React.Suspense>
          ) : (
            <p className="m-0 text-[11.5px] text-ink-muted leading-relaxed">
              综合检验 WebRTC、DNS、UA-CH、时区语言、图形熵值与自动化特征。
            </p>
          )}
        </div>
      </div>

      <Separator />

      {/* 2. Live Environment Spec Sheet */}
      <div className="flex flex-col gap-2.5">
        <div className="flex items-center justify-between gap-2">
          <span className="text-[12.5px] font-semibold text-ink">实时环境摘要</span>
          <span className="text-[11.5px] text-ink-muted">
            {fp.enabled ? '46 项已防护' : '原生模式'}
          </span>
        </div>
        <dl className="m-0 flex flex-col gap-2 text-[12px]">
          {rows.map((row) => (
            <div key={row.label} className="flex items-start justify-between gap-3">
              <dt className="text-ink-muted shrink-0">{row.label}</dt>
              <dd
                data-testid={row.testId}
                className="m-0 text-right text-ink-secondary leading-relaxed min-w-0"
              >
                {row.value}
              </dd>
            </div>
          ))}
        </dl>
      </div>

      <Separator />

      {/* 3. Technical Footprints */}
      <div className="flex flex-col gap-2.5">
        <div>
          <div className="text-[11.5px] font-medium text-ink-muted mb-1">WebGL Renderer</div>
          <div className="text-[11.5px] text-ink-secondary leading-relaxed break-words">
            {kernelMeta.isFingerprintPatched
              ? fp.webglImage === 'real' && fp.webglMetadata === 'real'
                ? '宿主机真实 GPU 直通（未开启 WebGL 噪点）'
                : `C++ 底层真实硬件 GPU + 确定性噪点（seed ${fp.seed}）`
              : fp.webglRenderer}
          </div>
        </div>
        <div>
          <div className="text-[11.5px] font-medium text-ink-muted mb-1">User-Agent</div>
          <div className="font-mono text-[11.5px] text-ink-secondary leading-relaxed break-words">
            {fp.userAgent}
          </div>
        </div>
      </div>
    </div>
  );
}
