import * as React from 'react';
import { Toast as BaseToast } from '@base-ui/react/toast';
import { AlertTriangle, CheckCircle2, Info, X, XCircle } from 'lucide-react';
import { cn } from '../../lib/cn';

const toastManager = BaseToast.createToastManager();

type ToastTone = 'success' | 'info' | 'warning' | 'error';

function pushToast(tone: ToastTone, title: string, description?: string, timeout = 2400) {
  return toastManager.add({
    title,
    description,
    type: tone,
    timeout,
  });
}

export const toast = {
  success: (msg: string, description?: string, timeout = 2200) =>
    pushToast('success', msg, description, timeout),
  info: (msg: string, description?: string, timeout = 2200) =>
    pushToast('info', msg, description, timeout),
  warning: (msg: string, description?: string, timeout = 2800) =>
    pushToast('warning', msg, description, timeout),
  error: (msg: string, description?: string, timeout = 3600) =>
    pushToast('error', msg, description, timeout),
};

function ToastIcon({ type }: { type?: string }) {
  if (type === 'success') return <CheckCircle2 className="h-4 w-4 text-success shrink-0" />;
  if (type === 'warning') return <AlertTriangle className="h-4 w-4 text-warning shrink-0" />;
  if (type === 'error') return <XCircle className="h-4 w-4 text-danger shrink-0" />;
  return <Info className="h-4 w-4 text-accent shrink-0" />;
}

const ToastList: React.FC = () => {
  const { toasts } = BaseToast.useToastManager();
  return (
    <BaseToast.Portal>
      <BaseToast.Viewport className="fixed top-12 left-1/2 z-[1800] flex -translate-x-1/2 flex-col items-center gap-2 pointer-events-none w-max max-w-[92vw]">
        {toasts.map((item) => (
          <BaseToast.Root
            key={item.id}
            toast={item}
            className={cn(
              'luma-glass-popover pointer-events-auto flex items-center gap-2.5 rounded-[10px] border border-strong px-3.5 py-2 text-[12.5px] font-medium text-ink',
              'transition-[opacity,transform] duration-180 ease-[var(--luma-ease)]',
              'data-[starting-style]:opacity-0 data-[starting-style]:-translate-y-2 data-[starting-style]:scale-95',
              'data-[ending-style]:opacity-0 data-[ending-style]:-translate-y-1 data-[ending-style]:scale-95'
            )}
          >
            <ToastIcon type={item.type} />
            <div className="min-w-0">
              {item.title && <BaseToast.Title className="leading-snug">{item.title}</BaseToast.Title>}
              {item.description && (
                <BaseToast.Description className="text-[11.5px] font-normal text-ink-secondary mt-0.5">
                  {item.description}
                </BaseToast.Description>
              )}
            </div>
            <BaseToast.Close
              aria-label="关闭通知"
              className="ml-1 inline-flex h-5 w-5 items-center justify-center rounded-[5px] text-ink-muted hover:bg-hover hover:text-ink cursor-pointer"
            >
              <X className="h-3 w-3" />
            </BaseToast.Close>
          </BaseToast.Root>
        ))}
      </BaseToast.Viewport>
    </BaseToast.Portal>
  );
};

export const ToastProvider: React.FC<{ children: React.ReactNode }> = ({ children }) => (
  <BaseToast.Provider toastManager={toastManager} limit={3} timeout={2400}>
    {children}
    <ToastList />
  </BaseToast.Provider>
);
