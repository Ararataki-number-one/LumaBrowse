import { useEffect, useRef, useState } from 'react';
import { api, isTauriRuntime } from '../../api/client';
import { toast } from '../../components/ui';

type CopyTarget = 'node' | 'uri';
type CopyTimers = Partial<Record<CopyTarget, number>>;

export function usePairingCopy() {
  const [copiedNodeId, setCopiedNodeId] = useState(false);
  const [copiedUri, setCopiedUri] = useState(false);
  const timers = useRef<CopyTimers | null>(null);

  useEffect(() => {
    const pending: CopyTimers = {};
    timers.current = pending;
    return () => {
      timers.current = null;
      window.clearTimeout(pending.node);
      window.clearTimeout(pending.uri);
    };
  }, []);

  const handleCopyText = async (text: string, which: CopyTarget, okMsg: string) => {
    if (!text) return;
    try {
      if (isTauriRuntime()) {
        await api.copyToClipboard(text);
      } else if (navigator.clipboard) {
        await navigator.clipboard.writeText(text);
      }
      const pending = timers.current;
      if (pending) {
        const setCopied = which === 'node' ? setCopiedNodeId : setCopiedUri;
        window.clearTimeout(pending[which]);
        setCopied(true);
        pending[which] = window.setTimeout(() => setCopied(false), 1600);
      }
      toast.success(okMsg);
    } catch (e) {
      toast.error(String(e));
    }
  };
  return { copiedNodeId, copiedUri, handleCopyText };
}
