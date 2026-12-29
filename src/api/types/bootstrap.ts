import type { PlatformAccountView } from './accounts';
import type { DetectedEngine, ExtensionEntry, InstalledKernel } from './kernels';
import type { RouteView } from './network';
import type { Preferences } from './preferences';
import type { ProfileConfig, ProfileView, ProjectSummary } from './profiles';
import type { ActivityEntry, RunningSessionView } from './runtime';
import type { ControlApiStatus, DpapiStatus, LiveRecoverySession } from './storage';
import type { WorkbenchPluginView } from './workbench';

export interface BootstrapState {
  version: string;
  dataDir: string;
  backgroundTestMode: boolean;
  profiles: ProfileView[];
  projects: ProjectSummary[];
  routes: RouteView[];
  accounts: PlatformAccountView[];
  extensions: ExtensionEntry[];
  templates: ProfileConfig[];
  installedKernels: InstalledKernel[];
  detectedEngines: DetectedEngine[];
  prefs: Preferences;
  running: RunningSessionView[];
  activities: ActivityEntry[];
  unreadActivities: number;
  controlApi: ControlApiStatus;
  dpapi: DpapiStatus;
  recovery: LiveRecoverySession | null;
  fingerprintPresets: Record<string, unknown>;
  workbenchPlugins: WorkbenchPluginView[];
}
