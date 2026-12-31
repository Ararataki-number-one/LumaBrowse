import { reportError } from '../../runtime/actions';
import { useRequests } from '../../runtime/useRequests';
import { useCallback, useMemo } from 'react';
import { api, isTauriRuntime } from '../../api/client';
import type { LaunchMode, LayoutMode, ProfileView } from '../../api/types';
import { useAppStore } from '../../store/useAppStore';
import { useBatchTaskStore } from '../../store/useBatchTaskStore';
import { useSyncUpdaterStore } from '../../store/useSyncUpdaterStore';
import { formatProfileCode } from '../../theme/tokens';

import { toast } from '../../components/ui';

import { formatFreedBytes } from './search';
import { useWindowFilters } from './useWindowFilters';
import { useWindowState } from './useWindowState';

// Resolve live status at click time so a single lifecycle event doesn't replace
// every row's callbacks (also handles async handoffs that finish after a close).
function currentSession(id: number) {
  return useAppStore.getState().bootstrap?.running.find((session) => session.profileId === id);
}

export function useWindowActions(
  {
    selectedProfileIds,
    setSelectedProfileIds,
    setInspectorProfileId,
    setPage,
    refreshState,
    refreshProfiles,
    optimisticInlineUpdate,
    optimisticReorderProfiles,
    optimisticTrashProfiles,
    optimisticRestoreProfiles,
    setColorPopoverId,
    setDraggingProfileId,
    setDragOverProfileId,
    setEditingNameId,
    editingNameVal,
    setEditingNoteId,
    editingNoteVal,
    newTagInput,
    setNewTagInput,
    quickProxyId,
    setQuickProxyId,
    quickProxyRouteId,
    quickProxyCustom,
    setQuickProxyCustom,
    quickProxySyncGeo,
    setQuickProxyBusy,
    setCtxMenu,
    setCtxActiveIdx,
    setProxyModalIds,
    setSelectedRouteIds,
    setEmptyTrashOpen,
    setEmptyTrashBusy,
    deleteConfirm,
    setDeleteConfirm,
    setDeleteConfirmBusy,
  }: ReturnType<typeof useWindowState>,
  { profiles, lookupRoute, runningMap }: ReturnType<typeof useWindowFilters>
) {
  const handleOpenOrFocus = useCallback(
    async (p: ProfileView) => {
      try {
        const sess = currentSession(p.id);
        if (sess) {
          if (sess.launchMode === 'headless' || sess.launchMode === 'stealth') {
            if (sess.cdpPort) {
              useAppStore.getState().setObserverProfileId(p.id);
            } else {
              await api.switchProfileMode(p.id, 'visible');
              toast.success(`已将窗口「${p.config.name}」切换为可见桌面窗口`);
            }
          } else {
            await api.focusProfile(p.id);
            toast.success(`已前置定位窗口「${p.config.name}」`);
          }
        } else {
          await api.openProfile(p.id);
          toast.success(`正在启动独立内核窗口「${p.config.name}」`);
        }
      } catch (e) {
        reportError(e);
      }
    },
    []
  );

  const handleOpenWithMode = useCallback(async (p: ProfileView, mode: LaunchMode) => {
    try {
      await api.openProfile(p.id, mode);
      const label =
        mode === 'headless' ? 'AI 无头后台' : mode === 'stealth' ? '隐形后台' : '可见窗口';
      toast.success(`已以「${label}」启动「${p.config.name}」`);
    } catch (e) {
      reportError(e);
    }
  }, []);

  const handleSwitchMode = useCallback(async (p: ProfileView, mode: LaunchMode) => {
    try {
      await api.switchProfileMode(p.id, mode);
      const label =
        mode === 'visible' ? '可见桌面窗口' : mode === 'headless' ? 'AI 无头后台' : '隐形后台';
      toast.success(`已将「${p.config.name}」切换为${label}`);
    } catch (e) {
      reportError(e);
    }
  }, []);

  const handleObserveAi = useCallback((p: ProfileView) => {
    useAppStore.getState().setObserverProfileId(p.id);
  }, []);

  const handleCloseProfile = useCallback(async (p: ProfileView) => {
    try {
      await api.closeProfile(p.id);
      toast.success(`已关闭 ${p.config.name}`);
    } catch (e) {
      reportError(e);
    }
  }, []);

  const handleRestoreSingleProfile = useCallback(
    async (p: ProfileView) => {
      try {
        await optimisticRestoreProfiles([p.id]);
        toast.success(`已恢复窗口「${p.config.name}」`);
      } catch (e) {
        reportError(e);
      }
    },
    [optimisticRestoreProfiles]
  );

  const handleInspectTab = useCallback(
    (profileId: number, tab: string) => {
      setInspectorProfileId(profileId, tab);
    },
    [setInspectorProfileId]
  );

  const handleSaveInlineName = async (p: ProfileView) => {
    const trimmed = editingNameVal.trim();
    setEditingNameId(null);
    if (trimmed === p.config.name) return;
    try {
      await optimisticInlineUpdate({ id: p.id, name: trimmed });
      toast.success('已更新窗口名称');
    } catch (e) {
      reportError(e);
    }
  };

  const handleSaveInlineNote = async (p: ProfileView) => {
    const trimmed = editingNoteVal.trim();
    setEditingNoteId(null);
    if (trimmed === p.config.note) return;
    try {
      await optimisticInlineUpdate({ id: p.id, note: trimmed });
      toast.success('已更新备注');
    } catch (e) {
      reportError(e);
    }
  };

  const handleToggleProfileTag = async (p: ProfileView, tag: string) => {
    const exists = p.config.tags.includes(tag);
    const nextTags = exists ? p.config.tags.filter((t) => t !== tag) : [...p.config.tags, tag];
    try {
      await optimisticInlineUpdate({ id: p.id, tags: nextTags });
    } catch (e) {
      reportError(e);
    }
  };

  const handleCreateInlineTag = async (p: ProfileView) => {
    const t = newTagInput.trim();
    if (!t) return;
    if (p.config.tags.includes(t)) {
      setNewTagInput('');
      return;
    }
    try {
      setNewTagInput('');
      await optimisticInlineUpdate({ id: p.id, tags: [...p.config.tags, t] });
      toast.success(`已添加标签「${t}」`);
    } catch (e) {
      reportError(e);
    }
  };

  const handleToggleFavorite = useCallback(
    async (p: ProfileView) => {
      try {
        await optimisticInlineUpdate({ id: p.id, favorite: !p.favorite });
      } catch (e) {
        reportError(e);
      }
    },
    [optimisticInlineUpdate]
  );

  const handleToggleRowSelect = useCallback((id: number, checked: boolean) => {
    const cur = useAppStore.getState().selectedProfileIds;
    if (checked) {
      if (!cur.includes(id)) useAppStore.getState().setSelectedProfileIds([...cur, id]);
    } else {
      useAppStore.getState().setSelectedProfileIds(cur.filter((x) => x !== id));
    }
  }, []);

  const handleOpenProxyModalForProfile = useCallback(
    (p: ProfileView) => {
      const matched = lookupRoute(p);
      setProxyModalIds([p.id]);
      setSelectedRouteIds(matched ? [matched.id] : []);
    },
    [lookupRoute]
  );

  const handleOpenContextMenuAt = useCallback(
    (p: ProfileView, clientX: number, clientY: number) => {
      const menuW = 224;
      const menuH = p.trashed > 0 ? 96 : currentSession(p.id) ? 540 : 480;
      const x = Math.max(12, Math.min(clientX, window.innerWidth - menuW - 12));
      const y = Math.max(12, Math.min(clientY, window.innerHeight - menuH - 12));
      setCtxActiveIdx(0);
      setCtxMenu({ profile: p, x, y });
    },
    []
  );

  const handleCopySanitized = useCallback(async (text: string, okMsg: string) => {
    try {
      if (isTauriRuntime()) {
        await api.copyToClipboard(text);
      } else if (navigator.clipboard) {
        await navigator.clipboard.writeText(text);
      }
      toast.success(okMsg);
    } catch (e) {
      reportError(e);
    }
  }, []);

  const handleSetProfileColor = useCallback(
    async (p: ProfileView, colorId: number) => {
      try {
        setColorPopoverId(null);
        await optimisticInlineUpdate({ id: p.id, color: colorId });
      } catch (e) {
        reportError(e);
      }
    },
    [optimisticInlineUpdate]
  );

  const handleReorderDrop = useCallback(
    async (sourceId: number, targetId: number) => {
      setDraggingProfileId(null);
      setDragOverProfileId(null);
      if (sourceId === targetId) return;
      const allIds = profiles.map((p) => p.id);
      const fromIdx = allIds.indexOf(sourceId);
      const toIdx = allIds.indexOf(targetId);
      if (fromIdx < 0 || toIdx < 0) return;
      const next = [...allIds];
      const [moved] = next.splice(fromIdx, 1);
      next.splice(toIdx, 0, moved);
      try {
        await optimisticReorderProfiles(next);
        toast.success('已保存窗口自定义排序');
      } catch (e) {
        reportError(e);
      }
    },
    [optimisticReorderProfiles, profiles]
  );

  const proxyEdits = useRequests(quickProxyId, quickProxyRouteId, quickProxyCustom);
  const handleQuickProxyApply = async (p: ProfileView, directMode = false) => {
    const isRunning = runningMap.has(p.id);
    const current = proxyEdits.begin();
    setQuickProxyBusy(true);
    try {
      if (isRunning) {
        if (directMode) {
          await api.hotSwapProxy(p.id, '', false);
          toast.success(`窗口「${p.config.name}」已零重启切换为直连网络`);
        } else if (quickProxyRouteId) {
          await api.hotSwapProxy(p.id, quickProxyRouteId, true);
          toast.success(`窗口「${p.config.name}」已零重启热切代理线路`);
        } else if (quickProxyCustom.trim()) {
          await api.hotSwapProxy(p.id, quickProxyCustom.trim(), false);
          toast.success(`窗口「${p.config.name}」已零重启热切自定义代理`);
        } else {
          toast.warning('请选择线路或粘贴临时代理地址');
          return;
        }
      } else {
        if (directMode) {
          await api.saveProfile(p.id, { ...p.config, proxy: '' }, 1);
          toast.success('已切换为直连网络');
        } else if (quickProxyRouteId) {
          await api.assignProxiesToProfiles([p.id], [quickProxyRouteId], false, quickProxySyncGeo);
          toast.success('已绑定所选代理线路');
        } else if (quickProxyCustom.trim()) {
          await api.saveProfile(p.id, { ...p.config, proxy: quickProxyCustom.trim() }, 1);
          toast.success('已更新代理地址');
        } else {
          toast.warning('请选择线路或粘贴临时代理地址');
          return;
        }
      }
      if (current()) {
        setQuickProxyId(null);
        setQuickProxyCustom('');
      }
      await refreshState();
    } catch (e) {
      reportError(e);
    } finally {
      setQuickProxyBusy(false);
    }
  };

  const handleTogglePhoneSync = useCallback(
    async (p: ProfileView) => {
      const next = !p.syncToPhone;
      try {
        await api.syncSetProfileEnabled(p.id, next);
        await Promise.all([refreshProfiles(), useSyncUpdaterStore.getState().refreshSyncStatus()]);
        toast.success(
          next
            ? `已开启「${p.config.name}」同步到手机「电脑互通」`
            : `已取消「${p.config.name}」的手机同步`
        );
      } catch (e) {
        reportError(e);
      }
    },
    [refreshState]
  );

  const handleHandoffToPhone = useCallback(
    async (p: ProfileView) => {
      const peer = useSyncUpdaterStore.getState().syncStatus?.trustedPeers[0];
      if (!peer) {
        setPage('phone-sync');
        toast.info('请先在「手机互联」扫码配对手机端 PocketChat 后再执行接力');
        return;
      }
      try {
        await api.syncPushProfileToPeer(p.id, peer.nodeId, true);
        await Promise.all([refreshProfiles(), useSyncUpdaterStore.getState().refreshSyncStatus()]);
        toast.success(`已将「${p.config.name}」安全接力推送至手机「${peer.name}」`);
      } catch (e) {
        toast.error(`接力到手机失败：${String(e)}`);
      }
    },
    [refreshState, setPage]
  );

  const handlePullFromPhoneAndOpen = useCallback(
    async (p: ProfileView) => {
      const peer = useSyncUpdaterStore.getState().syncStatus?.trustedPeers[0];
      if (peer) {
        try {
          await api.syncPullProfileFromPeer(p.id, peer.nodeId);
          await Promise.all([refreshProfiles(), useSyncUpdaterStore.getState().refreshSyncStatus()]);
          toast.success(`已从手机拉取「${p.config.name}」最新 Cookie 与标签`);
        } catch (e) {
          toast.error(`从手机拉取失败：${String(e)}`);
          return;
        }
      } else {
        await api.syncDismissHandoffNotice(p.id).catch(() => {});
        await refreshState();
        toast.warning('当前无已配对在线手机，已清除提醒并准备打开本机环境');
      }
      await handleOpenOrFocus(p);
    },
    [handleOpenOrFocus, refreshState]
  );

  const handleDismissHandoff = useCallback(
    async (p: ProfileView) => {
      try {
        await api.syncDismissHandoffNotice(p.id);
        await Promise.all([refreshProfiles(), useSyncUpdaterStore.getState().refreshSyncStatus()]);
        toast.info(`已忽略「${p.config.name}」的手机接力提醒`);
      } catch (e) {
        reportError(e);
      }
    },
    [refreshState]
  );

  const handoffPendingProfiles = useMemo(
    () => profiles.filter((p) => !p.archived && p.trashed === 0 && p.phoneHandoffPending),
    [profiles]
  );

  const handleExportProfileBackup = useCallback(async (p: ProfileView) => {
    if (!isTauriRuntime()) {
      toast.info('桌面运行态下将导出 DPAPI 加密单窗口备份文件');
      return;
    }
    try {
      const { save } = await import('@tauri-apps/plugin-dialog');
      const dest = await save({
        title: `导出窗口「${p.config.name}」DPAPI 加密备份`,
        defaultPath: `${formatProfileCode(p.id).toLowerCase()}.lumabak.json`,
      });
      if (!dest) return;
      await api.exportProfileBackup(p.id, dest, true);
      toast.success('已导出 DPAPI 加密单窗口备份');
    } catch (e) {
      reportError(e);
    }
  }, []);

  const handleArrange = async (mode: LayoutMode) => {
    try {
      const n = await api.arrangeWindows(
        mode,
        selectedProfileIds.length > 0 ? selectedProfileIds : undefined
      );
      toast.success(`已排列 ${n} 个运行窗口`);
    } catch (e) {
      reportError(e);
    }
  };

  const handleBatchOpen = async () => {
    const targets = selectedProfileIds.filter((id) => !runningMap.has(id));
    if (targets.length === 0) return;
    let cancelled = false;
    const taskId = `batch-open-${Date.now()}`;
    const batch = useBatchTaskStore.getState();
    batch.startTask({
      id: taskId,
      title: '批量启动窗口',
      total: targets.length,
      cancellable: true,
      detail: `准备启动 ${targets.length} 个独立内核`,
      onCancel: () => {
        cancelled = true;
      },
    });
    let ok = 0;
    let failed = 0;
    for (let i = 0; i < targets.length; i++) {
      if (cancelled) break;
      const id = targets[i];
      try {
        await api.openProfile(id);
        ok += 1;
      } catch (e) {
        failed += 1;
        toast.error(`启动 #${id} 失败：${String(e)}`);
      }
      batch.updateTask(taskId, {
        done: i + 1,
        ok,
        failed,
        detail: `已处理 ${formatProfileCode(id)}`,
      });
    }
    batch.finishTask(taskId, {
      ok,
      failed,
      cancelled,
      detail: cancelled ? `已中止（成功 ${ok} 个）` : '全部启动完成',
    });
    if (ok > 0) toast.success(`已发起启动 ${ok} 个窗口`);
  };

  const handleBatchClose = async () => {
    const targets = selectedProfileIds.filter((id) => runningMap.has(id));
    if (targets.length === 0) return;
    const taskId = `batch-close-${Date.now()}`;
    const batch = useBatchTaskStore.getState();
    batch.startTask({
      id: taskId,
      title: '批量关闭窗口',
      total: targets.length,
      cancellable: false,
      detail: `安全释放 ${targets.length} 个浏览器进程`,
    });
    let ok = 0;
    let failed = 0;
    for (let i = 0; i < targets.length; i++) {
      const id = targets[i];
      try {
        await api.closeProfile(id);
        ok += 1;
      } catch {
        failed += 1;
      }
      batch.updateTask(taskId, { done: i + 1, ok, failed });
    }
    batch.finishTask(taskId, { ok, failed, detail: `已关闭 ${ok} 个窗口` });
    if (ok > 0) toast.success(`已关闭 ${ok} 个运行窗口`);
  };

  const requestDeleteProfiles = useCallback((ids: number[], permanent: boolean) => {
    setDeleteConfirm({ ids, permanent });
  }, []);

  const executeDeleteConfirm = async () => {
    if (!deleteConfirm) return;
    setDeleteConfirmBusy(true);
    try {
      const { ids, permanent } = deleteConfirm;
      if (permanent) {
        const res = await api.purgeTrashedProfiles(ids);
        setSelectedProfileIds(selectedProfileIds.filter((id) => !ids.includes(id)));
        await refreshState();
        toast.success(
          `已彻底删除 ${res.purgedCount} 个窗口，释放 ${formatFreedBytes(res.freedBytes)} 本地磁盘空间`
        );
      } else {
        await optimisticTrashProfiles(ids);
        toast.success('已移入回收站');
      }
      setDeleteConfirm(null);
    } catch (e) {
      reportError(e);
    } finally {
      setDeleteConfirmBusy(false);
    }
  };

  const handlePurgeSingleProfile = useCallback(
    (p: ProfileView) => {
      requestDeleteProfiles([p.id], true);
    },
    [requestDeleteProfiles]
  );

  const handleEmptyTrashConfirm = async () => {
    setEmptyTrashBusy(true);
    try {
      const res = await api.purgeTrashedProfiles();
      setEmptyTrashOpen(false);
      setSelectedProfileIds([]);
      await refreshState();
      toast.success(
        `已清空回收站（${res.purgedCount} 个窗口），释放 ${formatFreedBytes(
          res.freedBytes
        )} 本地磁盘空间`
      );
    } catch (e) {
      reportError(e);
    } finally {
      setEmptyTrashBusy(false);
    }
  };

  return {
    handleOpenOrFocus,
    handleOpenWithMode,
    handleSwitchMode,
    handleObserveAi,
    handleCloseProfile,
    handleRestoreSingleProfile,
    handleInspectTab,
    handleSaveInlineName,
    handleSaveInlineNote,
    handleToggleProfileTag,
    handleCreateInlineTag,
    handleToggleFavorite,
    handleToggleRowSelect,
    handleOpenProxyModalForProfile,
    handleOpenContextMenuAt,
    handleCopySanitized,
    handleSetProfileColor,
    handleReorderDrop,
    handleQuickProxyApply,
    handleTogglePhoneSync,
    handleHandoffToPhone,
    handlePullFromPhoneAndOpen,
    handleDismissHandoff,
    handoffPendingProfiles,
    handleExportProfileBackup,
    handleArrange,
    handleBatchOpen,
    handleBatchClose,
    requestDeleteProfiles,
    executeDeleteConfirm,
    handlePurgeSingleProfile,
    handleEmptyTrashConfirm,
  };
}
