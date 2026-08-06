import * as PopoverPrimitive from "@radix-ui/react-popover";
import type { ReactElement, ReactNode } from "react";

export function Popover({
  trigger,
  children,
  contentClassName,
  ariaLabel,
}: {
  trigger: ReactElement;
  children: ReactNode;
  contentClassName: string;
  ariaLabel: string;
}) {
  return (
    <PopoverPrimitive.Root>
      <PopoverPrimitive.Trigger asChild>
        {trigger}
      </PopoverPrimitive.Trigger>
      <PopoverPrimitive.Portal>
        <PopoverPrimitive.Content
          className={contentClassName}
          aria-label={ariaLabel}
          role="dialog"
          align="end"
          sideOffset={7}
          collisionPadding={8}
        >
          {children}
        </PopoverPrimitive.Content>
      </PopoverPrimitive.Portal>
    </PopoverPrimitive.Root>
  );
}
