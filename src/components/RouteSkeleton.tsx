import React from 'react';

export const RouteSkeleton: React.FC = () => (
  <div className="luma-route-skeleton" data-testid="route-skeleton" aria-busy="true">
    <div className="luma-skel-kpi-row">
      <div className="luma-skel-block" style={{ height: 64 }} />
      <div className="luma-skel-block" style={{ height: 64 }} />
      <div className="luma-skel-block" style={{ height: 64 }} />
      <div className="luma-skel-block" style={{ height: 64 }} />
    </div>
    <div className="luma-skel-toolbar">
      <div className="luma-skel-block" style={{ width: 112, height: 32 }} />
      <div className="luma-skel-block" style={{ width: 210, height: 32 }} />
      <div className="luma-skel-block" style={{ width: 120, height: 32 }} />
    </div>
    <div className="luma-skel-table">
      <div className="luma-skel-block" style={{ height: 38, borderRadius: 8 }} />
      <div className="luma-skel-block" style={{ height: 48, borderRadius: 8 }} />
      <div className="luma-skel-block" style={{ height: 48, borderRadius: 8 }} />
      <div className="luma-skel-block" style={{ height: 48, borderRadius: 8 }} />
      <div className="luma-skel-block" style={{ height: 48, borderRadius: 8 }} />
    </div>
  </div>
);
