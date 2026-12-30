import { useRequests } from '../../runtime/useRequests';
import { useMemo, useState } from 'react';
import { Upload } from 'lucide-react';
import { api } from '../../api/client';
import { Badge, Button, Dialog, Textarea, toast } from '../../components/ui';
import { useAppStore } from '../../store/useAppStore';
import { formatProfileCode } from '../../theme/tokens';
import { parseAccountBatch } from './parseAccountBatch';

interface BatchImportProps {
  batchOpen: boolean;
  setBatchOpen: (open: boolean) => void;
}

export function BatchImportDialog({ batchOpen, setBatchOpen }: BatchImportProps) {
  const refreshState = useAppStore((s) => s.refreshAccounts);
  const [batchText, setBatchText] = useState('');
  const [batchImporting, setBatchImporting] = useState(false);
  const saves = useRequests(batchOpen);
  const batchParsed = useMemo(() => parseAccountBatch(batchText), [batchText]);

  const handleBatchImport = async () => {
    if (batchParsed.valid.length === 0) {
      toast.warning('未识别到可导入的有效账号行');
      return;
    }
    if (batchImporting) return;
    const current = saves.begin();
    setBatchImporting(true);
    const t0 = performance.now();
    try {
      const created = await api.batchSaveAccounts(batchParsed.valid);
      const elapsed = Math.round(performance.now() - t0);
      if (current()) {
        setBatchOpen(false);
        setBatchText('');
      }
      await refreshState();
      toast.success(
        `单事务批量 DPAPI 加密导入 ${
          created?.length ?? batchParsed.valid.length
        } 条账号（耗时 ${elapsed} ms）`
      );
    } catch (e) {
      toast.error(String(e));
    } finally {
      setBatchImporting(false);
    }
  };

  return (
    <Dialog
      open={batchOpen}
      onOpenChange={(open) => {
        setBatchOpen(open);
        if (!open) setBatchText('');
      }}
      width={640}
      title={
        <span className="inline-flex items-center gap-2">
          <Upload className="h-4 w-4 text-accent" />
          <span>批量导入平台账号（单事务 DPAPI 硬件加密）</span>
        </span>
      }
      footer={
        <>
          <Button
            variant="outline"
            onClick={() => {
              setBatchOpen(false);
              setBatchText('');
            }}
          >
            取消
          </Button>
          <Button
            variant="primary"
            data-testid="account-batch-submit-btn"
            loading={batchImporting}
            disabled={batchParsed.valid.length === 0}
            onClick={() => void handleBatchImport()}
          >
            安全导入 ({batchParsed.valid.length} 条)
          </Button>
        </>
      }
    >
      <div data-testid="account-batch-modal" className="flex flex-col gap-3">
        <div className="text-[12px] text-ink-secondary leading-relaxed">
          每行一条，支持英文逗号 (CSV) 或制表符 (TSV) 分隔：
          <code className="ml-1 rounded bg-subtle px-1 py-0.5 font-mono text-[11px]">
            平台,网址,账号,密码,2FA密钥,绑定窗口ID,备注
          </code>
        </div>
        <Textarea
          rows={7}
          data-testid="account-batch-textarea"
          placeholder={
            'Amazon JP,https://sellercentral.amazon.co.jp/,shop01@example.com,Pass#2026,JBSWY3DPEHPK3PXP,1,主力店铺\nTikTok Shop,https://seller.tiktok.com/,ads02@example.com,Pass#2026,,2,美区投放'
          }
          disabled={batchImporting}
          value={batchText}
          onChange={(e) => setBatchText(e.target.value)}
        />
        <div
          data-testid="account-batch-preview"
          className="rounded-[9px] bg-subtle border border-hairline px-3 py-2 flex flex-col gap-1.5"
        >
          <div className="flex items-center justify-between text-[12px]">
            <span className="font-semibold text-ink">
              实时解析预览（密码与 2FA 密钥严格脱敏不回显）
            </span>
            <div className="flex items-center gap-1.5">
              <Badge variant="success" className="tabular-nums">
                有效 {batchParsed.valid.length} 条
              </Badge>
              {batchParsed.invalid.length > 0 && (
                <Badge variant="danger" className="tabular-nums">
                  异常 {batchParsed.invalid.length} 行
                </Badge>
              )}
            </div>
          </div>
          {batchParsed.valid.length > 0 && (
            <div className="max-h-[132px] overflow-y-auto flex flex-col gap-1">
              {batchParsed.valid.slice(0, 6).map((item, idx) => (
                <div
                  key={`${item.platform}-${item.username}-${idx}`}
                  className="flex items-center justify-between gap-2 text-[12px]"
                >
                  <span className="truncate text-ink">
                    <strong>{item.platform}</strong> · {item.username}
                    {item.profileId > 0 ? ` · ${formatProfileCode(item.profileId)}` : ''}
                  </span>
                  <div className="flex items-center gap-1 shrink-0">
                    {item.password && (
                      <Badge variant="success" className="text-[10.5px] py-0">
                        密码 ●●●●
                      </Badge>
                    )}
                    {item.totpSecret && (
                      <Badge variant="accent" className="text-[10.5px] py-0">
                        2FA 已识别
                      </Badge>
                    )}
                  </div>
                </div>
              ))}
              {batchParsed.valid.length > 6 && (
                <div className="text-[11px] text-ink-muted">
                  …其余 {batchParsed.valid.length - 6} 条有效账号将在提交后通过单事务 DPAPI 加密落盘
                </div>
              )}
            </div>
          )}
          {batchParsed.invalid.length > 0 && (
            <div className="text-[11.5px] text-danger">
              {batchParsed.invalid
                .slice(0, 3)
                .map((e) => `第 ${e.lineNo} 行：${e.reason}`)
                .join('；')}
            </div>
          )}
        </div>
      </div>
    </Dialog>
  );
}
