import React from 'react';

export const RouteSkeleton: React.FC = () => (
  <div
    data-testid="route-skeleton"
    aria-busy="true"
    className="flex flex-1 flex-col gap-3 p-5 animate-pulse"
  >
    <div className="grid grid-cols-4 gap-3">
      <div className="h-16 rounded-[10px] bg-subtle" />
      <div className="h-16 rounded-[10px] bg-subtle" />
      <div className="h-16 rounded-[10px] bg-subtle" />
      <div className="h-16 rounded-[10px] bg-subtle" />
    </div>
    <div className="flex items-center gap-2">
      <div className="h-8 w-28 rounded-[8px] bg-subtle" />
      <div className="h-8 w-52 rounded-[8px] bg-subtle" />
      <div className="h-8 w-32 rounded-[8px] bg-subtle" />
    </div>
    <div className="flex flex-col gap-2">
      <div className="h-9 rounded-[8px] bg-subtle" />
      <div className="h-12 rounded-[8px] bg-subtle/80" />
      <div className="h-12 rounded-[8px] bg-subtle/60" />
      <div className="h-12 rounded-[8px] bg-subtle/40" />
    </div>
  </div>
);
