import { reportError } from '../../runtime/actions';
import { type DataTab } from './useDataPageModel';
import { FolderOpen } from 'lucide-react';
import { api } from '../../api/client';
import { formatBytes } from '../../theme/tokens';

import { Button, SegmentedTabs } from '../../components/ui';

import { type DataPageModel } from './useDataPageModel';

export function Overview({ model }: { model: DataPageModel }) {
  const { bootstrap, activeTab, setActiveTab, storageReport, integrityReport } = model;
  return (
    <>
      {/* Top KPI Strip (Uniform pure-data KPI baseline, zero proxy-count contradictions) */}
      <div className="grid grid-cols-2 sm:grid-cols-4 gap-3">
        <div className="rounded-[10px] border border-hairline bg-subtle/50 px-3.5 py-2.5 flex flex-col justify-between gap-1">
          <span className="text-[11.5px] text-ink-muted">持久化引擎</span>
          <span className="text-[16px] font-bold text-ink leading-tight">redb ACID + DPAPI</span>
          <span className="text-[11px] text-ink-muted">本机硬件绑定加密</span>
        </div>
        <div className="rounded-[10px] border border-hairline bg-subtle/50 px-3.5 py-2.5 flex flex-col justify-between gap-1">
          <span className="text-[11.5px] text-ink-muted">代理 IP 线路</span>
          <span className="text-[20px] font-bold text-ink tabular-nums leading-tight">
            {bootstrap?.routes.length ?? 0}
          </span>
          <span className="text-[11px] text-ink-muted tabular-nums">
            含 {(bootstrap?.routes ?? []).filter((r) => r.hasAuth).length} 条 DPAPI 认证
          </span>
        </div>
        <div className="rounded-[10px] border border-hairline bg-subtle/50 px-3.5 py-2.5 flex flex-col justify-between gap-1">
          <span className="text-[11.5px] text-ink-muted">DPAPI 保护账号</span>
          <span className="text-[20px] font-bold text-ink tabular-nums leading-tight">
            {bootstrap?.dpapi.encryptedAccounts ?? 0}
          </span>
          <span className="text-[11px] text-ink-muted">账密与 2FA 零明文</span>
        </div>
        <div className="rounded-[10px] border border-hairline bg-subtle/50 px-3.5 py-2.5 flex flex-col justify-between gap-1">
          <span className="text-[11.5px] text-ink-muted">本地数据总占用</span>
          <span className="text-[20px] font-bold text-ink tabular-nums leading-tight">
            {storageReport ? formatBytes(storageReport.totalBytes) : '—'}
          </span>
          <span className="text-[11px] text-ink-muted tabular-nums">
            托管内核 {storageReport ? formatBytes(storageReport.kernelsBytes) : '—'}
          </span>
        </div>
      </div>

      {/* Edge 3-Tab Organization + Open Local Data Dir action */}
      <div className="flex flex-wrap items-center justify-between gap-2">
        <div data-testid="data-page-tabs">
          <SegmentedTabs
            aria-label="数据管理分类"
            value={activeTab}
            onValueChange={(v) => setActiveTab(v as DataTab)}
            items={[
              {
                value: 'health',
                label: '健康体检与瘦身',
                badge:
                  integrityReport && !integrityReport.healthy
                    ? integrityReport.issues.length
                    : undefined,
                'data-testid': 'data-tab-health',
              },
              {
                value: 'backup',
                label: '备份与迁移',
                'data-testid': 'data-tab-backup',
              },
              {
                value: 'migrate',
                label: '旧版迁移与批量导入',
                'data-testid': 'data-tab-migrate',
              },
            ]}
          />
        </div>
        <div className="flex items-center gap-2.5">
          <span className="hidden lg:inline text-[11.5px] text-ink-muted">
            Windows DPAPI 硬件绑定加密，零明文外泄
          </span>
          <Button size="xs" variant="outline" onClick={() => void api.openDataDir().catch(reportError)}>
            <FolderOpen className="h-3.5 w-3.5" />
            <span>打开本地目录</span>
          </Button>
        </div>
      </div>
    </>
  );
}
