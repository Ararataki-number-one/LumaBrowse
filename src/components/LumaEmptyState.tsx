import React from 'react';
import { cn } from '../lib/cn';
import { Button } from './ui';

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
    data-testid={testId || 'luma-empty-state'}
    className={cn(
      'flex flex-col items-center justify-center text-center mx-auto max-w-[380px]',
      compact ? 'py-7 px-4 gap-2' : 'py-12 px-6 gap-2.5'
    )}
  >
    <div
      aria-hidden="true"
      className={cn(
        'inline-flex items-center justify-center rounded-[12px] bg-subtle border border-hairline text-ink-secondary',
        compact ? 'h-10 w-10' : 'h-12 w-12'
      )}
    >
      {icon}
    </div>
    <div className={cn('font-semibold text-ink tracking-[-0.01em]', compact ? 'text-[13.5px]' : 'text-[14.5px]')}>
      {title}
    </div>
    <div className="text-[12.5px] leading-relaxed text-ink-secondary">{description}</div>
    {(ctaLabel || secondaryLabel) && (
      <div className="mt-1.5 flex flex-wrap items-center justify-center gap-2">
        {ctaLabel && onCta && (
          <Button
            variant="primary"
            size={compact ? 'sm' : 'md'}
            data-testid={ctaTestId}
            onClick={onCta}
          >
            {ctaIcon}
            <span>{ctaLabel}</span>
          </Button>
        )}
        {secondaryLabel && onSecondary && (
          <Button variant="outline" size={compact ? 'sm' : 'md'} onClick={onSecondary}>
            {secondaryIcon}
            <span>{secondaryLabel}</span>
          </Button>
        )}
      </div>
    )}
  </div>
);
