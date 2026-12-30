import { guardAction } from '../../runtime/actions';
import { ArrowUpCircle, Cpu, LayoutGrid, Moon, Palette, Plus, ShieldCheck, Sun, Zap } from 'lucide-react';
import { api } from '../../api/client';
import { flagshipApi } from '../../api/flagshipClient';
import { useAppStore } from '../../store/useAppStore';
import { useSyncUpdaterStore } from '../../store/useSyncUpdaterStore';
import { toast } from '../ui';
import type { QuickCommand } from './model';

export function appendQuickActions(
  items: QuickCommand[],
  close: () => void,
  resolvedDark: boolean,
  runningCount: number
) {
  const { openQuickCreate, setThemeMode, setPage } = useAppStore.getState();

  items.push({
    id: 'act-create',
    group: '快捷动作',
    title: '创建新的浏览器窗口',
    subtitle: '打开 3 秒极速创建面板或进入 46 项完整指纹配置',
    shortcut: 'Ctrl+N',
    icon: <Plus size={14} />,
    run: () => {
      close();
      openQuickCreate();
    },
  });

  items.push({
    id: 'act-theme',
    group: '快捷动作',
    title: resolvedDark ? '切换到纯净浅色主题' : '切换到曜石深色主题',
    subtitle: '同步切换工作台与 Windows 11 DWM Mica Alt 窗口外观',
    shortcut: 'Ctrl+Shift+D',
    icon: resolvedDark ? <Sun size={14} /> : <Moon size={14} />,
    run: guardAction(async () => {
      close();
      await setThemeMode(resolvedDark ? 'light' : 'dark');
    }),
  });

  items.push({
    id: 'act-theme-warm',
    group: '快捷动作',
    title: '切换到暖砂纸感主题 (Warm Sand)',
    subtitle: '低蓝光温润米瓷画布 + 暖铜高对比点缀',
    icon: <Palette size={14} />,
    run: guardAction(async () => {
      close();
      await setThemeMode('warm');
    }),
  });

  items.push({
    id: 'act-arrange-grid',
    group: '快捷动作',
    title: '网格排列所有运行中窗口',
    subtitle: '按显示器 DPI 工作区自动平铺外部真实内核窗口',
    icon: <LayoutGrid size={14} />,
    run: async () => {
      close();
      try {
        const n = await api.arrangeWindows('grid');
        toast.success(`已网格排列 ${n} 个运行窗口`);
      } catch (e) {
        toast.error(String(e));
      }
    },
  });

  items.push({
    id: 'act-check-updates',
    group: '快捷动作',
    title: '检查软件更新（便携热替换）',
    subtitle: '拉取官方更新清单，支持双重 SHA-256 校验与一键无缝升级',
    icon: <ArrowUpCircle size={14} />,
    run: async () => {
      close();
      setPage('settings');
      try {
        const st = await useSyncUpdaterStore.getState().checkForUpdates(false);
        if (st?.updateAvailable && st.availableUpdate) {
          toast.success(`发现新版本 v${st.availableUpdate.version}，可在软件更新卡片下载`);
        } else {
          toast.info('当前已是最新版本');
        }
      } catch (e) {
        toast.error(`检查更新失败：${String(e)}`);
      }
    },
  });

  items.push({
    id: 'act-optimize-memory',
    group: '快捷动作',
    title: '一键活体内存瘦身（不关网页秒降内存）',
    subtitle: '保留主标签，冻结后台标签并回收 V8 与 Blink 内存',
    badge: '降内存',
    badgeVariant: 'success',
    icon: <Zap size={14} className="text-accent" />,
    run: async () => {
      close();
      try {
        const rep = await flagshipApi.optimizeMemory(undefined, true);
        const mb = Math.round(rep.reclaimedWorkingSetBytes / (1024 * 1024));
        toast.success(
          `活体瘦身完成：回收物理内存 ${mb} MB（瘦身 ${rep.trimmedProcesses} 个进程 · GC ${rep.cdpPurgedTargets} 页）`
        );
      } catch (e) {
        toast.error(String(e));
      }
    },
  });

  items.push({
    id: 'act-fleet-audit-fix',
    group: '快捷动作',
    title: '全库 100 分防关联体检与一键修复',
    subtitle: '先为待修窗口自动创建安全快照，再统一消除 WebRTC/UA/字体/端口扫描等指纹冲突',
    badge: '安全保护',
    badgeVariant: 'accent',
    icon: <ShieldCheck size={14} className="text-success" />,
    run: async () => {
      close();
      try {
        const rep = await flagshipApi.fixAllProfiles();
        if (rep.fixedProfiles > 0) {
          toast.success(
            `已自动保护并修复 ${rep.fixedProfiles} 个窗口（均分 ${rep.beforeAverageScore} → ${rep.afterAverageScore}）`
          );
          void useAppStore.getState().refreshState();
        } else {
          toast.info(`全库 ${rep.summary.totalProfiles} 个窗口均已达标（均分 ${rep.afterAverageScore}）`);
        }
      } catch (e) {
        toast.error(String(e));
      }
    },
  });

  if (runningCount > 0) {
    items.push({
      id: 'act-hibernate-all',
      group: '快捷动作',
      title: `一键休眠全部 ${runningCount} 个运行中窗口`,
      subtitle: '自动保存全部标签页并瞬间释放 100% 浏览器内存，后续可秒级恢复',
      badge: '释放内存',
      badgeVariant: 'success',
      icon: <Moon size={14} className="text-accent" />,
      run: async () => {
        close();
        try {
          const list = await flagshipApi.hibernateAll('command-palette');
          toast.success(`已休眠 ${list.length} 个窗口并释放内存`);
          void useAppStore.getState().refreshState();
        } catch (e) {
          toast.error(String(e));
        }
      },
    });
  }

  items.push({
    id: 'act-kernel-repair',
    group: '快捷动作',
    title: '内核 PE 完整性体检与残留修复',
    subtitle: '扫描 Chromium / Camoucat / Servo (Rust) 可执行文件并清理孤立下载分片',
    icon: <Cpu size={14} />,
    run: async () => {
      close();
      try {
        const rep = await api.repairKernelStorage();
        toast.success(
          `内核维护完成：清理 ${rep.removedOrphanEntries} 项残留 · 修复 ${rep.prunedManifestEntries} 项损坏清单`
        );
      } catch (e) {
        toast.error(String(e));
      }
    },
  });
}
