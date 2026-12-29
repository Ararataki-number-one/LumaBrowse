import { useCallback, useEffect, useState } from 'react';
import { api } from '../../api/client';
import type { CatalogKernel, KernelMaintenanceReport } from '../../api/types';
import { toast } from '../../components/ui';

export function useKernelInventory() {
  const [catalog, setCatalog] = useState<CatalogKernel[]>([]);
  const [catalogLoading, setCatalogLoading] = useState(false);
  const [healthReport, setHealthReport] = useState<KernelMaintenanceReport | null>(null);

  const loadCatalog = useCallback(async (force = false) => {
    setCatalogLoading(true);
    try {
      const list = await api.fetchKernelCatalog(force);
      setCatalog(list || []);
    } catch (e) {
      toast.error(`拉取内核目录失败：${String(e)}`);
    } finally {
      setCatalogLoading(false);
    }
  }, []);

  const loadHealth = useCallback(async (force = false) => {
    try {
      const report = await api.inspectKernelsHealth(force);
      setHealthReport(report);
    } catch {
      // Ignore offline/mock transient errors
    }
  }, []);

  useEffect(() => {
    void loadCatalog(false);
    void loadHealth(false);
    let disposed = false;
    let unlisten: (() => void) | undefined;
    void api
      .onKernelMaintenanceUpdated((report) => {
        if (!disposed) setHealthReport(report);
      })
      .then((fn) => {
        if (disposed) fn();
        else unlisten = fn;
      })
      .catch(() => {
        // Manual checks still work when the event bridge is unavailable.
      });
    return () => {
      disposed = true;
      unlisten?.();
    };
  }, [loadCatalog, loadHealth]);

  return { catalog, catalogLoading, healthReport, setHealthReport, loadCatalog, loadHealth };
}

export type KernelInventory = ReturnType<typeof useKernelInventory>;
