// Supersede older responses for the same local mutation.
export function revisions<K>() {
  const active = new Map<K, symbol>();
  return (id: K) => {
    const ticket = Symbol();
    active.set(id, ticket);
    return () => {
      if (active.get(id) !== ticket) return false;
      active.delete(id);
      return true;
    };
  };
}
