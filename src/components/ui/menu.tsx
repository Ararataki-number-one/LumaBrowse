import * as React from 'react';
import { Menu as BaseMenu } from '@base-ui/react/menu';

import Popup from './menu-popup';

export interface DropdownMenuItem {
  key: string;
  type?: 'item' | 'divider' | 'label';
  label?: React.ReactNode;
  icon?: React.ReactNode;
  danger?: boolean;
  disabled?: boolean;
  shortcut?: string;
  onClick?: () => void;
  'data-testid'?: string;
}

export interface DropdownMenuProps {
  defaultOpen?: boolean;
  trigger: React.ReactElement;
  items: DropdownMenuItem[];
  align?: 'start' | 'center' | 'end';
  side?: 'top' | 'bottom' | 'left' | 'right';
  sideOffset?: number;
  className?: string;
  open?: boolean;
  onOpenChange?: (open: boolean) => void;
}

export const DropdownMenu: React.FC<DropdownMenuProps> = ({
  trigger,
  items,
  align = 'end',
  side = 'bottom',
  sideOffset = 5,
  className,
  open,
  onOpenChange,
  defaultOpen,
}) => {
  return (
    <BaseMenu.Root defaultOpen={defaultOpen} open={open} onOpenChange={onOpenChange}>
      <BaseMenu.Trigger render={trigger} />
      <BaseMenu.Portal>
        <Popup align={align} side={side} sideOffset={sideOffset} className={className} items={items} />
      </BaseMenu.Portal>
    </BaseMenu.Root>
  );
};
