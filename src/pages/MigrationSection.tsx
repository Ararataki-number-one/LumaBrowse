import { ArrowRightLeft, Database, Download, Upload } from 'lucide-react';

import { Button, Input, Popover } from '../components/ui';
import type { DataPageModel } from './data/useDataPageModel';

type Props = Pick<
  DataPageModel,
  | 'migrating'
  | 'migrationReport'
  | 'v12PathPopover'
  | 'setV12PathPopover'
  | 'v12ManualPath'
  | 'setV12ManualPath'
  | 'setImportModalOpen'
  | 'handleMigrateV12'
  | 'handleExportSettings'
>;
export default function MigrationSection({
  migrating,
  migrationReport,
  v12PathPopover,
  setV12PathPopover,
  v12ManualPath,
  setV12ManualPath,
  setImportModalOpen,
  handleMigrateV12,
  handleExportSettings,
}: Props) {
  return (
    <div className="flex flex-col gap-3.5">
      {/* v1.2 Migration */}
      <section className="rounded-[12px] border border-hairline bg-canvas p-4 flex flex-col gap-3">
        <div className="flex flex-wrap items-start justify-between gap-3">
          <div className="min-w-0 flex-1">
            <div className="flex items-center gap-2 text-[14.5px] font-semibold text-ink">
              <ArrowRightLeft className="h-4 w-4 text-accent" />
              <span>LumaBrowse v1.2 无损一键迁移</span>
            </div>
            <p className="m-0 mt-1 text-[12px] text-ink-muted">
              自动迁移旧版窗口、46 项指纹、代理库、账号与扩展，并将旧版 WebView2
              运行时无缝升级为真实独立 Chromium 内核。
            </p>
          </div>
          <div className="flex flex-wrap items-center gap-1.5 shrink-0">
            <Button
              size="sm"
              variant="primary"
              loading={migrating}
              onClick={() => void handleMigrateV12(false)}
            >
              自动检测并迁移
            </Button>
            <Button
              size="sm"
              variant="outline"
              loading={migrating}
              onClick={() => void handleMigrateV12(true)}
            >
              手动选择 v1.2 文件
            </Button>
            <Popover
              open={v12PathPopover}
              onOpenChange={setV12PathPopover}
              align="end"
              trigger={
                <Button size="sm" variant="outline" data-testid="v12-path-popover-btn">
                  指定路径
                </Button>
              }
              content={
                <div className="flex items-center gap-1.5 w-[336px]">
                  <Input
                    size="sm"
                    containerClassName="flex-1"
                    data-testid="v12-manual-path-input"
                    placeholder="粘贴 profiles.json 完整路径..."
                    value={v12ManualPath}
                    onChange={(e) => setV12ManualPath(e.target.value)}
                    onKeyDown={(e) => {
                      if (e.key === 'Enter' && v12ManualPath.trim()) {
                        void handleMigrateV12(false, v12ManualPath.trim());
                      }
                    }}
                  />
                  <Button
                    size="sm"
                    variant="primary"
                    data-testid="v12-manual-path-submit"
                    loading={migrating}
                    onClick={() =>
                      v12ManualPath.trim() && void handleMigrateV12(false, v12ManualPath.trim())
                    }
                  >
                    迁移
                  </Button>
                </div>
              }
            />
          </div>
        </div>

        {migrationReport && (
          <div
            data-testid="v12-migration-report"
            className="rounded-[9px] border border-success/30 bg-success-soft px-3.5 py-2.5 text-[12.5px] text-ink"
          >
            <div className="font-semibold">
              迁移完成：导入 {migrationReport.importedProfiles} 个窗口、
              {migrationReport.importedRoutes} 条代理、{migrationReport.importedAccounts} 条账号、
              {migrationReport.importedExtensions} 个扩展
            </div>
            <div className="mt-0.5 text-[12px] text-ink-secondary">
              来源：{migrationReport.sourcePath}；其中 {migrationReport.migratedWebview2Count} 个旧版
              WebView2 窗口已自动升级为真实 Chromium 独立内核。
            </div>
          </div>
        )}
      </section>

      {/* Global Export & Import */}
      <section className="rounded-[12px] border border-hairline bg-canvas p-4 flex flex-wrap items-center justify-between gap-3">
        <div className="min-w-0 flex-1">
          <div className="flex items-center gap-2 text-[14.5px] font-semibold text-ink">
            <Database className="h-4 w-4 text-accent" />
            <span>全局配置导出与批量表格导入（JSON / CSV / TSV）</span>
          </div>
          <p className="m-0 mt-1 text-[12px] text-ink-muted">
            所有导出自动过滤代理与账号明文密钥；导入前提供字段解析预览，确保数据安全可控。
          </p>
        </div>
        <div className="flex items-center gap-1.5 shrink-0">
          <Button size="sm" variant="outline" onClick={() => void handleExportSettings()}>
            <Download className="h-3.5 w-3.5" />
            <span>导出脱敏 JSON</span>
          </Button>
          <Button size="sm" variant="primary" onClick={() => setImportModalOpen(true)}>
            <Upload className="h-3.5 w-3.5" />
            <span>批量导入 (JSON / CSV / TSV)</span>
          </Button>
        </div>
      </section>
    </div>
  );
}
