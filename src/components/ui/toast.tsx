import * as React from 'react';
import { Toast as BaseToast } from '@base-ui/react/toast';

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

const ToastList = React.lazy(() => import('./toast-list'));
function Notifications() {
  const { toasts } = BaseToast.useToastManager();
  return toasts.length > 0 ? (
    <React.Suspense fallback={null}>
      <ToastList />
    </React.Suspense>
  ) : null;
}

export const ToastProvider: React.FC<{ children: React.ReactNode }> = ({ children }) => (
  <BaseToast.Provider toastManager={toastManager} limit={3} timeout={2400}>
    {children}
    <Notifications />
  </BaseToast.Provider>
);
