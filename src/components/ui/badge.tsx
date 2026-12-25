import * as React from 'react';
import { cva, type VariantProps } from 'class-variance-authority';
import { cn } from '../../lib/cn';

export const badgeVariants = cva(
  'inline-flex items-center gap-1 rounded-[6px] px-1.5 py-0.5 text-[11px] font-medium leading-[1.35] whitespace-nowrap border transition-colors',
  {
    variants: {
      variant: {
        default: 'bg-subtle text-ink-secondary border-hairline',
        accent: 'bg-accent-soft text-accent border-accent/25',
        success: 'bg-success-soft text-success border-success/25',
        warning: 'bg-warning-soft text-warning border-warning/25',
        danger: 'bg-danger-soft text-danger border-danger/25',
        outline: 'bg-transparent text-ink-secondary border-strong',
        solid: 'bg-cta text-cta-fg border-transparent',
      },
    },
    defaultVariants: {
      variant: 'default',
    },
  }
);

export interface BadgeProps
  extends React.HTMLAttributes<HTMLSpanElement>,
    VariantProps<typeof badgeVariants> {}

export const Badge: React.FC<BadgeProps> = ({ className, variant, ...props }) => (
  <span className={cn(badgeVariants({ variant }), className)} {...props} />
);
