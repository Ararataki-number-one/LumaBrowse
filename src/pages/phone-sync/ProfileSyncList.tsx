import { useMemo, useState } from 'react';
import { ArrowRightLeft, Globe, Search } from 'lucide-react';
import { api } from '../../api/client';
import type { ProfileView } from '../../api/types';
import { Badge, Input, Switch, toast } from '../../components/ui';
import { useAppStore } from '../../store/useAppStore';
import { useSyncUpdaterStore } from '../../store/useSyncUpdaterStore';
import { formatProfileCode } from '../../theme/tokens';

interface ProfileSyncListProps {
  activeProfiles: ProfileView[];
  syncedCount: number;
}

export function ProfileSyncList({ activeProfiles, syncedCount }: ProfileSyncListProps) {
  const refreshState = useAppStore((s) => s.refreshState);
  const refreshSyncStatus = useSyncUpdaterStore((s) => s.refreshSyncStatus);
  const [togglingProfileId, setTogglingProfileId] = useState<number | null>(null);
  const [profileSearch, setProfileSearch] = useState('');

  const filteredProfiles = useMemo(() => {
    const q = profileSearch.trim().toLowerCase();
    if (!q) return activeProfiles;
    return activeProfiles.filter(
      (p) =>
        p.config.name.toLowerCase().includes(q) ||
        formatProfileCode(p.id).toLowerCase().includes(q) ||
        (p.config.group || '').toLowerCase().includes(q) ||
        (p.proxyDisplay || '').toLowerCase().includes(q)
    );
  }, [activeProfiles, profileSearch]);

  const handleToggleProfileSync = async (p: ProfileView, enabled: boolean) => {
    setTogglingProfileId(p.id);
    try {
      await api.syncSetProfileEnabled(p.id, enabled);
      await Promise.all([refreshState(), refreshSyncStatus()]);
      toast.success(
        enabled
          ? `「${p.config.name}」已开启同步至手机「电脑互通」`
          : `「${p.config.name}」已取消手机互通同步`
      );
    } catch (e) {
      toast.error(String(e));
    } finally {
      setTogglingProfileId(null);
    }
  };

  return (
    <section
      data-testid="sync-profiles-card"
      className="rounded-[12px] border border-hairline bg-canvas p-4 flex flex-col gap-3"
    >
      <div className="flex flex-wrap items-center justify-between gap-2">
        <div className="flex items-center gap-2">
          <ArrowRightLeft className="h-4 w-4 text-accent shrink-0" />
          <h2 className="m-0 text-[14px] font-semibold text-ink">
            电脑互通环境同步列表
          </h2>
          <Badge variant={syncedCount > 0 ? 'accent' : 'default'} className="tabular-nums">
            已开启 {syncedCount} / {activeProfiles.length}
          </Badge>
        </div>
        <Input
          size="sm"
          clearable
          leading={<Search className="h-3.5 w-3.5" />}
          placeholder="筛选窗口名称或项目..."
          containerClassName="w-[220px]"
          value={profileSearch}
          onChange={(e) => setProfileSearch(e.target.value)}
        />
      </div>

      <p className="m-0 text-[12px] text-ink-muted">
        勾选需要同步到手机端「电脑互通」栏的浏览器环境；手机端仅拉取 Cookie、账号 2FA、书签与代理隧道，绝不修改电脑端 46 项桌面硬件指纹。
      </p>

      {filteredProfiles.length === 0 ? (
        <div className="rounded-[9px] border border-hairline bg-subtle/50 py-6 text-center text-[12.5px] text-ink-muted">
          暂无匹配的浏览器窗口
        </div>
      ) : (
        <div className="divide-y divide-hairline rounded-[10px] border border-hairline overflow-hidden">
          {filteredProfiles.map((p) => (
            <div
              key={p.id}
              data-testid={`sync-profile-row-${p.id}`}
              className="flex items-center justify-between gap-3 bg-canvas px-3.5 py-2.5 hover:bg-subtle/60 transition-colors"
            >
              <div className="flex items-center gap-2.5 min-w-0 flex-1">
                <Badge className="tabular-nums shrink-0">{formatProfileCode(p.id)}</Badge>
                <div className="min-w-0 flex-1">
                  <div className="flex flex-wrap items-center gap-1.5">
                    <span className="truncate text-[13px] font-medium text-ink">
                      {p.config.name}
                    </span>
                    {p.config.group && (
                      <Badge variant="default" className="text-[10.5px]">
                        {p.config.group}
                      </Badge>
                    )}
                    {p.phoneHandoffPending && (
                      <Badge variant="warning" className="text-[10.5px]">
                        待拉取手机新态
                      </Badge>
                    )}
                  </div>
                  <div className="mt-0.5 flex flex-wrap items-center gap-2 text-[11.5px] text-ink-muted">
                    <span className="inline-flex items-center gap-1 truncate max-w-[340px]">
                      <Globe className="h-3 w-3 shrink-0" />
                      <span className="truncate">{p.proxyDisplay || '本机网络（系统代理）'}</span>
                    </span>
                    <span className="tabular-nums opacity-75">
                      · Rev {p.syncRevision || 1}
                    </span>
                  </div>
                </div>
              </div>
              <div className="flex items-center gap-2 shrink-0">
                <span className="text-[11.5px] text-ink-muted">
                  {p.syncToPhone ? '已同步' : '仅本机'}
                </span>
                <Switch
                  size="sm"
                  aria-label={`同步 ${p.config.name} 到手机`}
                  data-testid={`sync-profile-switch-${p.id}`}
                  checked={Boolean(p.syncToPhone)}
                  disabled={togglingProfileId === p.id}
                  onCheckedChange={(v) => void handleToggleProfileSync(p, v)}
                />
              </div>
            </div>
          ))}
        </div>
      )}
    </section>
  );
}
