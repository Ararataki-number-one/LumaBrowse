import * as React from 'react';
import { Dialog as BaseDialog } from '@base-ui/react/dialog';
import { X } from 'lucide-react';
import { cn } from '../../lib/cn';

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

export const Dialog: React.FC<DialogProps> = ({
  open,
  onOpenChange,
  title,
  description,
  footer,
  children,
  width = 520,
  className,
  bodyClassName,
  hideCloseButton = false,
  hideHeader = false,
  'data-testid': testId,
  closeTestId = 'dialog-close',
  alignTop = false,
}) => {
  React.useEffect(() => {
    if (!open) return;
    activeDialogCount += 1;
    notifyDialogListeners();
    return () => {
      activeDialogCount = Math.max(0, activeDialogCount - 1);
      notifyDialogListeners();
    };
  }, [open]);

  return (
    <BaseDialog.Root open={open} onOpenChange={onOpenChange}>
      <BaseDialog.Portal>
        <BaseDialog.Backdrop
          className={cn(
            'fixed inset-0 z-[1200] bg-[var(--luma-bg-backdrop)] backdrop-blur-[2px]',
            'transition-opacity duration-150 ease-[var(--luma-ease)]',
            'data-[starting-style]:opacity-0 data-[ending-style]:opacity-0'
          )}
        />
        <BaseDialog.Viewport
          className={cn(
            'fixed inset-0 z-[1210] flex justify-center p-4 overflow-y-auto',
            alignTop ? 'items-start pt-[11vh]' : 'items-center'
          )}
        >
          <BaseDialog.Popup
            data-testid={testId}
            style={{
              width: typeof width === 'number' ? `min(${width}px, calc(100vw - 32px))` : width,
            }}
            className={cn(
              'luma-solid-dialog relative flex max-h-[86vh] flex-col rounded-[14px] border border-strong text-ink outline-none',
              'transition-[opacity,transform] duration-180 ease-[var(--luma-ease)]',
              'data-[starting-style]:opacity-0 data-[starting-style]:scale-[0.97] data-[starting-style]:translate-y-1.5',
              'data-[ending-style]:opacity-0 data-[ending-style]:scale-[0.97] data-[ending-style]:translate-y-1',
              className
            )}
          >
            {!hideHeader && (title || !hideCloseButton) && (
              <div className="flex items-start justify-between gap-3 px-5 pt-4 pb-3 border-b border-hairline shrink-0">
                <div className="min-w-0 flex-1">
                  {title && (
                    <BaseDialog.Title className="text-[14.5px] font-semibold tracking-[-0.01em] text-ink leading-snug">
                      {title}
                    </BaseDialog.Title>
                  )}
                  {description && (
                    <BaseDialog.Description className="mt-1 text-[12px] text-ink-secondary leading-relaxed">
                      {description}
                    </BaseDialog.Description>
                  )}
                </div>
                {!hideCloseButton && (
                  <BaseDialog.Close
                    data-testid={closeTestId}
                    aria-label="关闭弹窗"
                    className="inline-flex h-7 w-7 shrink-0 items-center justify-center rounded-[7px] text-ink-muted hover:bg-hover hover:text-ink transition-colors cursor-pointer"
                  >
                    <X className="h-4 w-4" />
                  </BaseDialog.Close>
                )}
              </div>
            )}
            <div className={cn('min-h-0 flex-1 overflow-y-auto px-5 py-4', bodyClassName)}>
              {children}
            </div>
            {footer && (
              <div className="flex items-center justify-end gap-2 px-5 py-3 border-t border-hairline shrink-0">
                {footer}
              </div>
            )}
          </BaseDialog.Popup>
        </BaseDialog.Viewport>
      </BaseDialog.Portal>
    </BaseDialog.Root>
  );
};
