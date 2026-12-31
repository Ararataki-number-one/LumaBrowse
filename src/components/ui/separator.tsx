import type { FC } from 'react';
import { cn } from '../../lib/cn';

export interface SeparatorProps {
  orientation?: 'horizontal' | 'vertical';
  className?: string;
}

export const Separator: FC<SeparatorProps> = ({ orientation = 'horizontal', className }) => (
  <div role="separator" aria-orientation={orientation} data-orientation={orientation}
    className={cn('shrink-0 bg-hairline', orientation === 'horizontal' ? 'h-px w-full' : 'w-px h-4', className)} />
);
