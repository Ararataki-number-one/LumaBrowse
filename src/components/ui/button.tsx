import * as React from 'react';
import { cva, type VariantProps } from 'class-variance-authority';
import { Loader2 } from 'lucide-react';
import { cn } from '../../lib/cn';

export const buttonVariants = cva(
  [
    'inline-flex items-center justify-center gap-1.5 whitespace-nowrap rounded-[8px] text-[12.5px] font-medium',
    'transition-[background-color,border-color,color,box-shadow,transform] duration-150 ease-[var(--luma-ease)]',
    'select-none cursor-pointer active:scale-[0.98]',
    'disabled:pointer-events-none disabled:opacity-100 disabled:bg-subtle disabled:text-ink-muted disabled:border-hairline disabled:shadow-none',
    'focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-accent',
    '[&_svg]:pointer-events-none [&_svg]:shrink-0',
  ].join(' '),
  {
    variants: {
      variant: {
        primary:
          'bg-cta text-cta-fg border border-transparent shadow-[var(--luma-inset-highlight)] hover:bg-cta-hover',
        accent:
          'bg-accent text-accent-fg border border-transparent hover:brightness-110',
        soft:
          'bg-accent-soft text-accent border border-accent/30 hover:bg-accent/18',
        secondary:
          'bg-subtle text-ink border border-hairline hover:bg-hover hover:border-strong',
        outline:
          'bg-canvas text-ink border border-strong hover:bg-subtle',
        ghost:
          'bg-transparent text-ink-secondary border border-transparent hover:bg-hover hover:text-ink',
        danger:
          'bg-danger text-white border border-transparent hover:brightness-110',
        'danger-outline':
          'bg-transparent text-danger border border-danger/30 hover:bg-danger-soft hover:border-danger/50',
      },
      size: {
        xs: 'h-6 px-2 text-[11.5px] rounded-[6px]',
        sm: 'h-7 px-2.5 text-[12px] rounded-[7px]',
        md: 'h-8 px-3 text-[12.5px] rounded-[8px]',
        lg: 'h-9 px-3.5 text-[13px] rounded-[9px]',
        icon: 'h-8 w-8 p-0 rounded-[8px]',
        'icon-sm': 'h-7 w-7 p-0 rounded-[7px]',
        'icon-xs': 'h-6 w-6 p-0 rounded-[6px]',
      },
    },
    defaultVariants: {
      variant: 'outline',
      size: 'md',
    },
  }
);

export interface ButtonProps
  extends React.ButtonHTMLAttributes<HTMLButtonElement>,
    VariantProps<typeof buttonVariants> {
  loading?: boolean;
}

export const Button = React.forwardRef<HTMLButtonElement, ButtonProps>(
  ({ className, variant, size, loading, disabled, children, type = 'button', ...props }, ref) => {
    return (
      <button
        ref={ref}
        type={type}
        disabled={disabled || loading}
        className={cn(buttonVariants({ variant, size }), className)}
        {...props}
      >
        {loading && <Loader2 className="h-3.5 w-3.5 animate-spin" aria-hidden="true" />}
        {children}
      </button>
    );
  }
);

Button.displayName = 'Button';
