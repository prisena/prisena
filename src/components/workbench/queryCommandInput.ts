import { useEffect, useRef } from "react";
import type { FormatCapabilities } from "../../formats/frontend";
import type { QueryMenuCommand } from "../../generated/wire/types";
import { subscribeQueryMenuCommands } from "../../nativeQueryMenu";
import { measureUiAction } from "../../performance/uiActionPerformance";
import type { InspectionSessionBinding, RunView } from "../../types";
import { keyboardShortcutYield } from "../../workbench/navigationInput";
import {
  decideQueryKey,
  decideQueryMenuCommand,
  queryCommandAvailability,
  queryCommandOfKey,
  runQueryCommand,
} from "../../workbench/queryCommands";
import { inspectionPanelId } from "./PaneNavigation";
import { dismissWorkbenchOverlay, workbenchOverlay } from "./workbenchOverlays";

/** One window's active Tab, and what its commands are carried out with. */
export interface QueryCommandTarget {
  readonly session: InspectionSessionBinding | null;
  readonly openReadersBusy: boolean;
  readonly formatCapabilities: FormatCapabilities;
  /** Show one of a Run Tab's views, as its evidence Tabs do (`WorkspaceActions.selectRunView`). */
  selectRunView(tabId: string, view: RunView): boolean;
}

export interface QueryCommandInput {
  /** A native Query menu command for this window, decided as its key is. */
  menuCommand(command: QueryMenuCommand): void;
  dispose(): void;
}

/**
 * The marker a Run view puts on its own search field, so ⌘F and / find it
 * (#658 Q4): the Plan Map's search today, Profile's Operators and
 * Observations searches with their views.
 */
export const RUN_VIEW_SEARCH_ATTRIBUTE = "data-run-view-search";

/**
 * The window's Query keys (#658), one listener per window, like Back and
 * Forward's. It listens on the window in the bubble phase, after focused
 * editors and the page's own handlers, so a key a component handled (the
 * SQL editor's own ⌘F, the Plan Map's / and ⌘F) stays that component's; the
 * SQL editor binds no ⌘↩ of its own, so ⌘↩ reaches this listener there too.
 * Its open completion list takes the keys as a popover does, and ⌘↩ closes
 * it, so the next ⌘↩ runs (`workbenchOverlays`). Every command acts on this
 * window's active Tab (D3).
 */
export function installQueryCommandInput(
  owner: Document,
  target: () => QueryCommandTarget,
): QueryCommandInput {
  const view = owner.defaultView;
  if (!view) return { menuCommand() {}, dispose() {} };
  let composing = false;
  const carryOut = (command: QueryMenuCommand, current: QueryCommandTarget, event?: Event) => {
    const session = current.session;
    if (!session) return;
    const run = () => runQueryCommand(command, session, current.selectRunView);
    // Measured as the Run and Cancel buttons measure their clicks.
    if (event && (command === "run" || command === "cancelRun")) {
      measureUiAction(command === "run" ? "execute" : "cancel", event, run);
    } else run();
  };
  const onKeyDown = (event: KeyboardEvent) => {
    const command = queryCommandOfKey(event);
    if (command === null) return;
    const overlay = workbenchOverlay(owner);
    const yielded = keyboardShortcutYield(event, { composing, overlayOpen: overlay !== null });
    const current = target();
    if (command === "find") {
      // `/` types itself wherever text is being entered.
      if (yielded !== null || (event.key === "/" && editableTarget(event.target))) return;
      const field = runViewSearchField(owner, current.session);
      if (!field) return;
      event.preventDefault();
      field.focus();
      return;
    }
    const decision = decideQueryKey(
      command, yielded, queryCommandAvailability(current, current.formatCapabilities), overlay,
    );
    if (decision.preventDefault) event.preventDefault();
    if (decision.dismissOverlay) dismissWorkbenchOverlay(owner);
    if (decision.command) carryOut(decision.command, current, event);
  };
  const beginComposition = () => { composing = true; };
  const endComposition = () => { composing = false; };
  view.addEventListener("keydown", onKeyDown);
  view.addEventListener("compositionstart", beginComposition, true);
  view.addEventListener("compositionend", endComposition, true);
  view.addEventListener("blur", endComposition);
  return {
    menuCommand(command) {
      const current = target();
      const decision = decideQueryMenuCommand(
        command,
        { overlay: workbenchOverlay(owner), composing },
        queryCommandAvailability(current, current.formatCapabilities),
      );
      if (decision.dismissOverlay) dismissWorkbenchOverlay(owner);
      if (decision.command) carryOut(decision.command, current);
    },
    dispose() {
      view.removeEventListener("keydown", onKeyDown);
      view.removeEventListener("compositionstart", beginComposition, true);
      view.removeEventListener("compositionend", endComposition, true);
      view.removeEventListener("blur", endComposition);
    },
  };
}

/** The window's Query keys and its share of the native Query menu, for one Workbench. */
export function useQueryCommandInput(target: QueryCommandTarget): void {
  const current = useRef(target);
  current.current = target;
  useEffect(() => {
    const input = installQueryCommandInput(document, () => current.current);
    const unsubscribe = subscribeQueryMenuCommands((command) => input.menuCommand(command));
    return () => {
      unsubscribe();
      input.dispose();
    };
  }, []);
}

/**
 * The current Run view's own search, in the active Run Tab's panel. A page
 * with two views side by side (a Plan Phase Pair) marks a search in each;
 * the one around the focus wins, else the first.
 */
export function runViewSearchField(
  owner: Document,
  session: Pick<InspectionSessionBinding, "tab" | "route"> | null,
): HTMLElement | null {
  if (!session || session.tab.kind !== "run" || session.route.root !== "run") return null;
  const panel = owner.getElementById(inspectionPanelId(session.tab.tabId));
  if (!panel) return null;
  const fields = [...panel.querySelectorAll<HTMLElement>(`[${RUN_VIEW_SEARCH_ATTRIBUTE}]`)].filter((field) => (
    !field.closest('[hidden], [aria-hidden="true"], [inert]')
    && !(field as HTMLInputElement).disabled
  ));
  if (fields.length === 0) return null;
  for (let node = owner.activeElement; node && panel.contains(node); node = node.parentElement) {
    const scope = node;
    const near = fields.find((field) => scope.contains(field));
    if (near) return near;
  }
  return fields[0] ?? null;
}

const NON_TEXT_INPUTS = new Set(["button", "checkbox", "color", "file", "image", "radio", "range", "reset", "submit"]);

/** Text is being entered there, so a plain `/` is typed rather than taken. */
function editableTarget(target: EventTarget | null): boolean {
  const element = target as HTMLElement | null;
  if (!element || typeof element.closest !== "function") return false;
  if (element.isContentEditable || element.closest('[contenteditable]:not([contenteditable="false"])')) return true;
  if (element.tagName === "TEXTAREA" || element.tagName === "SELECT") return true;
  return element.tagName === "INPUT" && !NON_TEXT_INPUTS.has((element as HTMLInputElement).type);
}
