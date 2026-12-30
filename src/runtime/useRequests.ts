import { useLayoutEffect, useMemo } from 'react';
import { requestScope } from './lifecycle';

// Use stable scalar dependencies or immutable draft references. Invalidate
// during commit so a late result cannot update a newly selected profile.
export function useRequests(...identity: unknown[]) {
  const scope = useMemo(requestScope, identity);
  useLayoutEffect(() => scope.mount(), [scope]);
  return scope;
}
