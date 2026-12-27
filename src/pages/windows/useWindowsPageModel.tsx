import { useWindowActions } from './useWindowActions';
import { useWindowColumns } from './useWindowColumns';
import { useWindowFilters } from './useWindowFilters';
import { useWindowMenu } from './useWindowMenu';
import { useWindowState } from './useWindowState';
export type WindowsPageModel = ReturnType<typeof useWindowsPageModel>;
export function useWindowsPageModel() {
  const statePart = useWindowState();
  const filtersPart = useWindowFilters(statePart);
  const actionsPart = useWindowActions(statePart, filtersPart);
  const menuPart = useWindowMenu(statePart, filtersPart, actionsPart);
  const columnsPart = useWindowColumns(statePart, filtersPart, actionsPart);
  return { ...statePart, ...filtersPart, ...actionsPart, ...menuPart, ...columnsPart };
}
