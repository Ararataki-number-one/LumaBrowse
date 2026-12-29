import { Plus, Search, Upload } from 'lucide-react';
import { Button, Input, Select } from '../../components/ui';
import type { AccountListProps } from './useAccountList';

export function AccountToolbar({ list, openModal, setBatchOpen }: AccountListProps) {
  const {
    boundProfileFilterOptions,
    search,
    setSearch,
    profileFilter,
    setProfileFilter,
    setCurrentPage,
  } = list;

  return (
    <div className="flex flex-wrap items-center gap-1.5 shrink-0">
      <Button size="sm" variant="primary" data-testid="account-add-btn" onClick={() => openModal()}>
        <Plus className="h-3.5 w-3.5" />
        <span>新增平台账号</span>
      </Button>
      <Button
        size="sm"
        variant="outline"
        data-testid="account-batch-import-btn"
        onClick={() => setBatchOpen(true)}
      >
        <Upload className="h-3.5 w-3.5" />
        <span>批量导入账号</span>
      </Button>
      <Input
        size="sm"
        clearable
        leading={<Search className="h-3.5 w-3.5" />}
        placeholder="搜索平台、账号或备注"
        containerClassName="w-[220px]"
        value={search}
        onChange={(e) => {
          setSearch(e.target.value);
          setCurrentPage(1);
        }}
      />
      <Select
        size="sm"
        allowClear
        placeholder="按绑定窗口筛选"
        aria-label="按绑定窗口筛选"
        className="w-[190px]"
        value={profileFilter !== undefined ? String(profileFilter) : null}
        onValueChange={(v) => {
          setProfileFilter(v ? Number(v) : undefined);
          setCurrentPage(1);
        }}
        options={boundProfileFilterOptions}
      />
    </div>
  );
}
