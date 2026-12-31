import type * as React from 'react';

export interface DialogProps {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  title?: React.ReactNode;
  description?: React.ReactNode;
  footer?: React.ReactNode;
  children?: React.ReactNode;
  width?: number | string;
  className?: string;
  bodyClassName?: string;
  hideCloseButton?: boolean;
  hideHeader?: boolean;
  'data-testid'?: string;
  closeTestId?: string;
  alignTop?: boolean;
}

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

export interface PopoverProps {
  open?: boolean;
  onOpenChange?: (open: boolean) => void;
  trigger: React.ReactElement;
  content: React.ReactNode;
  side?: 'top' | 'bottom' | 'left' | 'right';
  align?: 'start' | 'center' | 'end';
  sideOffset?: number;
  className?: string;
  'data-testid'?: string;
}

export interface SelectOption {
  value: string;
  label: React.ReactNode;
  textLabel?: string;
  disabled?: boolean;
}

export interface SelectProps {
  defaultOpen?: boolean;
  value?: string | null;
  onValueChange: (value: string | null) => void;
  options: SelectOption[];
  placeholder?: string;
  size?: 'sm' | 'md';
  allowClear?: boolean;
  disabled?: boolean;
  className?: string;
  popupClassName?: string;
  'aria-label'?: string;
  'data-testid'?: string;
}

export interface TooltipProps {
  content?: React.ReactNode;
  side?: 'top' | 'bottom' | 'left' | 'right';
  align?: 'start' | 'center' | 'end';
  sideOffset?: number;
  disabled?: boolean;
  children: React.ReactElement;
  className?: string;
}

export interface Notice {
  id: string;
  title: string;
  description?: string;
  type: 'success' | 'info' | 'warning' | 'error';
  timeout: number;
}
