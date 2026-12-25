import * as React from 'react';
import { Dialog as BaseDialog } from '@base-ui/react/dialog';
import { X } from 'lucide-react';
import { cn } from '../../lib/cn';

export interface SheetProps {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  title?: React.ReactNode;
  subtitle?: React.ReactNode;
  headerExtra?: React.ReactNode;
  footer?: React.ReactNode;
  children?: React.ReactNode;
  width?: number;
  className?: string;
  bodyClassName?: string;
  'data-testid'?: string;
}

export const Sheet: React.FC<SheetProps> = ({
  open,
  onOpenChange,
  title,
  subtitle,
  headerExtra,
  footer,
  children,
  width = 560,
  className,
  bodyClassName,
  'data-testid': testId,
}) => {
  return (
    <BaseDialog.Root open={open} onOpenChange={onOpenChange}>
      <BaseDialog.Portal>
        {/* Dock strictly below the 44px custom titlebar so Win11 - □ × and drag remain unobstructed */}
        <BaseDialog.Backdrop
          className={cn(
            'fixed top-[44px] right-0 bottom-0 left-0 z-[1150] bg-[var(--luma-bg-backdrop)]',
            'transition-opacity duration-200 ease-[var(--luma-ease)]',
            'data-[starting-style]:opacity-0 data-[ending-style]:opacity-0'
          )}
        />
        <BaseDialog.Viewport className="fixed top-[44px] right-0 bottom-0 left-0 z-[1160] flex justify-end overflow-hidden">
          <BaseDialog.Popup
            data-testid={testId}
            style={{ width: `min(${width}px, 94vw)` }}
            className={cn(
              'luma-solid-dialog relative flex h-full flex-col rounded-tl-[12px] border-t border-l border-strong text-ink outline-none',
              'transition-[transform,opacity] duration-220 ease-[var(--luma-ease)]',
              'data-[starting-style]:translate-x-full data-[starting-style]:opacity-60',
              'data-[ending-style]:translate-x-full data-[ending-style]:opacity-60',
              className
            )}
          >
            <div className="flex items-center justify-between gap-3 px-5 py-3.5 border-b border-hairline shrink-0">
              <div className="min-w-0 flex-1">
                {title && (
                  <BaseDialog.Title className="text-[14.5px] font-semibold tracking-[-0.01em] text-ink truncate">
                    {title}
                  </BaseDialog.Title>
                )}
                {subtitle && (
                  <BaseDialog.Description className="mt-0.5 text-[11.5px] text-ink-muted truncate">
                    {subtitle}
                  </BaseDialog.Description>
                )}
              </div>
              <div className="flex items-center gap-1.5 shrink-0">
                {headerExtra}
                <BaseDialog.Close
                  data-testid="sheet-close"
                  aria-label="关闭抽屉"
                  className="inline-flex h-7 w-7 items-center justify-center rounded-[7px] text-ink-muted hover:bg-hover hover:text-ink transition-colors cursor-pointer"
                >
                  <X className="h-4 w-4" />
                </BaseDialog.Close>
              </div>
            </div>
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
