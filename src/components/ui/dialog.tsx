import * as React from 'react';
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

export interface DialogProps {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  title?: React.ReactNode;
  description?: React.ReactNode;
  footer?: React.ReactNode;
  children?: React.ReactNode;
  width?: number | string;
  className?: string;
  bodyClassName?: string;
  hideCloseButton?: boolean;
  hideHeader?: boolean;
  'data-testid'?: string;
  closeTestId?: string;
  alignTop?: boolean;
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
