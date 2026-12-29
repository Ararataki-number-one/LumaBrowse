import * as React from 'react';
import type { DialogProps } from './overlayTypes';

export type { DialogProps } from './overlayTypes';
// Global reactive counter so bottom Floating Docks auto-hide whenever ANY modal Dialog is open
let activeDialogCount = 0;
const dialogListeners = new Set<() => void>();

function notifyDialogListeners() {
  for (const l of dialogListeners) l();
}

function subscribeDialogCount(listener: () => void) {
  dialogListeners.add(listener);
  return () => {
    dialogListeners.delete(listener);
  };
}

function getActiveDialogCount() {
  return activeDialogCount;
}

export function useAnyDialogOpen(): boolean {
  return React.useSyncExternalStore(subscribeDialogCount, getActiveDialogCount, () => 0) > 0;
}

const Body = React.lazy(() => import('./dialog-body'));
export const Dialog: React.FC<DialogProps> = (props) => {
  const { open } = props;
  const [mounted, setMounted] = React.useState(open);
  React.useEffect(() => {
    if (!open) return;
    setMounted(true);
    activeDialogCount++;
    notifyDialogListeners();
    return () => {
      activeDialogCount--;
      notifyDialogListeners();
    };
  }, [open]);
  return mounted || open ? (
    <React.Suspense fallback={null}>
      <Body {...props} />
    </React.Suspense>
  ) : null;
};
