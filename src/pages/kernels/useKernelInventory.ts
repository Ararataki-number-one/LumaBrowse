import { useRequests } from '../../runtime/useRequests';
import { observe } from '../../runtime/lifecycle';
import { useCallback, useEffect, useState } from 'react';
import { api } from '../../api/client';
import type { CatalogKernel, KernelMaintenanceReport } from '../../api/types';
import { toast } from '../../components/ui';

export function useKernelInventory() {
  const [catalog, setCatalog] = useState<CatalogKernel[]>([]);
  const [catalogLoading, setCatalogLoading] = useState(false);
  const catalogReads = useRequests();
  const healthReads = useRequests();
  const [healthReport, showHealth] = useState<KernelMaintenanceReport | null>(null);

  const setHealthReport = useCallback((report: KernelMaintenanceReport) => {
    healthReads.invalidate();
    showHealth(report);
  }, [healthReads]);

  const loadCatalog = useCallback(async (force = false) => {
    const current = catalogReads.begin();
    setCatalogLoading(true);
    try {
      const list = await api.fetchKernelCatalog(force);
      if (current()) setCatalog(list || []);
    } catch (e) {
      if (current()) toast.error(`拉取内核目录失败：${String(e)}`);
    } finally {
      if (current()) setCatalogLoading(false);
    }
  }, [catalogReads]);

  const loadHealth = useCallback(async (force = false) => {
    const current = healthReads.begin();
    try {
      const report = await api.inspectKernelsHealth(force);
      if (current()) showHealth(report);
    } catch {
      // Ignore offline/mock transient errors
    }
  }, [healthReads]);

  useEffect(() => {
    void loadCatalog(false);
    void loadHealth(false);
    return observe(api.onKernelMaintenanceUpdated, setHealthReport);
  }, [loadCatalog, loadHealth, setHealthReport]);

  return { catalog, catalogLoading, healthReport, setHealthReport, loadCatalog, loadHealth };
}

export type KernelInventory = ReturnType<typeof useKernelInventory>;
