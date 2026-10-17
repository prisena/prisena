import * as DropdownMenuPrimitive from "@radix-ui/react-dropdown-menu";
import {
  createContext,
  Fragment,
  useCallback,
  useContext,
  useEffect,
  useId,
  useRef,
  useState,
  type CSSProperties,
  type ReactNode,
} from "react";
import { WorkbenchIcon } from "../primitives/WorkbenchIcon";
import {
  contextMenuHasActions,
  type ContextMenuEntry,
  type ContextMenuRequest,
} from "./contextMenuModel";
import { installContextMenuEventGuards } from "./contextMenuEvents";

export type ShowContextMenu = (request: ContextMenuRequest) => void;

const ContextMenuContext = createContext<ShowContextMenu | null>(null);

/**
 * The Window's one context menu: upstream's `ContextMenuHandler` over its
 * `Menu` widget (`src/vs/platform/contextview/browser/contextMenuHandler.ts`
 * and `src/vs/base/browser/ui/menu/menu.ts`), drawn by the Radix menu the
 * Shell's dropdowns already use rather than by a second widget.
 *
 * There is one because upstream has one. A request replaces whatever menu is
 * open; the menu closes on Escape, on a pointer press outside it and on
 * running an item; focus then goes back to where the request said. While it
 * is open the rest of the page takes no pointer, as upstream's `blockMouse`
 * block arranges, so nothing under the menu lights up on hover.
 *
 * The provider also stops the WebView's own menu everywhere but in editable
 * text — upstream's `window.ts` stops every `contextmenu` in the workbench —
 * so a right-click on a surface with no menu of its own shows nothing rather
 * than the browser's.
 */
export function ContextMenuProvider({ children }: { children: ReactNode }) {
  const [open, setOpen] = useState<{ id: number; request: ContextMenuRequest } | null>(null);
  const sequence = useRef(0);
  useNativeContextMenuSuppression();
  const show = useCallback<ShowContextMenu>((request) => {
    // Upstream: "Don't render an empty context menu".
    if (!contextMenuHasActions(request.entries)) return;
    sequence.current += 1;
    setOpen({ id: sequence.current, request });
  }, []);
  const close = useCallback(() => setOpen(null), []);
  return (
    <ContextMenuContext.Provider value={show}>
      {children}
      {/* Keyed so a request that replaces an open menu mounts a fresh one,
        * as upstream tears the old context view down before rendering. */}
      {open && <ContextMenuSurface key={open.id} request={open.request} onClose={close} />}
    </ContextMenuContext.Provider>
  );
}

const noContextMenu: ShowContextMenu = () => undefined;

/**
 * Asks the Window to open a menu. Without the provider, such as in an isolated
 * component test, the request is a no-op: there is no Window to draw into, and
 * the surface's own handler has already stopped the native menu.
 */
export function useContextMenu(): ShowContextMenu {
  return useContext(ContextMenuContext) ?? noContextMenu;
}

function useNativeContextMenuSuppression() {
  useEffect(() => {
    if (typeof document === "undefined") return;
    return installContextMenuEventGuards(document);
  }, []);
}

function ContextMenuSurface({
  request,
  onClose,
}: {
  request: ContextMenuRequest;
  onClose(): void;
}) {
  const selectedFirst = useRef(false);
  const descriptionIds = useId();
  const { anchor } = request;
  const anchorStyle: CSSProperties = {
    left: anchor.x,
    top: anchor.y,
    width: anchor.width,
    height: anchor.height,
  };
  return (
    <DropdownMenuPrimitive.Root
      open
      modal
      onOpenChange={(open) => {
        if (!open) onClose();
      }}
    >
      {/* Radix positions a menu against its trigger; upstream positions a
        * context menu against the pointer. This trigger is the pointer — the
        * 2px block `contextview.ts` stands in for it — or the element a
        * keyboard request named, and nobody can see or reach it. */}
      <DropdownMenuPrimitive.Trigger asChild>
        <span className="context-menu-anchor" style={anchorStyle} aria-hidden="true" />
      </DropdownMenuPrimitive.Trigger>
      <DropdownMenuPrimitive.Portal>
        <DropdownMenuPrimitive.Content
          className="context-menu"
          aria-label={request.label}
          aria-labelledby={undefined}
          side="bottom"
          align="start"
          sideOffset={0}
          collisionPadding={8}
          loop
          onFocus={(event) => {
            // Radix gives a fresh menu focus on its container, which is
            // upstream's pointer case (`menu.focus(false)`): nothing is
            // highlighted until the pointer or an arrow key moves. A keyboard
            // request asked for `menu.focus(true)`, so the one time the
            // container itself takes focus, pass it on to the first item.
            if (!request.selectFirst || selectedFirst.current) return;
            if (event.target !== event.currentTarget) return;
            selectedFirst.current = true;
            firstEnabledItem(event.currentTarget)?.focus();
          }}
          onCloseAutoFocus={(event) => {
            // Radix would hand focus to the trigger, which is nothing. Upstream
            // hands it back to where the request said (`focusToReturn`).
            event.preventDefault();
            const target = request.returnFocusTo?.();
            if (target instanceof HTMLElement && target.isConnected) target.focus();
          }}
        >
          <ContextMenuEntries entries={request.entries} descriptionIds={descriptionIds} />
        </DropdownMenuPrimitive.Content>
      </DropdownMenuPrimitive.Portal>
    </DropdownMenuPrimitive.Root>
  );
}

function firstEnabledItem(content: HTMLElement | null): HTMLElement | null {
  return content?.querySelector<HTMLElement>('[role^="menuitem"]:not([data-disabled])') ?? null;
}

/**
 * An action's description is its hover text and, through `aria-describedby`,
 * its accessible description. The text sits in a hidden element beside the
 * item rather than inside it, so it joins neither the item's name nor
 * Radix's typeahead text. A disabled item keeps it: arrow keys pass over
 * that item, as upstream's `focusOnlyEnabledItems` does, but a screen reader
 * browsing the menu still reads why it is disabled.
 */
function ContextMenuEntries({ entries, descriptionIds }: {
  entries: readonly ContextMenuEntry[];
  /** This menu's prefix for description ids; entry ids are unique within a menu. */
  descriptionIds: string;
}) {
  return entries.map((entry, index) => {
    if (entry.kind === "separator") {
      return (
        <DropdownMenuPrimitive.Separator
          key={`separator-${index}`}
          className="context-menu__separator"
        />
      );
    }
    if (entry.kind === "submenu") {
      return (
        <DropdownMenuPrimitive.Sub key={entry.id}>
          <DropdownMenuPrimitive.SubTrigger
            className="context-menu__item"
            disabled={entry.enabled === false}
          >
            <span className="context-menu__label">{entry.label}</span>
            <span className="context-menu__submenu-indicator" aria-hidden="true">
              <WorkbenchIcon name="chevron" />
            </span>
          </DropdownMenuPrimitive.SubTrigger>
          <DropdownMenuPrimitive.Portal>
            {/* Upstream lays a submenu's first item level with its parent item,
              * which means backing up the parent's 4px padding and 1px border. */}
            <DropdownMenuPrimitive.SubContent
              className="context-menu"
              sideOffset={0}
              alignOffset={-5}
              collisionPadding={8}
              loop
            >
              <ContextMenuEntries entries={entry.entries} descriptionIds={descriptionIds} />
            </DropdownMenuPrimitive.SubContent>
          </DropdownMenuPrimitive.Portal>
        </DropdownMenuPrimitive.Sub>
      );
    }
    const descriptionId = entry.description === undefined ? undefined : `${descriptionIds}-${entry.id}`;
    const item = entry.checked !== undefined ? (
      <DropdownMenuPrimitive.CheckboxItem
        className="context-menu__item"
        checked={entry.checked}
        title={entry.description}
        aria-describedby={descriptionId}
        disabled={entry.enabled === false}
        onSelect={() => entry.run()}
      >
        <DropdownMenuPrimitive.ItemIndicator className="context-menu__check">
          <WorkbenchIcon name="check" />
        </DropdownMenuPrimitive.ItemIndicator>
        <span className="context-menu__label">{entry.label}</span>
      </DropdownMenuPrimitive.CheckboxItem>
    ) : (
      <DropdownMenuPrimitive.Item
        className="context-menu__item"
        disabled={entry.enabled === false}
        title={entry.description}
        aria-describedby={descriptionId}
        onSelect={() => entry.run()}
      >
        <span className="context-menu__label">{entry.label}</span>
      </DropdownMenuPrimitive.Item>
    );
    return (
      <Fragment key={entry.id}>
        {item}
        {descriptionId !== undefined && <span id={descriptionId} hidden>{entry.description}</span>}
      </Fragment>
    );
  });
}
