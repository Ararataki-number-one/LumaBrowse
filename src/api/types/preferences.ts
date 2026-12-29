import type { CloseBehavior, EngineFamily, LayoutMode, ThemeMode } from './common';
import type { ProfileConfig } from './profiles';

export interface SavedFilter {
  name: string;
  fields: Record<string, string>;
}

export interface Preferences {
  compact: boolean;
  hideNotes: boolean;
  hiddenColumns: string[];
  columnWidths: Record<string, number>;
  perPage: number;
  quick: ProfileConfig;
  tags: Record<string, number>;
  projects: string[];
  projectLayouts: Record<string, LayoutMode>;
  favoriteProjects: string[];
  checkProxyBeforeOpen: boolean;
  defaultEngine: EngineFamily;
  enginePaths: Record<string, string>;
  activeKernels: Record<string, string>;
  filters: SavedFilter[];
  apiEnabled: boolean;
  apiPort: number;
  theme: ThemeMode;
  reduceTransparency?: boolean;
  workspace: string;
  closeBehavior: CloseBehavior;
  shortcuts: Record<string, string>;
  autoCheckUpdates?: boolean;
  skippedUpdateVersion?: string;
  lastUpdateCheckAt?: number;
  showStartupDashboard?: boolean;
  kernelAutoCheckUpdates?: boolean;
  kernelUpdateIntervalHours?: number;
  kernelAutoPullServo?: boolean;
  lastKernelCheckAt?: number;
  autoHibernateEnabled?: boolean;
  autoHibernateRamPercent?: number;
  autoHibernateIdleMins?: number;
  autoFreezeIdleTabs?: boolean;
  autoFreezeIdleMins?: number;
  browserPerformanceMode?: 'balanced' | 'eco' | 'ultra';
}
