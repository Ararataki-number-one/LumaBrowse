import { toast } from '../components/ui/toast';

export function reportError(error: unknown) {
  toast.error(String(error));
}

// React and menu dispatchers do not await their event handlers.
export function guardAction<Args extends unknown[]>(action: (...args: Args) => Promise<void>) {
  return (...args: Args) => action(...args).catch(reportError);
}
