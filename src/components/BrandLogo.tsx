import React from 'react';
import { Plus, Wifi } from 'lucide-react';
import type { FingerprintConfig } from '../api/types';
import { COUNTRY_NAMES } from '../theme/tokens';
import { Tooltip } from './ui';

export const BrandLogo: React.FC<{ size?: number }> = ({ size = 26 }) => (
  <svg
    width={size}
    height={size}
    viewBox="0 0 32 32"
    fill="none"
    xmlns="http://www.w3.org/2000/svg"
    aria-hidden="true"
  >
    <defs>
      <linearGradient id="lumaWingA" x1="3" y1="4" x2="29" y2="28" gradientUnits="userSpaceOnUse">
        <stop offset="0%" stopColor="#1684ff" />
        <stop offset="100%" stopColor="#06b6d4" />
      </linearGradient>
      <linearGradient id="lumaWingB" x1="6" y1="24" x2="28" y2="8" gradientUnits="userSpaceOnUse">
        <stop offset="0%" stopColor="#1d4ed8" />
        <stop offset="100%" stopColor="#38bdf8" />
      </linearGradient>
    </defs>
    <rect x="2" y="2" width="28" height="28" rx="8" fill="url(#lumaWingA)" fillOpacity="0.12" />
    <path
      d="M7 22.5L15.4 6.5C15.9 5.5 17.3 5.5 17.8 6.5L25.5 21.5C26 22.4 25.3 23.5 24.3 23.5H18.8L16.5 18.6L13.1 23.5H8.2C7.2 23.5 6.5 22.4 7 22.5Z"
      fill="url(#lumaWingA)"
    />
    <path
      d="M11.8 23.5L16.6 14.3L21.2 23.5H17.6L16.6 21.2L15.2 23.5H11.8Z"
      fill="url(#lumaWingB)"
    />
  </svg>
);

export const OsIcon: React.FC<{ os: FingerprintConfig['os']; size?: number }> = ({
  os,
  size = 14,
}) => {
  switch (os) {
    case 'macos':
    case 'ios':
      return (
        <svg width={size} height={size} viewBox="0 0 24 24" fill="currentColor" aria-label={os}>
          <path d="M18.71 19.5c-.83 1.24-1.71 2.45-3.05 2.47-1.34.03-1.77-.79-3.29-.79-1.53 0-2 .77-3.27.82-1.31.05-2.3-1.32-3.14-2.53C4.25 17 2.94 12.45 4.7 9.39c.87-1.52 2.43-2.48 4.12-2.51 1.28-.02 2.5.87 3.29.87.78 0 2.26-1.07 3.81-.91.65.03 2.47.26 3.64 1.98-.09.06-2.17 1.28-2.15 3.81.03 3.02 2.65 4.03 2.68 4.04-.03.07-.42 1.44-1.38 2.83M15.97 6.33c.64-.78 1.08-1.86.96-2.94-.93.04-2.06.62-2.72 1.4-.58.68-1.1 1.79-.96 2.84 1.04.08 2.09-.52 2.72-1.3z" />
        </svg>
      );
    case 'linux':
      return (
        <svg width={size} height={size} viewBox="0 0 24 24" fill="currentColor" aria-label="Linux">
          <path d="M12 2a4 4 0 0 0-4 4v3.2C6.4 10.7 5.5 13 5.5 15.5c0 2.6 1.5 4.7 3.7 5.6.5.2 1.1.4 2.8.4s2.3-.2 2.8-.4c2.2-.9 3.7-3 3.7-5.6 0-2.5-.9-4.8-2.5-6.3V6a4 4 0 0 0-4-4zm-1.4 4.4a.9.9 0 1 1 0 1.8.9.9 0 0 1 0-1.8zm2.8 0a.9.9 0 1 1 0 1.8.9.9 0 0 1 0-1.8zM12 10.2c1.2 0 2.2.7 2.2 1.4 0 .8-1 1.4-2.2 1.4s-2.2-.6-2.2-1.4c0-.7 1-1.4 2.2-1.4z" />
        </svg>
      );
    case 'android':
      return (
        <svg width={size} height={size} viewBox="0 0 24 24" fill="#22c55e" aria-label="Android">
          <path d="M17.6 9.48l1.43-2.49a.5.5 0 1 0-.86-.5l-1.45 2.52A8.1 8.1 0 0 0 12 7.8c-1.7 0-3.28.45-4.72 1.21L5.83 6.49a.5.5 0 1 0-.86.5L6.4 9.48A7.46 7.46 0 0 0 4 15h16a7.46 7.46 0 0 0-2.4-5.52zM9.2 12.6a.9.9 0 1 1 0-1.8.9.9 0 0 1 0 1.8zm5.6 0a.9.9 0 1 1 0-1.8.9.9 0 0 1 0 1.8zM5 16v3.5A1.5 1.5 0 0 0 6.5 21h11a1.5 1.5 0 0 0 1.5-1.5V16H5z" />
        </svg>
      );
    default:
      return (
        <svg width={size} height={size} viewBox="0 0 24 24" fill="#1684ff" aria-label="Windows">
          <path d="M3 4.6L10.8 3.5V11H3V4.6ZM11.9 3.35L21 2V11H11.9V3.35ZM3 12.1H10.8V19.6L3 18.5V12.1ZM11.9 12.1H21V21.1L11.9 19.75V12.1Z" />
        </svg>
      );
  }
};

export const CountryFlagCircle: React.FC<{ code?: string; size?: number }> = ({
  code,
  size = 16,
}) => {
  const c = (code || '').toUpperCase();
  const clipId = `flag-clip-${c || 'xx'}-${size}`;

  const renderFlag = () => {
    switch (c) {
      case 'JP':
        return (
          <>
            <rect width="20" height="20" fill="#ffffff" />
            <circle cx="10" cy="10" r="4.8" fill="#bc002d" />
          </>
        );
      case 'US':
        return (
          <>
            <rect width="20" height="20" fill="#ffffff" />
            <rect y="0" width="20" height="2.8" fill="#d92d20" />
            <rect y="5.6" width="20" height="2.8" fill="#d92d20" />
            <rect y="11.2" width="20" height="2.8" fill="#d92d20" />
            <rect y="16.8" width="20" height="3.2" fill="#d92d20" />
            <rect width="10.5" height="10.5" fill="#1d4ed8" />
          </>
        );
      case 'GB':
        return (
          <>
            <rect width="20" height="20" fill="#1d4ed8" />
            <path d="M0 0L20 20M20 0L0 20" stroke="#ffffff" strokeWidth="3.2" />
            <path d="M0 0L20 20M20 0L0 20" stroke="#dc2626" strokeWidth="1.4" />
            <path d="M10 0V20M0 10H20" stroke="#ffffff" strokeWidth="4.6" />
            <path d="M10 0V20M0 10H20" stroke="#dc2626" strokeWidth="2.4" />
          </>
        );
      case 'DE':
        return (
          <>
            <rect y="0" width="20" height="6.7" fill="#111827" />
            <rect y="6.7" width="20" height="6.6" fill="#dc2626" />
            <rect y="13.3" width="20" height="6.7" fill="#facc15" />
          </>
        );
      case 'FR':
        return (
          <>
            <rect x="0" width="6.7" height="20" fill="#1d4ed8" />
            <rect x="6.7" width="6.6" height="20" fill="#ffffff" />
            <rect x="13.3" width="6.7" height="20" fill="#dc2626" />
          </>
        );
      case 'NL':
        return (
          <>
            <rect y="0" width="20" height="6.7" fill="#dc2626" />
            <rect y="6.7" width="20" height="6.6" fill="#ffffff" />
            <rect y="13.3" width="20" height="6.7" fill="#1d4ed8" />
          </>
        );
      case 'SG':
        return (
          <>
            <rect y="0" width="20" height="10" fill="#ef4444" />
            <rect y="10" width="20" height="10" fill="#ffffff" />
            <circle cx="6.5" cy="5.5" r="2.7" fill="#ffffff" />
            <circle cx="7.6" cy="5.5" r="2.3" fill="#ef4444" />
          </>
        );
      case 'HK':
        return (
          <>
            <rect width="20" height="20" fill="#dc2626" />
            <circle cx="10" cy="10" r="3.6" fill="#ffffff" />
            <circle cx="10" cy="10" r="1.4" fill="#dc2626" />
          </>
        );
      case 'CN':
        return (
          <>
            <rect width="20" height="20" fill="#dc2626" />
            <circle cx="6.5" cy="6.8" r="2.5" fill="#facc15" />
          </>
        );
      case 'KR':
        return (
          <>
            <rect width="20" height="20" fill="#ffffff" />
            <path d="M10 5.5a4.5 4.5 0 0 1 0 9z" fill="#dc2626" />
            <path d="M10 14.5a4.5 4.5 0 0 1 0-9z" fill="#2563eb" />
          </>
        );
      case 'CA':
        return (
          <>
            <rect x="0" width="5.5" height="20" fill="#dc2626" />
            <rect x="5.5" width="9" height="20" fill="#ffffff" />
            <rect x="14.5" width="5.5" height="20" fill="#dc2626" />
            <circle cx="10" cy="10" r="2.6" fill="#dc2626" />
          </>
        );
      case 'AU':
        return (
          <>
            <rect width="20" height="20" fill="#1e3a8a" />
            <rect width="9" height="9" fill="#1d4ed8" />
            <path d="M4.5 0V9M0 4.5H9" stroke="#ffffff" strokeWidth="2.2" />
            <path d="M4.5 0V9M0 4.5H9" stroke="#dc2626" strokeWidth="1.1" />
            <circle cx="14.5" cy="13.5" r="1.6" fill="#ffffff" />
          </>
        );
      default:
        return (
          <>
            <rect width="20" height="20" fill="#e2e8f0" />
            <circle cx="10" cy="10" r="5" fill="#64748b" />
          </>
        );
    }
  };

  return (
    <svg
      width={size}
      height={size}
      viewBox="0 0 20 20"
      style={{
        borderRadius: '50%',
        boxShadow: 'inset 0 0 0 0.75px rgba(15, 23, 42, 0.14)',
        flexShrink: 0,
      }}
      aria-label={COUNTRY_NAMES[c] || c || '地区'}
    >
      <defs>
        <clipPath id={clipId}>
          <circle cx="10" cy="10" r="10" />
        </clipPath>
      </defs>
      <g clipPath={`url(#${clipId})`}>{renderFlag()}</g>
    </svg>
  );
};

interface EnvChainBadgeProps {
  profileId?: number;
  os: FingerprintConfig['os'];
  osVersion: string;
  countryCode: string;
  hasProxy: boolean;
  proxyLabel: string;
  running: boolean;
  proxyHealthy?: 'ok' | 'warn' | 'err' | 'none';
  onQuickProxyClick?: () => void;
  quickProxySlot?: React.ReactNode;
  lightweight?: boolean;
}

export const EnvChainBadge: React.FC<EnvChainBadgeProps> = ({
  profileId,
  os,
  osVersion,
  countryCode,
  hasProxy,
  proxyLabel,
  running,
  proxyHealthy = 'none',
  onQuickProxyClick,
  quickProxySlot,
  lightweight = false,
}) => {
  const linkSvg = running ? (
    <span className="luma-chain-link" aria-hidden="true">
      <svg width="16" height="14" viewBox="0 0 22 16" fill="none">
        <defs>
          <linearGradient id="lumaRainbow1" x1="0" y1="8" x2="22" y2="8" gradientUnits="userSpaceOnUse">
            <stop offset="0%" stopColor="var(--luma-wave-1)" />
            <stop offset="50%" stopColor="var(--luma-wave-2)" />
            <stop offset="100%" stopColor="var(--luma-wave-3)" />
          </linearGradient>
          <linearGradient id="lumaRainbow2" x1="0" y1="8" x2="22" y2="8" gradientUnits="userSpaceOnUse">
            <stop offset="0%" stopColor="var(--luma-wave-2)" />
            <stop offset="50%" stopColor="var(--luma-wave-1)" />
            <stop offset="100%" stopColor="var(--luma-wave-3)" />
          </linearGradient>
        </defs>
        <path
          d="M0 9.5C5.5 3.5 16.5 12.5 22 6.5"
          stroke="url(#lumaRainbow1)"
          strokeWidth="1.6"
          strokeLinecap="round"
          className="luma-wave-dashes"
        />
        <path
          d="M0 6.5C5.5 12.5 16.5 3.5 22 9.5"
          stroke="url(#lumaRainbow2)"
          strokeWidth="1.4"
          strokeLinecap="round"
          opacity="0.85"
          className="luma-wave-dashes"
        />
      </svg>
    </span>
  ) : (
    <span className="luma-chain-link" aria-hidden="true">
      <svg width="16" height="12" viewBox="0 0 18 12" fill="none">
        <line
          x1="1"
          y1="6"
          x2="17"
          y2="6"
          stroke="var(--luma-border-strong)"
          strokeWidth="1.25"
          strokeDasharray="2.5 2.5"
        />
      </svg>
    </span>
  );

  const osTitle = `系统指纹：${os.toUpperCase()} ${osVersion || ''}`;
  const proxyTitle = hasProxy
    ? `代理线路：${proxyLabel}${countryCode ? ` (${COUNTRY_NAMES[countryCode] || countryCode})` : ''}${proxyHealthy === 'err' ? ' · 代理异常' : ''}`
    : '本机网络（自动跟随 Windows 系统代理）';

  const errBadge =
    proxyHealthy === 'err' ? (
      <span
        data-testid={profileId ? `proxy-err-badge-${profileId}` : undefined}
        className="ml-1 inline-flex items-center rounded-[4px] bg-danger-soft border border-danger/35 px-1 py-0 text-[9.5px] font-semibold leading-[15px] text-danger shrink-0"
      >
        异常
      </span>
    ) : null;

  if (lightweight) {
    return (
      <span className={`luma-env-chain${running ? ' running' : ''}`}>
        <span className={`luma-chain-node${running ? ' running-node' : ''}`} title={osTitle}>
          <OsIcon os={os} size={13} />
        </span>
        {linkSvg}
        <span
          className={`luma-chain-node${running ? ' running-node' : ''}${proxyHealthy === 'err' ? ' border-danger/55' : ''}`}
          title={proxyTitle}
        >
          {hasProxy && countryCode ? (
            <CountryFlagCircle code={countryCode} size={15} />
          ) : (
            <Wifi size={13} strokeWidth={1.85} />
          )}
          {proxyHealthy !== 'none' && proxyHealthy !== 'err' && (
            <span className={`luma-chain-dot ${proxyHealthy}`} />
          )}
        </span>
        {errBadge}
        {linkSvg}
        {quickProxySlot ?? (
          <button
            type="button"
            className="luma-chain-node clickable"
            title={running ? '运行中快速热切代理' : '快速分配 / 切换代理 IP'}
            data-testid={profileId ? `quick-proxy-btn-${profileId}` : undefined}
            onClick={(e) => {
              e.stopPropagation();
              onQuickProxyClick?.();
            }}
            aria-label="切换代理"
          >
            <Plus size={12} strokeWidth={2.2} />
          </button>
        )}
      </span>
    );
  }

  return (
    <span className={`luma-env-chain${running ? ' running' : ''}`}>
      <Tooltip content={osTitle}>
        <span className={`luma-chain-node${running ? ' running-node' : ''}`}>
          <OsIcon os={os} size={13} />
        </span>
      </Tooltip>
      {linkSvg}
      <Tooltip content={proxyTitle}>
        <span
          className={`luma-chain-node${running ? ' running-node' : ''}${proxyHealthy === 'err' ? ' border-danger/55' : ''}`}
        >
          {hasProxy && countryCode ? (
            <CountryFlagCircle code={countryCode} size={15} />
          ) : (
            <Wifi size={13} strokeWidth={1.85} />
          )}
          {proxyHealthy !== 'none' && proxyHealthy !== 'err' && (
            <span className={`luma-chain-dot ${proxyHealthy}`} />
          )}
        </span>
      </Tooltip>
      {errBadge}
      {linkSvg}
      {quickProxySlot ?? (
        <Tooltip content={running ? '运行中快速热切代理' : '快速分配 / 切换代理 IP'}>
          <button
            type="button"
            className="luma-chain-node clickable"
            data-testid={profileId ? `quick-proxy-btn-${profileId}` : undefined}
            onClick={(e) => {
              e.stopPropagation();
              onQuickProxyClick?.();
            }}
            aria-label="切换代理"
          >
            <Plus size={12} strokeWidth={2.2} />
          </button>
        </Tooltip>
      )}
    </span>
  );
};
