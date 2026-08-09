import * as DropdownMenuPrimitive from "@radix-ui/react-dropdown-menu";
import type { ReactElement, ReactNode } from "react";

export function DropdownMenu({
  trigger,
  label,
  children,
  contentClassName,
  align = "end",
}: {
  trigger: ReactElement;
  label: string;
  children: ReactNode;
  contentClassName: string;
  align?: "start" | "center" | "end";
}) {
  return (
    <DropdownMenuPrimitive.Root>
      <DropdownMenuPrimitive.Trigger asChild>
        {trigger}
      </DropdownMenuPrimitive.Trigger>
      <DropdownMenuPrimitive.Portal>
        <DropdownMenuPrimitive.Content
          className={contentClassName}
          aria-label={label}
          align={align}
          sideOffset={7}
          collisionPadding={8}
        >
          {children}
        </DropdownMenuPrimitive.Content>
      </DropdownMenuPrimitive.Portal>
    </DropdownMenuPrimitive.Root>
  );
}

export function DropdownMenuLabel({
  children,
  className,
}: {
  children: ReactNode;
  className?: string;
}) {
  return (
    <DropdownMenuPrimitive.Label className={className}>
      {children}
    </DropdownMenuPrimitive.Label>
  );
}

export function DropdownMenuItem({
  children,
  className,
  disabled = false,
  onSelect,
}: {
  children: ReactNode;
  className?: string;
  disabled?: boolean;
  onSelect?(): void;
}) {
  return (
    <DropdownMenuPrimitive.Item
      className={className}
      disabled={disabled}
      onSelect={onSelect}
    >
      {children}
    </DropdownMenuPrimitive.Item>
  );
}

export function DropdownMenuSeparator({
  className,
}: {
  className?: string;
}) {
  return <DropdownMenuPrimitive.Separator className={className} />;
}
