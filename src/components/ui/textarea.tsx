import * as React from 'react';
import { cn } from '../../lib/cn';

export type TextareaProps = React.TextareaHTMLAttributes<HTMLTextAreaElement>;

export const Textarea = React.forwardRef<HTMLTextAreaElement, TextareaProps>(
  ({ className, ...props }, ref) => {
    return (
      <textarea
        ref={ref}
        className={cn(
          'w-full rounded-[8px] bg-subtle px-2.5 py-2 text-[12.5px] leading-relaxed text-ink',
          'placeholder:text-ink-muted border border-hairline',
          'transition-[background-color,border-color,box-shadow] duration-150',
          'hover:border-strong focus:bg-canvas focus:border-accent focus:outline-none focus:ring-2 focus:ring-accent/20',
          'disabled:opacity-50 disabled:cursor-not-allowed resize-y',
          className
        )}
        {...props}
      />
    );
  }
);

Textarea.displayName = 'Textarea';
