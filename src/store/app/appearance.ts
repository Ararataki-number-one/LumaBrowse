import type { Preferences, ResolvedTheme } from '../../api/types';
import { resolveThemeMode } from '../../theme/tokens';

export function applyThemeAttr(theme: ResolvedTheme, reduceTransparency: boolean) {
  if (typeof document !== 'undefined') {
    document.documentElement.setAttribute('data-theme', theme);
    document.documentElement.setAttribute(
      'data-reduce-transparency',
      reduceTransparency ? 'true' : 'false'
    );
  }
}

export function applyAppearance(prefs: Preferences) {
  const resolvedTheme = resolveThemeMode(prefs.theme);
  const reduceTransparency = Boolean(prefs.reduceTransparency);
  applyThemeAttr(resolvedTheme, reduceTransparency);
  return { resolvedTheme, resolvedDark: resolvedTheme === 'dark', reduceTransparency };
}
