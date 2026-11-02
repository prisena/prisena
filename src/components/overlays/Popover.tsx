import * as PopoverPrimitive from "@radix-ui/react-popover";
import type { FocusEventHandler, ReactElement, ReactNode, RefObject } from "react";

/**
 * The Action-plane popover, and the only module that names Radix.
 *
 * The seam exists so a Radix upgrade, a portal change, or a collision-padding
 * decision lands in one file. That only holds while it is wide enough to be
 * worth using: the Command Center and the structural quick-navigation both
 * reached past an earlier, narrower version of this component and imported
 * Radix directly, which is how two popovers ended up with their own offsets
 * and their own focus handling.
 *
 * So the surface below covers what those callers actually need — controlled
 * open state, modality, and focus handoff — expressed as this module's own
 * contract rather than as Radix event objects.
 */
export function Popover({
  trigger,
  anchor,
  children,
  contentClassName,
  ariaLabel,
  ariaLabelledBy,
  ariaDescribedBy,
  open,
  onOpenChange,
  modal = false,
  side = "bottom",
  align = "end",
  sideOffset = 7,
  collisionPadding = 8,
  avoidCollisions = true,
  initialFocusRef,
  onFocusCapture,
  onClosed,
}: {
  trigger: ReactElement;
  /**
   * Positions the content against this element instead of the trigger — for a
   * surface that belongs to the Window rather than to the control that opened
   * it. The trigger keeps its own role and its `data-state`.
   */
  anchor?: ReactElement;
  children: ReactNode;
  contentClassName: string;
  ariaDescribedBy?: string;
  /** Omit both to let the popover manage its own open state. */
  open?: boolean;
  onOpenChange?(open: boolean): void;
  /** Takes the page inert while open. For popovers that own the keyboard. */
  modal?: boolean;
  side?: "top" | "bottom";
  align?: "start" | "center" | "end";
  sideOffset?: number;
  collisionPadding?: number;
  /** Off for a placement that is the point, not a preference. */
  avoidCollisions?: boolean;
  /**
   * Focused on open instead of the content's first tabbable element — for a
   * popover that opens onto a search field rather than onto a list.
   */
  initialFocusRef?: RefObject<HTMLElement | null>;
  /** A content owner may keep focus visible inside its own scroll viewport. */
  onFocusCapture?: FocusEventHandler<HTMLDivElement>;
  /** Runs as the popover closes, for callers that reset their own state. */
  onClosed?(): void;
} & (
  | { ariaLabel: string; ariaLabelledBy?: never }
  | { ariaLabel?: never; ariaLabelledBy: string }
)) {
  return (
    <PopoverPrimitive.Root
      open={open}
      onOpenChange={onOpenChange}
      modal={modal}
    >
      <PopoverPrimitive.Trigger asChild>
        {trigger}
      </PopoverPrimitive.Trigger>
      {anchor ? (
        <PopoverPrimitive.Anchor asChild>
          {anchor}
        </PopoverPrimitive.Anchor>
      ) : null}
      <PopoverPrimitive.Portal>
        <PopoverPrimitive.Content
          className={contentClassName}
          aria-label={ariaLabel}
          aria-labelledby={ariaLabelledBy}
          aria-describedby={ariaDescribedBy}
          role="dialog"
          onFocusCapture={onFocusCapture}
          side={side}
          align={align}
          sideOffset={sideOffset}
          collisionPadding={collisionPadding}
          avoidCollisions={avoidCollisions}
          onOpenAutoFocus={initialFocusRef && ((event) => {
            // Radix would focus the first tabbable child. These popovers open
            // onto a query field that is not always first in the DOM.
            event.preventDefault();
            initialFocusRef.current?.focus();
          })}
          onCloseAutoFocus={onClosed && (() => onClosed())}
        >
          {children}
        </PopoverPrimitive.Content>
      </PopoverPrimitive.Portal>
    </PopoverPrimitive.Root>
  );
}
