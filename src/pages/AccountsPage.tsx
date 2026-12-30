import { guardAction } from '../runtime/actions';
import React, { useMemo, useRef, useState } from 'react';
import { ShieldCheck } from 'lucide-react';
import type { PlatformAccountView } from '../api/types';
import { Badge, Button, Dialog, toast } from '../components/ui';
import { useFields } from '../store/bootstrap/selectors';
import { useAppStore } from '../store/useAppStore';
import { AccountEditorModal, type AccountEditorHandle } from './accounts/AccountEditorModal';
import { AccountTable } from './accounts/AccountTable';
import { AccountToolbar } from './accounts/AccountToolbar';
import { BatchImportDialog } from './accounts/BatchImportDialog';
import { useAccountList } from './accounts/useAccountList';

export const AccountsPage: React.FC = () => {
  const bootstrap = useFields('accounts', 'profiles', 'dpapi');
  const optimisticDeleteAccount = useAppStore((s) => s.optimisticDeleteAccount);
  const [deleteTarget, setDeleteTarget] = useState<PlatformAccountView | null>(null);
  const [batchOpen, setBatchOpen] = useState(false);
  const editor = useRef<AccountEditorHandle>(null);
  const openModal = (account?: PlatformAccountView) => editor.current?.open(account);

  const accounts = bootstrap?.accounts ?? [];
  const profiles = useMemo(
    () => (bootstrap?.profiles ?? []).filter((p) => p.trashed === 0),
    [bootstrap?.profiles]
  );
  const list = useAccountList(accounts, profiles);

  return (
    <div className="flex flex-1 min-h-0 flex-col gap-2.5 px-4 pt-3 pb-3 overflow-hidden">
      {/* DPAPI Security Banner */}
      <div className="flex flex-wrap items-center justify-between gap-2 rounded-[10px] border border-hairline bg-subtle/60 px-3.5 py-2 shrink-0">
        <div className="flex items-center gap-2 text-[12.5px] text-ink-secondary">
          <ShieldCheck className="h-4 w-4 text-success shrink-0" />
          <span>
            所有平台账号密码与 TOTP 2FA 密钥均由 Windows DPAPI 硬件级加密存储，明文永不进入前端
            DOM、日志或导出文件。
          </span>
        </div>
        <Badge variant="success" className="tabular-nums shrink-0">
          已保护 {bootstrap?.dpapi.encryptedAccounts ?? accounts.length} 组凭据
        </Badge>
      </div>

      <AccountToolbar list={list} openModal={openModal} setBatchOpen={setBatchOpen} />
      <AccountTable
        list={list}
        openModal={openModal}
        setBatchOpen={setBatchOpen}
        setDeleteTarget={setDeleteTarget}
      />
      <AccountEditorModal ref={editor} profiles={profiles} />
      <BatchImportDialog batchOpen={batchOpen} setBatchOpen={setBatchOpen} />

      {/* Delete Confirm Dialog */}
      <Dialog
        open={Boolean(deleteTarget)}
        onOpenChange={(open) => {
          if (!open) setDeleteTarget(null);
        }}
        width={420}
        title={`删除账号「${deleteTarget?.platform || ''} · ${deleteTarget?.username || ''}」？`}
        footer={
          <>
            <Button variant="outline" onClick={() => setDeleteTarget(null)}>
              取消
            </Button>
            <Button
              variant="danger"
              data-testid="account-delete-confirm-btn"
              onClick={guardAction(async () => {
                if (!deleteTarget) return;
                const id = deleteTarget.id;
                setDeleteTarget(null);
                await optimisticDeleteAccount(id);
                toast.success('已删除平台账号');
              })}
            >
              确认删除
            </Button>
          </>
        }
      >
        <div className="text-[12.5px] text-ink-secondary">
          将永久移除该条 DPAPI 加密凭据与 2FA 密钥，操作不可撤销。
        </div>
      </Dialog>
    </div>
  );
};
