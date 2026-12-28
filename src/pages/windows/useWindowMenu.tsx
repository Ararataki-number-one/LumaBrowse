import {
  ArrowRightLeft,
  Copy,
  CopyPlus,
  Download,
  Edit3,
  GitCompareArrows,
  Globe,
  Info,
  KeyRound,
  Layers,
  Play,
  Radar,
  RotateCcw,
  Send,
  Smartphone,
  Square,
  Trash2,
  Zap,
} from 'lucide-react';
import { useEffect, useMemo } from 'react';
import { api } from '../../api/client';
import { useAppStore } from '../../store/useAppStore';
import { formatProfileCode } from '../../theme/tokens';

import { toast } from '../../components/ui';
import { isEditableElement } from '../../utils/shortcuts';

import { ContextActionItem } from './options';
import { useWindowActions } from './useWindowActions';
import { useWindowFilters } from './useWindowFilters';
import { useWindowState } from './useWindowState';
export function useWindowMenu(
  {
    selectedProfileIds,
    setSelectedProfileIds,
    setInspectorProfileId,
    openEditProfile,
    refreshState,
    optimisticRestoreProfiles,
    statusTab,
    colorPopoverId,
    focusedProfileId,
    setFocusedProfileId,
    saveFilterOpen,
    editingNameId,
    editingNoteId,
    tagPopoverId,
    quickProxyId,
    ctxMenu,
    setCtxMenu,
    ctxActiveIdx,
    setCtxActiveIdx,
    proxyModalIds,
    setProxyModalIds,
    setSelectedRouteIds,
    batchModalOpen,
    batchCloneSource,
    setBatchCloneSource,
    cookieTransferProfile,
    setCookieTransferProfile,
    comparePair,
    setComparePair,
    bulkBookmarksOpen,
    emptyTrashOpen,
    deleteConfirm,
    virtualTableHandleRef,
  }: ReturnType<typeof useWindowState>,
  {
    profiles,
    virtualAllMode,
    lookupRoute,
    runningMap,
    filteredProfiles,
  }: ReturnType<typeof useWindowFilters>,
  {
    handleOpenOrFocus,
    handleOpenWithMode,
    handleSwitchMode,
    handleObserveAi,
    handleRestoreSingleProfile,
    handleCopySanitized,
    handleTogglePhoneSync,
    handleHandoffToPhone,
    handleExportProfileBackup,
    requestDeleteProfiles,
  }: ReturnType<typeof useWindowActions>
) {
  const ctxActions = useMemo<ContextActionItem[]>(() => {
    if (!ctxMenu) return [];
    const p = ctxMenu.profile;
    const session = runningMap.get(p.id);
    const isRunning = Boolean(session);
    const matched = lookupRoute(p);
    if (statusTab === 'trash') {
      return [
        {
          key: 'restore',
          label: '恢复窗口',
          icon: <RotateCcw size={13.5} />,
          run: async () => {
            await optimisticRestoreProfiles([p.id]);
            toast.success(`已恢复窗口「${p.config.name}」`);
          },
        },
        {
          key: 'purge',
          label: '彻底删除',
          danger: true,
          dividerBefore: true,
          icon: <Trash2 size={13.5} />,
          run: () => requestDeleteProfiles([p.id], true),
        },
      ];
    }
    // Streamlined Top 5 high-frequency actions, divider, then advanced actions
    const items: ContextActionItem[] = [
      {
        key: 'open',
        label: isRunning
          ? session?.launchMode === 'headless' || session?.launchMode === 'stealth'
            ? '实时观察 AI 进度'
            : '前置聚焦该窗口'
          : '打开浏览器窗口',
        icon: <Play size={13.5} />,
        run: () => handleOpenOrFocus(p),
      },
    ];
    if (!isRunning) {
      items.push(
        {
          key: 'open-headless',
          label: '以 AI 无头后台启动',
          icon: <Radar size={13.5} />,
          run: () => handleOpenWithMode(p, 'headless'),
        },
        {
          key: 'open-stealth',
          label: '以隐形后台启动（0ms 切可见）',
          icon: <Layers size={13.5} />,
          run: () => handleOpenWithMode(p, 'stealth'),
        }
      );
    } else {
      if (session?.cdpPort && session.launchMode === 'visible') {
        items.push({
          key: 'observe-ai',
          label: '实时观察画面（CDP 流）',
          icon: <Radar size={13.5} />,
          run: () => handleObserveAi(p),
        });
      }
      if (session?.launchMode === 'headless' || session?.launchMode === 'stealth') {
        items.push({
          key: 'switch-visible',
          label: session.launchMode === 'stealth' ? '0ms 切换为可见窗口' : '切换为可见桌面窗口',
          icon: <Layers size={13.5} />,
          run: () => handleSwitchMode(p, 'visible'),
        });
      } else {
        items.push(
          {
            key: 'switch-stealth',
            label: '0ms 收起至隐形后台',
            icon: <Layers size={13.5} />,
            run: () => handleSwitchMode(p, 'stealth'),
          },
          {
            key: 'switch-headless',
            label: '切回 AI 无头后台',
            icon: <Radar size={13.5} />,
            run: () => handleSwitchMode(p, 'headless'),
          }
        );
      }
      items.push({
        key: 'close',
        label: '关闭运行窗口',
        danger: true,
        icon: <Square size={12.5} />,
        run: async () => {
          await api.closeProfile(p.id);
          toast.success(`已关闭 ${p.config.name}`);
        },
      });
    }
    items.push(
      {
        key: 'proxy',
        label: isRunning ? '运行中零重启热切代理' : '快捷绑定 / 切换代理',
        icon: <Globe size={13.5} />,
        run: () => {
          setProxyModalIds([p.id]);
          setSelectedRouteIds(matched ? [matched.id] : []);
        },
      },
      {
        key: 'edit',
        label: '编辑完整指纹配置',
        icon: <Edit3 size={13.5} />,
        run: () => openEditProfile(p.id),
      },
      {
        key: 'cookies',
        label: '账号与 2FA / Cookie',
        icon: <KeyRound size={13.5} />,
        run: () => setInspectorProfileId(p.id, 'accounts'),
      },
      {
        key: 'phone-sync-toggle',
        label: p.syncToPhone ? '取消手机同步' : '同步到手机「电脑互通」',
        icon: <Smartphone size={13.5} />,
        run: () => handleTogglePhoneSync(p),
      },
      {
        key: 'phone-handoff',
        label: '接力到手机（导出 Cookie 交接）',
        icon: <Send size={13.5} />,
        run: () => handleHandoffToPhone(p),
      },
      {
        key: 'batch-clone',
        label: '衍生克隆...',
        icon: <CopyPlus size={13.5} />,
        run: () => setBatchCloneSource(p),
      },
      {
        key: 'inspect',
        label: '查看实时详情 / 标签页',
        dividerBefore: true,
        icon: <Info size={13.5} />,
        run: () => setInspectorProfileId(p.id, isRunning ? 'tabs' : 'overview'),
      },
      {
        key: 'clone',
        label: '快速单克隆',
        icon: <Copy size={13.5} />,
        run: async () => {
          const cloned = await api.cloneProfile(p.id);
          await refreshState();
          toast.success(`已克隆创建「${cloned.config.name}」`);
        },
      },
      {
        key: 'cookie-transfer',
        label: '跨窗同步 Cookie',
        icon: <ArrowRightLeft size={13.5} />,
        run: () => setCookieTransferProfile(p),
      },
      {
        key: 'compare-fp',
        label: '与其他窗口对比指纹',
        icon: <GitCompareArrows size={13.5} />,
        run: () => {
          const other = profiles.find((x) => x.trashed === 0 && !x.archived && x.id !== p.id);
          if (!other) {
            toast.info('至少需要 2 个可用窗口才能进行指纹对比');
            return;
          }
          setComparePair([p.id, other.id]);
        },
      },
      {
        key: 'copy-summary',
        label: '复制脱敏窗口摘要',
        icon: <Copy size={13.5} />,
        run: () => {
          const proxyInfo = p.proxyDisplay
            ? `${p.proxyDisplay}${
                matched?.lastIp ? ` (${matched.countryCode || ''} ${matched.lastIp})` : ''
              }`
            : '直连网络';
          const summary = `${formatProfileCode(p.id)} | ${
            p.config.name
          } | ${p.config.fingerprint.os.toUpperCase()} Cr${
            p.config.fingerprint.browserVersion
          } | ${proxyInfo}`;
          return handleCopySanitized(summary, '已复制脱敏窗口摘要（不含任何凭据）');
        },
      }
    );
    if (p.proxyDisplay) {
      items.push({
        key: 'copy-proxy',
        label: '复制代理出口信息',
        icon: <Globe size={13.5} />,
        run: () => {
          const txt = matched?.lastIp
            ? `${p.proxyDisplay} · ${matched.lastIp}${
                matched.countryCode ? ` [${matched.countryCode}]` : ''
              }`
            : p.proxyDisplay;
          return handleCopySanitized(txt, '已复制脱敏代理出口信息');
        },
      });
    }
    if (session?.cdpPort) {
      items.push({
        key: 'copy-cdp',
        label: `复制 CDP 地址 (:${session.cdpPort})`,
        icon: <Zap size={13.5} />,
        run: () =>
          handleCopySanitized(
            `http://127.0.0.1:${session.cdpPort}`,
            `已复制 CDP 地址 http://127.0.0.1:${session.cdpPort}`
          ),
      });
    }
    items.push(
      {
        key: 'backup',
        label: '导出 DPAPI 加密备份',
        icon: <Download size={13.5} />,
        run: () => handleExportProfileBackup(p),
      },
      {
        key: 'trash',
        label: '移入回收站',
        danger: true,
        dividerBefore: true,
        icon: <Trash2 size={13.5} />,
        run: () => requestDeleteProfiles([p.id], false),
      }
    );
    return items;
  }, [
    ctxMenu,
    handleCopySanitized,
    handleExportProfileBackup,
    handleHandoffToPhone,
    handleObserveAi,
    handleOpenOrFocus,
    handleOpenWithMode,
    handleSwitchMode,
    handleTogglePhoneSync,
    lookupRoute,
    openEditProfile,
    optimisticRestoreProfiles,
    profiles,
    refreshState,
    requestDeleteProfiles,
    runningMap,
    setInspectorProfileId,
    statusTab,
  ]);

  useEffect(() => {
    if (!ctxMenu) return;
    const onDown = (e: KeyboardEvent) => {
      if (e.key === 'Escape') {
        e.preventDefault();
        setCtxMenu(null);
      } else if (e.key === 'ArrowDown') {
        e.preventDefault();
        setCtxActiveIdx((i) => (ctxActions.length ? (i + 1) % ctxActions.length : 0));
      } else if (e.key === 'ArrowUp') {
        e.preventDefault();
        setCtxActiveIdx((i) =>
          ctxActions.length ? (i - 1 + ctxActions.length) % ctxActions.length : 0
        );
      } else if (e.key === 'Enter') {
        e.preventDefault();
        const act = ctxActions[ctxActiveIdx];
        setCtxMenu(null);
        if (act) void act.run();
      }
    };
    const onPointer = () => setCtxMenu(null);
    window.addEventListener('keydown', onDown, true);
    window.addEventListener('click', onPointer);
    window.addEventListener('scroll', onPointer, true);
    return () => {
      window.removeEventListener('keydown', onDown, true);
      window.removeEventListener('click', onPointer);
      window.removeEventListener('scroll', onPointer, true);
    };
  }, [ctxActions, ctxActiveIdx, ctxMenu]);

  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if (document.body.dataset.lumaRecordingShortcut === '1') return;
      if (isEditableElement(e.target)) return;
      if (
        ctxMenu ||
        proxyModalIds ||
        batchModalOpen ||
        batchCloneSource !== null ||
        bulkBookmarksOpen ||
        emptyTrashOpen ||
        deleteConfirm !== null ||
        comparePair !== null ||
        cookieTransferProfile !== null ||
        editingNameId !== null ||
        editingNoteId !== null ||
        colorPopoverId !== null ||
        quickProxyId !== null ||
        tagPopoverId !== null ||
        saveFilterOpen
      ) {
        return;
      }
      const st = useAppStore.getState();
      if (
        st.page !== 'windows' ||
        st.commandPaletteOpen ||
        st.shortcutsHelpOpen ||
        st.closeGuardOpen ||
        st.inspectorProfileId !== null ||
        st.activityDrawerOpen
      ) {
        return;
      }
      if (filteredProfiles.length === 0) return;
      if (e.ctrlKey || e.altKey || e.metaKey) return;

      if (e.key === 'ArrowDown' || e.key === 'ArrowUp') {
        e.preventDefault();
        const curIdx =
          focusedProfileId !== null ? filteredProfiles.findIndex((p) => p.id === focusedProfileId) : -1;
        let nextIdx: number;
        if (curIdx < 0) {
          nextIdx = e.key === 'ArrowDown' ? 0 : filteredProfiles.length - 1;
        } else if (e.key === 'ArrowDown') {
          nextIdx = Math.min(filteredProfiles.length - 1, curIdx + 1);
        } else {
          nextIdx = Math.max(0, curIdx - 1);
        }
        const nextProfile = filteredProfiles[nextIdx];
        if (!nextProfile) return;
        setFocusedProfileId(nextProfile.id);
        if (virtualAllMode) {
          virtualTableHandleRef.current?.scrollToIndex(nextIdx);
        } else {
          const rowEl = document.querySelector<HTMLElement>(
            `tr[data-row-profile-id="${nextProfile.id}"]`
          );
          rowEl?.scrollIntoView({ block: 'nearest' });
        }
        return;
      }

      if (e.key === 'Escape' && focusedProfileId !== null) {
        e.preventDefault();
        setFocusedProfileId(null);
        return;
      }

      if (focusedProfileId === null) return;
      const target = filteredProfiles.find((p) => p.id === focusedProfileId);
      if (!target) return;

      if (e.key === ' ') {
        e.preventDefault();
        const exists = selectedProfileIds.includes(target.id);
        setSelectedProfileIds(
          exists
            ? selectedProfileIds.filter((id) => id !== target.id)
            : [...selectedProfileIds, target.id]
        );
      } else if (e.key === 'Enter') {
        e.preventDefault();
        if (statusTab === 'trash') {
          void handleRestoreSingleProfile(target);
        } else {
          void handleOpenOrFocus(target);
        }
      } else if ((e.key === 'e' || e.key === 'E') && !e.shiftKey) {
        if (statusTab !== 'trash') {
          e.preventDefault();
          openEditProfile(target.id);
        }
      } else if (e.key === 'Delete') {
        e.preventDefault();
        requestDeleteProfiles([target.id], statusTab === 'trash');
      }
    };
    window.addEventListener('keydown', onKeyDown);
    return () => window.removeEventListener('keydown', onKeyDown);
  }, [
    batchCloneSource,
    batchModalOpen,
    bulkBookmarksOpen,
    colorPopoverId,
    comparePair,
    cookieTransferProfile,
    ctxMenu,
    deleteConfirm,
    editingNameId,
    editingNoteId,
    emptyTrashOpen,
    filteredProfiles,
    focusedProfileId,
    handleOpenOrFocus,
    handleRestoreSingleProfile,
    openEditProfile,
    proxyModalIds,
    quickProxyId,
    requestDeleteProfiles,
    saveFilterOpen,
    selectedProfileIds,
    setSelectedProfileIds,
    statusTab,
    tagPopoverId,
    virtualAllMode,
  ]);

  return { ctxActions };
}
