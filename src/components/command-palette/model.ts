import type { ReactNode } from 'react';
import type { RemotePeerTab, RunningTabItem } from '../../api/types';

export interface QuickCommand {
  id: string;
  group: string;
  title: string;
  subtitle: string;
  shortcut?: string;
  badge?: string;
  badgeVariant?: 'default' | 'accent' | 'success';
  liveTab?: RunningTabItem;
  remoteTab?: RemotePeerTab;
  remoteTabIndex?: number;
  icon: ReactNode;
  run: () => void | Promise<void>;
}

const GROUP_ORDER = [
  '运行中跨窗标签页',
  '手机实时标签（电脑互通）',
  '个人工作台',
  '快捷动作',
  '浏览器窗口',
  '项目分组',
  '代理 IP',
  '导航页面',
];

export interface CommandSection {
  group: string;
  entries: { item: QuickCommand; flatIdx: number }[];
}

function groupRank(group: string) {
  const index = GROUP_ORDER.indexOf(group);
  return index < 0 ? 99 : index;
}

export function selectCommands(commands: QuickCommand[], query: string) {
  const q = query.trim().toLowerCase();
  const filtered: QuickCommand[] = [];
  const limit = q ? 22 : 16;
  for (const command of commands) {
    if (
      q &&
      !command.title.toLowerCase().includes(q) &&
      !command.subtitle.toLowerCase().includes(q) &&
      !command.group.toLowerCase().includes(q)
    ) continue;
    filtered.push(command);
    if (filtered.length === limit) break;
  }

  // Apply the original result limit before grouping so the same shortcuts win ties.
  filtered.sort((a, b) => groupRank(a.group) - groupRank(b.group));
  const groupedSections: CommandSection[] = [];
  const byGroup = new Map<string, CommandSection>();
  let filteredLiveTabsCount = 0;
  filtered.forEach((item, flatIdx) => {
    let section = byGroup.get(item.group);
    if (!section) {
      section = { group: item.group, entries: [] };
      byGroup.set(item.group, section);
      groupedSections.push(section);
    }
    section.entries.push({ item, flatIdx });
    if (item.liveTab) filteredLiveTabsCount++;
  });
  return { filtered, groupedSections, filteredLiveTabsCount };
}
