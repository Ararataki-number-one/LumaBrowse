import React from 'react';
import { Button, Space } from 'antd';

export interface LumaEmptyStateProps {
  icon: React.ReactNode;
  title: string;
  description: string;
  ctaLabel?: string;
  ctaIcon?: React.ReactNode;
  onCta?: () => void;
  ctaTestId?: string;
  secondaryLabel?: string;
  secondaryIcon?: React.ReactNode;
  onSecondary?: () => void;
  testId?: string;
  compact?: boolean;
}

export const LumaEmptyState: React.FC<LumaEmptyStateProps> = ({
  icon,
  title,
  description,
  ctaLabel,
  ctaIcon,
  onCta,
  ctaTestId,
  secondaryLabel,
  secondaryIcon,
  onSecondary,
  testId,
  compact = false,
}) => (
  <div
    className={`luma-empty-card${compact ? ' compact' : ''}`}
    data-testid={testId || 'luma-empty-state'}
  >
    <div className="luma-empty-icon" aria-hidden="true">
      {icon}
    </div>
    <div className="luma-empty-title">{title}</div>
    <div className="luma-empty-desc">{description}</div>
    {(ctaLabel || secondaryLabel) && (
      <Space size={8} wrap style={{ justifyContent: 'center', marginTop: 4 }}>
        {ctaLabel && onCta && (
          <Button
            type="primary"
            size={compact ? 'small' : 'middle'}
            icon={ctaIcon}
            data-testid={ctaTestId}
            onClick={onCta}
          >
            {ctaLabel}
          </Button>
        )}
        {secondaryLabel && onSecondary && (
          <Button
            size={compact ? 'small' : 'middle'}
            icon={secondaryIcon}
            onClick={onSecondary}
          >
            {secondaryLabel}
          </Button>
        )}
      </Space>
    )}
  </div>
);
