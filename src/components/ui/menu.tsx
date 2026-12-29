import * as React from 'react';
import { Menu as BaseMenu } from '@base-ui/react/menu';

import Popup from './menu-popup';
import type { DropdownMenuProps } from './overlayTypes';

export type { DropdownMenuItem, DropdownMenuProps } from './overlayTypes';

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
