import { useRequests } from '../../runtime/useRequests';
import { delayedPreview } from '../../components/delayedPreview';
import { useEffect, useMemo, useState } from 'react';
import { api } from '../../api/client';
import type { ParsedProxyPreview } from '../../api/types';
import { Badge, Button, Dialog, Input, Textarea, Tooltip, toast } from '../../components/ui';
import type { ProxyModel } from './useProxyModel';

export function BatchImport({ model }: { model: ProxyModel }) {
  const {
    refreshState,
    batchOpen,
    setBatchOpen,
    routes,
  } = model;
  const [batchRaw, setBatchRaw] = useState('');
  const [batchGroup, setBatchGroup] = useState('');
  const [parsedPreview, setParsedPreview] = useState<ParsedProxyPreview[]>([]);
  const [batchBusy, setBatchBusy] = useState(false);
  const saves = useRequests(batchOpen);

  useEffect(() => {
    setParsedPreview([]);
    if (!batchOpen) {
      setBatchRaw('');
      return;
    }
    if (!batchRaw.trim()) return;
    return delayedPreview(180, () => api.smartParseProxies(batchRaw),
      (rows) => setParsedPreview(rows ?? []), () => setParsedPreview([]));
  }, [batchOpen, batchRaw]);

  const parsedStats = useMemo(() => {
    const existingDisplays = new Set(routes.map((r) => r.addressDisplay));
    const seen = new Set<string>();
    let valid = 0;
    let duplicate = 0;
    let invalid = 0;
    const annotated = parsedPreview.map((item) => {
      if (!item.valid) {
        invalid += 1;
        return { ...item, duplicate: false };
      }
      const isDup = existingDisplays.has(item.display) || seen.has(item.display);
      seen.add(item.display);
      if (isDup) {
        duplicate += 1;
        return { ...item, duplicate: true };
      }
      valid += 1;
      return { ...item, duplicate: false };
    });
    return { valid, duplicate, invalid, annotated };
  }, [parsedPreview, routes]);

  const handleBatchImport = async () => {
    if (!batchRaw.trim()) {
      toast.warning('请粘贴至少一条代理记录');
      return;
    }
    if (batchBusy) return;
    const current = saves.begin();
    setBatchBusy(true);
    try {
      const count = await api.batchImportRoutes(batchRaw, batchGroup.trim());
      if (current()) {
        setBatchOpen(false);
        setBatchRaw('');
        setBatchGroup('');
        setParsedPreview([]);
      }
      await refreshState();
      toast.success(`已成功导入 ${count} 条代理 IP（凭据自动 DPAPI 加密）`);
    } catch (e) {
      toast.error(String(e));
    } finally {
      setBatchBusy(false);
    }
  };

  return (
    <Dialog
      open={batchOpen}
      onOpenChange={setBatchOpen}
      width={640}
      title="智能多格式批量导入代理 IP"
      footer={
        <>
          <Button variant="outline" onClick={() => setBatchOpen(false)}>
            取消
          </Button>
          <Button
            variant="primary"
            loading={batchBusy}
            onClick={() => void handleBatchImport()}
          >
            导入有效代理 ({parsedStats.valid})
          </Button>
        </>
      }
    >
      <div className="flex flex-col gap-3">
        <div className="flex flex-col gap-1.5">
          <label className="text-[12px] font-medium text-ink">统一导入分组（可选）</label>
          <Input
            placeholder="例如：北美住宅组"
            disabled={batchBusy}
            value={batchGroup}
            onChange={(e) => setBatchGroup(e.target.value)}
          />
        </div>
        <div className="flex flex-col gap-1.5">
          <label className="text-[12px] font-medium text-ink">批量代理清单（每行一条）</label>
          <Textarea
            rows={6}
            data-testid="proxy-batch-textarea"
            placeholder={`每行一条，自动识别以下常见格式：\nsocks5://user:pass@1.2.3.4:1080\nhttp://user:pass@host:8080\n1.2.3.4:1080:user:pass\nuser:pass@1.2.3.4:1080\n1.2.3.4:8080`}
            disabled={batchBusy}
            value={batchRaw}
            onChange={(e) => setBatchRaw(e.target.value)}
          />
        </div>
        {parsedPreview.length > 0 && (
          <div className="max-h-[205px] overflow-y-auto rounded-[10px] bg-subtle/60 p-3 flex flex-col gap-1">
            <div className="flex flex-wrap items-center justify-between gap-2 pb-1">
              <span className="text-[12px] font-semibold text-ink">实时解析预览</span>
              <div className="flex items-center gap-1">
                <Badge variant="success">有效 {parsedStats.valid}</Badge>
                {parsedStats.duplicate > 0 && (
                  <Badge variant="warning">重复 {parsedStats.duplicate}</Badge>
                )}
                {parsedStats.invalid > 0 && (
                  <Badge variant="danger">无效 {parsedStats.invalid}</Badge>
                )}
              </div>
            </div>
            {parsedStats.annotated.map((item, idx) => (
              <div
                key={idx}
                className="flex items-center justify-between gap-2 border-t border-hairline py-1 text-[12px]"
              >
                <span className="tabular-nums truncate text-ink-secondary">
                  {item.valid ? item.display : `第 ${idx + 1} 条（已隐藏原文）`}
                </span>
                {item.valid ? (
                  item.duplicate ? (
                    <Badge variant="warning">已存在/重复</Badge>
                  ) : (
                    <Badge variant="success">
                      {item.scheme.toUpperCase()} {item.hasAuth ? '· 认证' : ''}
                    </Badge>
                  )
                ) : (
                  <Tooltip content="请检查是否为 host:port、host:port:user:pass 或 protocol://user:pass@host:port">
                    <Badge variant="danger">{item.error || '格式无效'}</Badge>
                  </Tooltip>
                )}
              </div>
            ))}
          </div>
        )}
      </div>
    </Dialog>
  );
}
