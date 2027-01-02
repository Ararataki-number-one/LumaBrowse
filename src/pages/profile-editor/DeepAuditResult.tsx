import type { EnvironmentAuditReport } from '../../api/types';
import { Badge, Button } from '../../components/ui';
import { cn } from '../../lib/cn';

export default function DeepAuditResult({
  report,
  onFix,
}: {
  report: EnvironmentAuditReport;
  onFix: () => void;
}) {
  const tone = report.score >= 85 ? 'success' : report.score >= 70 ? 'warning' : 'danger';
  return (
    <div className="flex flex-col gap-2">
      <div className="flex items-center justify-between gap-2">
        <div className="flex items-center gap-1.5">
          <span
            data-testid="env-audit-score-value"
            className="tabular-nums text-[14px] font-semibold text-ink"
          >
            {report.score} / 100
          </span>
          <Badge variant={tone}>{report.grade}</Badge>
          {report.liveVerified && <Badge variant="accent">实机复验</Badge>}
        </div>
        {report.fixableCount > 0 && (
          <Button size="xs" variant="primary" onClick={onFix}>
            修复 {report.fixableCount} 项
          </Button>
        )}
      </div>
      <div className="h-1.5 overflow-hidden rounded-full bg-hover">
        <div
          style={{ width: `${report.score}%` }}
          className={cn(
            'h-full rounded-full transition-[width] duration-150',
            tone === 'success' ? 'bg-success' : tone === 'warning' ? 'bg-warning' : 'bg-danger'
          )}
        />
      </div>
      <div className="flex flex-col gap-1">
        {report.checks.map((item) => (
          <div
            key={item.id}
            className="flex items-center justify-between gap-2 rounded-[6px] bg-canvas px-2 py-1 text-[11.5px]"
          >
            <span className="truncate text-ink">{item.title}</span>
            <span
              className={cn(
                'tabular-nums shrink-0 font-medium',
                item.status === 'pass'
                  ? 'text-success'
                  : item.status === 'warn'
                    ? 'text-warning'
                    : 'text-danger'
              )}
            >
              {item.score}/{item.maxScore}
            </span>
          </div>
        ))}
      </div>
    </div>
  );
}
