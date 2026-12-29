export interface EnvironmentAuditItem {
  id: string;
  category: string;
  title: string;
  status: 'pass' | 'warn' | 'fail';
  score: number;
  maxScore: number;
  detail: string;
  fixHint: string;
  autoFixable: boolean;
}

export interface EnvironmentAuditReport {
  auditedAt: number;
  score: number;
  grade: string;
  summary: string;
  liveVerified: boolean;
  fixableCount: number;
  checks: EnvironmentAuditItem[];
}
