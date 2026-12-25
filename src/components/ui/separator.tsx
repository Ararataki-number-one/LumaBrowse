import * as React from 'react';
import { Separator as BaseSeparator } from '@base-ui/react/separator';
import { cn } from '../../lib/cn';

export interface SeparatorProps {
  orientation?: 'horizontal' | 'vertical';
  className?: string;
}

export const Separator: React.FC<SeparatorProps> = ({
  orientation = 'horizontal',
  className,
}) => (
  <BaseSeparator
    orientation={orientation}
    className={cn(
      'shrink-0 bg-hairline',
      orientation === 'horizontal' ? 'h-px w-full' : 'w-px h-4',
      className
    )}
  />
);
