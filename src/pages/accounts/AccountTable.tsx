import { guardAction } from '../../runtime/actions';
import { Copy, Edit3, ExternalLink, KeyRound, Plus, Search, Trash2, Upload } from 'lucide-react';
import { api } from '../../api/client';
import type { PlatformAccountView } from '../../api/types';
import { LumaEmptyState } from '../../components/LumaEmptyState';
import { Badge, Button, toast } from '../../components/ui';
import { cn } from '../../lib/cn';
import { useTotp } from '../../runtime/totp';
import { useAppStore } from '../../store/useAppStore';
import { formatProfileCode } from '../../theme/tokens';
import { AccountPagination } from './AccountPagination';
import type { AccountListProps } from './useAccountList';

interface AccountTableProps extends AccountListProps {
  setDeleteTarget: (account: PlatformAccountView) => void;
}

export function AccountTable({ list, openModal, setBatchOpen, setDeleteTarget }: AccountTableProps) {
  const { accounts, pagedAccounts, profileByIdMap, setSearch, setProfileFilter } = list;
  const setInspectorProfileId = useAppStore((s) => s.setInspectorProfileId);
  const totpMap = useTotp(accounts);

  return (
    <div className="flex flex-1 min-h-0 flex-col overflow-hidden rounded-[10px] border border-hairline bg-canvas">
      <div className="flex-1 min-h-0 overflow-auto">
        <table
          data-testid="accounts-table"
          className="w-full min-w-[920px] border-collapse text-left"
        >
          <thead className="sticky top-0 z-[5] bg-subtle border-b border-hairline text-[11.5px] font-semibold text-ink-secondary">
            <tr>
              <th className="py-2 px-3 w-[186px]">平台与登录网址</th>
              <th className="py-2 px-3 w-[232px]">账号 / 邮箱</th>
              <th className="py-2 px-3 w-[166px]">绑定浏览器窗口</th>
              <th className="py-2 px-3 w-[220px]">实时 2FA 动态验证码 (RFC 6238)</th>
              <th className="py-2 px-3 w-[220px]">操作</th>
            </tr>
          </thead>
          <tbody className="divide-y divide-hairline text-[12.5px]">
            {pagedAccounts.length === 0 ? (
              <tr>
                <td colSpan={5} className="p-0">
                  {accounts.length === 0 ? (
                    <LumaEmptyState
                      testId="accounts-empty-state"
                      compact
                      icon={<KeyRound className="h-5 w-5" />}
                      title="平台账号凭据库为空"
                      description="安全托管各业务平台账密与 RFC 6238 TOTP 动态 2FA，全部凭据仅由本机 DPAPI 硬件加密。"
                      ctaLabel="新增平台账号"
                      ctaIcon={<Plus className="h-3.5 w-3.5" />}
                      ctaTestId="accounts-empty-add-btn"
                      onCta={() => openModal()}
                      secondaryLabel="批量导入账号"
                      secondaryIcon={<Upload className="h-3.5 w-3.5" />}
                      onSecondary={() => setBatchOpen(true)}
                    />
                  ) : (
                    <LumaEmptyState
                      testId="accounts-empty-filtered"
                      compact
                      icon={<Search className="h-5 w-5" />}
                      title="没有匹配的平台账号"
                      description="请清空搜索关键词或窗口筛选条件查看全部加密凭据。"
                      ctaLabel="清空筛选条件"
                      onCta={() => {
                        setSearch('');
                        setProfileFilter(undefined);
                      }}
                    />
                  )}
                </td>
              </tr>
            ) : (
              pagedAccounts.map((a) => {
                const prof = profileByIdMap.get(a.profileId);
                const totp = a.hasTotp ? totpMap[a.id] : undefined;
                return (
                  <tr
                    key={a.id}
                    data-row-key={a.id}
                    data-account-row={a.id}
                    className="hover:bg-subtle/70 transition-colors duration-75"
                  >
                    <td className="py-2 px-3 align-middle">
                      <div className="font-semibold text-ink truncate max-w-[185px]">
                        {a.platform}
                      </div>
                      <div className="text-[11px] text-ink-muted truncate max-w-[185px]">
                        {a.url || '未填登录地址'}
                      </div>
                    </td>
                    <td className="py-2 px-3 align-middle">
                      <span
                        title={a.username}
                        className="luma-selectable text-ink truncate block max-w-[222px]"
                      >
                        {a.username}
                      </span>
                    </td>
                    <td className="py-2 px-3 align-middle">
                      {prof ? (
                        <button
                          type="button"
                          onClick={() => setInspectorProfileId(prof.id)}
                          className="inline-flex max-w-[152px] items-center rounded-[6px] bg-accent-soft border border-accent/25 px-1.5 py-0.5 text-[11px] font-medium text-accent truncate cursor-pointer hover:brightness-95"
                        >
                          {formatProfileCode(prof.id)} · {prof.config.name}
                        </button>
                      ) : (
                        <Badge>未绑定窗口</Badge>
                      )}
                    </td>
                    <td className="py-2 px-3 align-middle">
                      {!a.hasTotp ? (
                        <span className="text-[12px] text-ink-muted">未配置 2FA</span>
                      ) : (
                        <div className="flex items-center gap-2.5">
                          <span
                            className="tabular-nums font-mono text-[15.5px] font-bold tracking-[0.06em] text-accent"
                            data-testid={`totp-code-${a.id}`}
                          >
                            {totp ? `${totp.code.slice(0, 3)} ${totp.code.slice(3)}` : '--- ---'}
                          </span>
                          {totp && (
                            <div className="w-[58px]">
                              <div className="h-1.5 overflow-hidden rounded-full bg-subtle">
                                <div
                                  style={{
                                    width: `${Math.round(
                                      (totp.remaining / Math.max(1, totp.period)) * 100
                                    )}%`,
                                  }}
                                  className={cn(
                                    'h-full rounded-full transition-[width] duration-700 ease-linear',
                                    totp.remaining <= 6
                                      ? 'bg-danger'
                                      : totp.remaining <= 10
                                        ? 'bg-warning'
                                        : 'bg-accent'
                                  )}
                                />
                              </div>
                              <div
                                className={cn(
                                  'tabular-nums text-[11px] font-medium text-center mt-0.5',
                                  totp.remaining <= 6
                                    ? 'text-danger font-semibold'
                                    : totp.remaining <= 10
                                      ? 'text-warning font-semibold'
                                      : 'text-ink-secondary'
                                )}
                              >
                                {totp.remaining}s
                              </div>
                            </div>
                          )}
                        </div>
                      )}
                    </td>
                    <td className="py-2 px-3 align-middle">
                      <div className="inline-flex items-center gap-1">
                        {a.hasPassword && (
                          <Button
                            size="xs"
                            variant="outline"
                            onClick={guardAction(async () => {
                              await api.copyAccountPassword(a.id);
                              toast.success('密码已通过 Windows DPAPI 安全通道复制到剪贴板');
                            })}
                          >
                            <Copy className="h-3 w-3" />
                            <span>密码</span>
                          </Button>
                        )}
                        {a.hasTotp && (
                          <Button
                            size="xs"
                            variant="outline"
                            className="border-accent/35 text-accent hover:bg-accent-soft"
                            onClick={guardAction(async () => {
                              await api.copyAccountTotp(a.id);
                              toast.success('已复制 2FA 验证码');
                            })}
                          >
                            复制 2FA
                          </Button>
                        )}
                        {a.profileId > 0 && (
                          <Button
                            size="xs"
                            variant="outline"
                            onClick={async () => {
                              try {
                                await api.openAccountInProfile(a.id);
                                toast.success('已在关联窗口中打开登录页');
                              } catch (e) {
                                toast.error(String(e));
                              }
                            }}
                          >
                            <ExternalLink className="h-3 w-3" />
                            <span>打开</span>
                          </Button>
                        )}
                        <Button
                          size="icon-xs"
                          variant="ghost"
                          aria-label={`编辑账号 ${a.platform} ${a.username}`}
                          onClick={() => openModal(a)}
                        >
                          <Edit3 className="h-3.5 w-3.5" />
                        </Button>
                        <Button
                          size="icon-xs"
                          variant="ghost"
                          className="text-ink-muted hover:bg-danger-soft hover:text-danger focus-visible:text-danger"
                          aria-label={`删除账号 ${a.platform} ${a.username}`}
                          onClick={() => setDeleteTarget(a)}
                        >
                          <Trash2 className="h-3.5 w-3.5" />
                        </Button>
                      </div>
                    </td>
                  </tr>
                );
              })
            )}
          </tbody>
        </table>
      </div>
      <AccountPagination list={list} />
    </div>
  );
}
