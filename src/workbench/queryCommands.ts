import { BUILD_QUERY } from "../buildSelection";
import { formatActionIsRequestable, isRequestableCallability, type FormatCapabilities } from "../formats/frontend";
import type { QueryMenuCommand } from "../generated/wire/types";
import type { InspectionSessionBinding, RunView, WorkspaceTabBinding } from "../types";
import { projectEditorWindowState } from "./editorWindowState";
import { getLeafPaneIds } from "./layoutTree";
import type { KeyboardShortcutYield, ShortcutOverlay } from "./navigationInput";
import { RUN_EVIDENCE_VIEWS, runEvidenceViewAvailable, selectRunEvidenceView } from "./runEvidenceViews";
import { runStateIsPending, sqlDiffersBeyondWhitespace } from "./runRecords";
import { projectWorkspacePanes } from "./workspaceSelectors";
import type { InspectorWorkspaceState } from "./workspaceState";

/**
 * The Query work surface's commands and their keys (#658): one for each
 * entry of the native Query menu, and `find`, the current view's search,
 * which only a key reaches.
 *
 * | Key     | Command   | Where it acts                                          |
 * | ------- | --------- | ------------------------------------------------------ |
 * | ⌘↩      | run       | the editor page, the SQL editor included               |
 * | ⌘.      | cancelRun | the editor page's queued or running Current Run; a     |
 * |         |           | queued or running Run page's Run                       |
 * | ⌘1–⌘3   | results … | a Run page with evidence views                         |
 * | ⌘F, /   | find      | a Run page's current view's own search                 |
 *
 * Keys, buttons and the Query menu are three ways into one action with one
 * scope (D1): each asks `queryCommandAvailability` of the window's active Tab
 * and carries the command out through the Tab's own Session actions. This
 * module decides; `installQueryCommandInput` reads the DOM and the keys.
 */
export type QueryCommand = QueryMenuCommand | "find";

/** Every Query menu entry, in the menu's order. */
export const QUERY_MENU_COMMANDS: readonly QueryMenuCommand[] = Object.freeze([
  "run", "cancelRun", "results", "plan", "profile", "editSql", "useRunSql",
]);

/**
 * The commands with a key, as `aria-keyshortcuts` names it. The application
 * runs on macOS only, so every key is ⌘ (D4).
 */
export const QUERY_COMMAND_KEYS = Object.freeze({
  run: "Meta+Enter",
  cancelRun: "Meta+.",
  results: "Meta+1",
  plan: "Meta+2",
  profile: "Meta+3",
} as const);

export type KeyedQueryCommand = keyof typeof QUERY_COMMAND_KEYS;

type QueryKey = Pick<KeyboardEvent, "key" | "code" | "metaKey" | "ctrlKey" | "altKey" | "shiftKey">;

/**
 * The command a key names, before any rule decides whether it applies. ⌘ is
 * the one modifier, so ⌘P, ⌘,, ⌘O, ⌘⇧O, ⌘⇧N, ⌃- and ⌃⇧- keep their owners;
 * `/` is the one plain key, and Shift may be what types it.
 */
export function queryCommandOfKey(event: QueryKey): QueryCommand | null {
  const key = typeof event.key === "string" ? event.key : "";
  if (key === "/" && !event.metaKey && !event.ctrlKey && !event.altKey) return "find";
  if (!event.metaKey || event.ctrlKey || event.altKey || event.shiftKey) return null;
  if (key === "Enter" || event.code === "Enter" || event.code === "NumpadEnter") return "run";
  if (key === "." || event.code === "Period") return "cancelRun";
  if (key === "1" || event.code === "Digit1" || event.code === "Numpad1") return "results";
  if (key === "2" || event.code === "Digit2" || event.code === "Numpad2") return "plan";
  if (key === "3" || event.code === "Digit3" || event.code === "Numpad3") return "profile";
  if (key.toLowerCase() === "f" || event.code === "KeyF") return "find";
  return null;
}

/** What the commands read of the window's active Tab: its binding but its actions. */
export type QueryCommandSession = Omit<InspectionSessionBinding, "actions">;

export interface QueryCommandSubject {
  /** The active Tab's Session as that Tab shows it; `null` for a Tab without one. */
  readonly session: QueryCommandSession | null;
  /** A source is opening in this window, which holds Run (`query.blockedByOpen`). */
  readonly openReadersBusy: boolean;
}

/** Whether a source Open in these Panes holds the Run button, as the editor page states. */
export function openReadersBusy(panes: readonly { readonly tabs: readonly WorkspaceTabBinding[] }[]): boolean {
  return panes.some((pane) => pane.tabs.some((tab) => tab.kind === "opening"
    && (tab.attempt?.snapshot?.status === "running" || tab.attempt?.snapshot?.status === "canceling")));
}

type QueryProjection = ReturnType<FormatCapabilities["projectQuery"]>;

/** The Query Function the editor page reads, or `null` without one. */
function editorQuery(session: QueryCommandSession, capabilities: FormatCapabilities): QueryProjection | null {
  if (!BUILD_QUERY || session.tab.kind !== "file" || session.route.root !== "query") return null;
  try {
    return (session.producer ? capabilities.forProvider(session.producer) : capabilities)
      .projectQuery(session.tab.targetKind);
  } catch {
    // A target no frontend module presents has no editor page to act on.
    return null;
  }
}

/** The editor page is shown, not its Function's missing or unavailable page. */
function editorPageShown(session: QueryCommandSession, query: QueryProjection): boolean {
  if (query.kind === "notProvided") return false;
  const lost = session.tab.presentation.state === "lost";
  return lost || query.kind !== "function" || isRequestableCallability(query.callability);
}

/**
 * Whether the editor page's Run would start a Run now: the Query Function is
 * requestable for a live Session, nothing outside the editor holds Run (an
 * Open in this window, another read of this Session), no submission waits,
 * no Run of this Session waits or runs, and the draft is not blank.
 */
function editorRunAvailable(subject: QueryCommandSubject, session: QueryCommandSession, query: QueryProjection): boolean {
  if (!formatActionIsRequestable(query) || session.tab.presentation.state === "lost") return false;
  if (subject.openReadersBusy) return false;
  if (session.ui.busy !== null && session.ui.busy !== "query") return false;
  const current = session.query.currentRun;
  if (session.query.submitting || (current !== null && runStateIsPending(current.state))) return false;
  return session.ui.queryDraft.trim().length > 0;
}

/**
 * The Query menu entries the window's active Tab offers now, as its controls
 * show them: a greyed entry is one whose button is absent or disabled (D2).
 */
export function queryCommandAvailability(
  subject: QueryCommandSubject,
  capabilities: FormatCapabilities,
): ReadonlySet<QueryMenuCommand> {
  const available = new Set<QueryMenuCommand>();
  const session = subject.session;
  if (!session) return available;
  const query = editorQuery(session, capabilities);
  if (query !== null && editorPageShown(session, query)) {
    if (editorRunAvailable(subject, session, query)) available.add("run");
    const current = session.query.currentRun;
    if (current !== null && runStateIsPending(current.state) && !session.query.cancelRequested) {
      available.add("cancelRun");
    }
    return available;
  }
  const execution = session.runExecution;
  if (session.tab.kind !== "run" || session.route.root !== "run" || !execution) return available;
  if (runStateIsPending(execution.state) && execution.cancelRequested !== true) available.add("cancelRun");
  for (const view of RUN_EVIDENCE_VIEWS) {
    if (runEvidenceViewAvailable(session, view)) available.add(view);
  }
  available.add("editSql");
  if (sqlDiffersBeyondWhitespace(session.ui.queryDraft, execution.input.sql)) available.add("useRunSql");
  return available;
}

/** What a key decides: whether it keeps its default, dismisses an overlay, runs a command. */
export interface QueryKeyDecision {
  /**
   * The key is the WebView's: its default is prevented, so WKWebView never
   * re-sends it to the native Query menu's accelerator (one owner per key).
   */
  readonly preventDefault: boolean;
  /** Close the open dialog, menu or popover as Escape would. */
  readonly dismissOverlay: boolean;
  readonly command: QueryMenuCommand | null;
}

const YIELDED: QueryKeyDecision = Object.freeze({ preventDefault: false, dismissOverlay: false, command: null });

/**
 * Whether a command that meets an open overlay closes it. ⌘. closes any, as
 * Escape does (Q2). Run closes the SQL editor's completion list (the owner's
 * decision of 2026-10-18): a first ⌘↩ with the list open closes it, and the
 * next runs the SQL as typed, so a half-typed word is never run by a press
 * meant for the list.
 */
function closesOverlay(command: QueryMenuCommand, overlay: ShortcutOverlay | null): boolean {
  return command === "cancelRun" || (command === "run" && overlay === "completionList");
}

/**
 * A Query menu command's key (#658 Q5). It yields to the IME's composition
 * and to a component that already handled it: it then neither acts nor
 * touches the key. An open overlay gets the key: ⌘. closes it as Escape does
 * (Q2), ⌘↩ closes the SQL editor's completion list, and nothing acts behind
 * either. Otherwise the key runs its command where the active Tab offers it
 * and does nothing elsewhere. Except when it yields, its default is always
 * prevented.
 */
export function decideQueryKey(
  command: QueryMenuCommand,
  yielded: KeyboardShortcutYield | null,
  available: ReadonlySet<QueryMenuCommand>,
  overlay: ShortcutOverlay | null = null,
): QueryKeyDecision {
  if (yielded === "composing" || yielded === "handled") return YIELDED;
  if (yielded === "overlay") return { preventDefault: true, dismissOverlay: closesOverlay(command, overlay), command: null };
  return { preventDefault: true, dismissOverlay: false, command: available.has(command) ? command : null };
}

/**
 * A command chosen from the native Query menu, decided as its key would be
 * in the frontmost window (D1, D3). The IME's composition keeps it, as it
 * keeps the key: the accelerator of a key the input method took must not act
 * behind it. An open overlay takes it as it takes the key: Run's first choice
 * with the SQL editor's completion list open closes the list.
 */
export function decideQueryMenuCommand(
  command: QueryMenuCommand,
  window: { readonly overlay: ShortcutOverlay | null; readonly composing: boolean },
  available: ReadonlySet<QueryMenuCommand>,
): Omit<QueryKeyDecision, "preventDefault"> {
  if (window.composing) return { dismissOverlay: false, command: null };
  if (window.overlay !== null) return { dismissOverlay: closesOverlay(command, window.overlay), command: null };
  return { dismissOverlay: false, command: available.has(command) ? command : null };
}

/**
 * Carry one available command out on the active Tab through its own Session
 * actions, exactly as its button does: Run submits the draft, Cancel cancels
 * the Run this page cancels, and a view is chosen as its control chooses it.
 * Focus follows the existing rules: an accepted Run's Tab takes it unless
 * the reader moved on (#652 D2); a cancel moves nothing (D5).
 */
export function runQueryCommand(
  command: QueryMenuCommand,
  session: InspectionSessionBinding,
  selectRunView: (tabId: string, view: RunView) => boolean,
): void {
  switch (command) {
    case "run":
      void session.actions.runQuery(session.ui.queryDraft);
      return;
    case "cancelRun":
      void session.actions.cancelQuery?.();
      return;
    case "results":
    case "plan":
    case "profile":
      selectRunEvidenceView(session, command, selectRunView);
      return;
    case "editSql":
      session.actions.editSql?.();
      return;
    case "useRunSql":
      if (session.runExecution) session.actions.useRunSql?.(session.runExecution.runId);
      return;
  }
}

/**
 * The active Tab of the Workspace's focused window — the main window or one
 * of its Editor Windows — as the owner reports it to the native Query menu.
 */
export function workspaceQueryCommandSubject(state: InspectorWorkspaceState): QueryCommandSubject {
  const windowId = Object.entries(state.editorWindows).find(([, window]) => (
    getLeafPaneIds(window.layout).includes(state.activePaneId)
  ))?.[0] ?? null;
  const view = projectEditorWindowState(state, windowId);
  const panes = projectWorkspacePanes(view);
  const pane = panes.find((candidate) => candidate.id === view.activePaneId) ?? panes[0] ?? null;
  return { session: pane?.activeSession ?? null, openReadersBusy: openReadersBusy(panes) };
}

/** The Query menu entries to enable, in the menu's order. */
export function queryMenuEnabled(
  subject: QueryCommandSubject,
  capabilities: FormatCapabilities,
): readonly QueryMenuCommand[] {
  const available = queryCommandAvailability(subject, capabilities);
  return QUERY_MENU_COMMANDS.filter((command) => available.has(command));
}
