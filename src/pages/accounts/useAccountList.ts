import { useDeferredValue, useMemo, useState } from 'react';
import type { PlatformAccountView, ProfileView } from '../../api/types';
import { formatProfileCode } from '../../theme/tokens';

export type AccountList = ReturnType<typeof useAccountList>;

export interface AccountListProps {
  list: AccountList;
  openModal: (account?: PlatformAccountView) => void;
  setBatchOpen: (open: boolean) => void;
}

export function useAccountList(accounts: PlatformAccountView[], profiles: ProfileView[]) {
  const [search, setSearch] = useState('');
  const [profileFilter, setProfileFilter] = useState<number | undefined>(undefined);
  const [currentPage, setCurrentPage] = useState(1);
  const [pageSize, setPageSize] = useState(20);

  const profileByIdMap = useMemo(() => {
    const m = new Map<number, (typeof profiles)[number]>();
    for (const p of profiles) m.set(p.id, p);
    return m;
  }, [profiles]);

  const boundProfileFilterOptions = useMemo(() => {
    const seen = new Set<number>();
    const opts: Array<{ value: string; label: string }> = [];
    for (const a of accounts) {
      if (a.profileId > 0 && !seen.has(a.profileId)) {
        seen.add(a.profileId);
        const p = profileByIdMap.get(a.profileId);
        opts.push({
          value: String(a.profileId),
          label: p ? `${formatProfileCode(p.id)} · ${p.config.name}` : formatProfileCode(a.profileId),
        });
      }
    }
    return opts;
  }, [accounts, profileByIdMap]);

  const deferredSearch = useDeferredValue(search);
  const filtered = useMemo(() => {
    const q = deferredSearch.trim().toLowerCase();
    return accounts.filter((a) => {
      if (profileFilter !== undefined && a.profileId !== profileFilter) return false;
      if (q) {
        return [a.platform, a.username, a.url, a.note].join(' ').toLowerCase().includes(q);
      }
      return true;
    });
  }, [accounts, deferredSearch, profileFilter]);

  const maxPage = Math.max(1, Math.ceil(filtered.length / pageSize));
  const safePage = Math.min(currentPage, maxPage);
  const pagedAccounts = useMemo(
    () => filtered.slice((safePage - 1) * pageSize, safePage * pageSize),
    [filtered, pageSize, safePage]
  );

  return {
    accounts,
    search,
    setSearch,
    profileFilter,
    setProfileFilter,
    pageSize,
    setPageSize,
    setCurrentPage,
    boundProfileFilterOptions,
    profileByIdMap,
    filtered,
    maxPage,
    safePage,
    pagedAccounts,
  };
}
