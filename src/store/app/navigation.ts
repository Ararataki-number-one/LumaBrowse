export type WorkspaceSpace = 'browser' | 'workbench';
export type WorkbenchView = 'canvas' | 'video-downloader' | 'cloud-drive' | 'transfers' | 'plugins';

export type NavPage =
  | 'windows'
  | 'create'
  | 'control-hub'
  | 'projects'
  | 'proxies'
  | 'accounts'
  | 'extensions'
  | 'ai-quota'
  | 'roll-call'
  | 'phone-sync'
  | 'kernels'
  | 'api'
  | 'data'
  | 'settings';

export type StartPageChoice = NavPage | 'workbench';

export const DEFAULT_START_PAGE_KEY = 'luma_default_start_page_v1';
export const VALID_START_PAGES: StartPageChoice[] = [
  'windows',
  'workbench',
  'control-hub',
  'projects',
  'proxies',
  'accounts',
  'extensions',
  'ai-quota',
  'roll-call',
  'phone-sync',
  'kernels',
  'api',
  'data',
  'settings',
];

export function loadDefaultStartChoice(): StartPageChoice {
  if (typeof window === 'undefined') return 'windows';
  try {
    const saved = localStorage.getItem(DEFAULT_START_PAGE_KEY) as StartPageChoice | null;
    if (saved && VALID_START_PAGES.includes(saved)) return saved;
  } catch {
    // ignore
  }
  return 'windows';
}

export function loadDefaultStartPage(): NavPage {
  const c = loadDefaultStartChoice();
  return c === 'workbench' ? 'windows' : c;
}

export function loadDefaultStartSpace(): WorkspaceSpace {
  return loadDefaultStartChoice() === 'workbench' ? 'workbench' : 'browser';
}

export function saveDefaultStartPage(page: StartPageChoice) {
  if (typeof window === 'undefined') return;
  try {
    localStorage.setItem(DEFAULT_START_PAGE_KEY, page);
  } catch {
    // ignore
  }
}
