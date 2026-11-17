import {
  useEffect,
  useId,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  useSyncExternalStore,
  type CSSProperties,
  type KeyboardEvent,
} from "react";
import { useFormatCapabilities } from "../../formats/frontend";
import { useI18n } from "../../i18n";
import { cx } from "../../shared/classNames";
import { FailureDetails } from "./FailureDetails";
import { centredRevealScrollTop } from "../../shared/revealScroll";
import { useObservedSize } from "../../shared/useObservedSize";
import type {
  InspectionRoute,
  InspectionSessionBinding,
  RunView,
} from "../../types";
import { documentPagePointer } from "../../workbench/documentPointer";
import { RUN_VIEW_ICONS } from "../../workbench/runDisplayName";
import { inspectionRouteKey, inspectionRoutePage } from "../../workbench/inspectionRoute";
import {
  createInspectionOutlineDisclosureState,
  focusInspectionOutlineItem,
  reopenInspectionOutlineRoute,
  retainInspectionOutlineTabState,
  revealInspectionOutlineRoute,
  toggleInspectionOutlineDisclosure,
  type InspectionOutlineDisclosureState,
} from "../../workbench/outlineDisclosureState";
import {
  WorkbenchIcon,
  type WorkbenchIconName,
} from "../primitives/WorkbenchIcon";
import { targetKindIcon } from "../primitives/targetKindIcon";
import { outlineVisual } from "../document/documentIcons";
import type { LevelTone } from "../primitives/levelTone";
import { runViewOfNodeId, type InspectionNavigationLabels } from "./inspectionNavigationModel";
import {
  projectInspectionOutlineReveal,
  projectInspectionOutline,
  type InspectionOutlineRow,
} from "./inspectionOutlineModel";
import { useInspectionPathListing } from "./useInspectionPathListing";

export type InspectionSessionOutlineLabels = InspectionNavigationLabels;

export interface InspectionSessionOutlineProps {
  session: InspectionSessionBinding;
  labels: InspectionSessionOutlineLabels;
  onNavigate(route: InspectionRoute): void;
  /**
   * Choose one view of a Run Tab's page, as its evidence Tab does (ADR-0182
   * decision 5); without it a view's row only opens and closes.
   */
  onSelectRunView?(view: RunView): void;
  onFocusLeave?(): void;
  id?: string;
  className?: string;
}

type InspectionOutlineTone =
  | "file"
  | "page"
  | "schema"
  | LevelTone
  | "query"
  | "run"
  | "plan"
  | "results"
  | "arrow"
  | "profile"
  | "range";

export interface InspectionOutlineVisual {
  readonly icon: WorkbenchIconName;
  readonly tone: InspectionOutlineTone;
}

const EMPTY_OUTLINE_IDS: ReadonlySet<string> = new Set();

/**
 * Adapts Outline rows to the pinned Codicon grammar. Colors name semantic
 * kinds — never nesting depth — matching VS Code's Outline model. A document
 * row draws the icon its document names, in its level's tone (ADR-0111: every
 * Outline row that names a concept draws that concept); an unbound name falls
 * back to the row kind's mark.
 */
export function inspectionOutlineRowVisual(
  session: InspectionSessionBinding,
  row: InspectionOutlineRow,
): InspectionOutlineVisual {
  if (row.kind === "target" || row.kind === "page") {
    const named = outlineVisual(row.icon);
    if (named) return named;
  }
  switch (row.kind) {
    case "status": return { icon: "range", tone: "range" };
    case "query": return { icon: "query", tone: "query" };
    // Evidence mark, file tone: this leaf is about the target the Outline's
    // first row names, not about a kind of its own (ADR-0109).
    case "revision": return { icon: "evidence", tone: "file" };
    case "target": return { icon: targetKindIcon(session.tab.targetKind), tone: "file" };
    case "page": return { icon: "page", tone: "page" };
    case "run": return { icon: "run", tone: "run" };
    case "runView": return RUN_VIEW_VISUALS[row.id.slice("run:".length) as RunView] ?? { icon: "run", tone: "run" };
    case "runPage": {
      const route = row.route;
      if (route?.root !== "run") return { icon: "run", tone: "run" };
      // Batches are Arrow batch summaries; every other address draws its view.
      if (route.view === "results" && route.part === "batches") return { icon: "arrow", tone: "arrow" };
      return RUN_VIEW_VISUALS[route.view];
    }
  }
}

/** The mark each view of a Run's page draws, in its own tone (ADR-0182). */
const RUN_VIEW_VISUALS: Readonly<Record<RunView, InspectionOutlineVisual>> = {
  results: { icon: RUN_VIEW_ICONS.results, tone: "results" },
  plan: { icon: RUN_VIEW_ICONS.plan, tone: "plan" },
  profile: { icon: RUN_VIEW_ICONS.profile, tone: "profile" },
};

/** Whether a row does anything when activated. */
function rowActs(row: InspectionOutlineRow, selectsRunViews: boolean): boolean {
  return row.route !== null || row.deferredPage !== null || row.listMore !== null
    || (selectsRunViews && row.kind === "runView" && runViewOfNodeId(row.id) !== null);
}

/**
 * Enter activates a row: its Route, the Run view it chooses, the deferred
 * page it opens, or the next listing it asks for. A row with none addresses
 * nothing.
 */
export function activateInspectionOutlineRow(
  session: InspectionSessionBinding,
  row: InspectionOutlineRow,
  onNavigate: (route: InspectionRoute) => void,
  onSelectRunView?: (view: RunView) => void,
): boolean {
  if (row.route) {
    onNavigate(row.route);
    return true;
  }
  const view = row.kind === "runView" ? runViewOfNodeId(row.id) : null;
  if (view !== null && onSelectRunView) {
    onSelectRunView(view);
    return true;
  }
  if (row.deferredPage) {
    const from = session.route.root === "file" && session.route.file.page.page === "document"
      ? session.route.file.page.pageId
      : session.document.overview.document.pages[0]!.id;
    session.actions.openDocumentLink(from, { kind: "deferredPage", page: row.deferredPage }, row.label);
    return true;
  }
  if (row.listMore) {
    void session.actions.loadOutlineChildren(row.listMore);
    return true;
  }
  return false;
}

export function resolveInspectionOutlineExpandedIds(
  userExpandedIds: ReadonlySet<string>,
  routeAncestorIds: ReadonlySet<string>,
  collapsedRouteAncestorIds: ReadonlySet<string> = new Set(),
): ReadonlySet<string> {
  const expanded = new Set(userExpandedIds);
  for (const id of routeAncestorIds) expanded.add(id);
  for (const id of collapsedRouteAncestorIds) expanded.delete(id);
  return expanded;
}

/**
 * Full, default-collapsed structural address tree for the active Tab. It owns
 * disclosure state only; evidence remains bounded Session state and every
 * activation still enters the typed Workspace navigation seam. It follows the
 * active editor: another Tab or Pane made active, or a new Route, opens the
 * path to the current row and brings that row into view.
 */
export function InspectionSessionOutline({
  session,
  labels,
  onNavigate,
  onSelectRunView,
  onFocusLeave,
  id,
  className,
}: InspectionSessionOutlineProps) {
  const { t } = useI18n();
  const formatCapabilities = useFormatCapabilities();
  const treeId = useId().replaceAll(":", "");
  const [disclosureByTab, setDisclosureByTab] = useState<ReadonlyMap<
    string,
    InspectionOutlineDisclosureState
  >>(
    () => new Map(),
  );
  const tabId = session.tab.tabId;
  // The page the reader points at in this Tab: a picture node resting on a
  // page rings that page's row, and a pointer on a row lights the picture's
  // node for its page.
  const pointer = documentPagePointer(tabId);
  const pointedPage = useSyncExternalStore(pointer.subscribe, pointer.current, pointer.current);
  const disclosure = disclosureByTab.get(tabId)
    ?? createInspectionOutlineDisclosureState();
  const updateDisclosure = (
    update: (current: InspectionOutlineDisclosureState) => InspectionOutlineDisclosureState,
  ) => {
    setDisclosureByTab((current) => {
      const previous = current.get(tabId) ?? createInspectionOutlineDisclosureState();
      const next = update(previous);
      if (next === previous) return current;
      return retainInspectionOutlineTabState(current, tabId, next);
    });
  };
  const routeKey = inspectionRouteKey(inspectionRoutePage(session.route));
  const reveal = useMemo(
    () => projectInspectionOutlineReveal(session),
    [routeKey, session.document, session.tab],
  );
  const settledAncestorsRef = useRef<{
    readonly tabId: string;
    readonly routeKey: string;
    readonly ids: ReadonlySet<string>;
  } | null>(null);
  const settled = settledAncestorsRef.current;
  const routeAncestorIds = useMemo(() => (
    settled?.tabId === tabId && settled.routeKey === routeKey
      ? settled.ids : new Set(reveal.ancestorIds)
  ), [reveal, routeKey, settled, tabId]);
  const collapsedRouteAncestorIds = disclosure.routeCollapse.routeKey === routeKey
    ? disclosure.routeCollapse.ids
    : EMPTY_OUTLINE_IDS;
  const expandedIds = useMemo(
    () => resolveInspectionOutlineExpandedIds(
      disclosure.expandedIds,
      routeAncestorIds,
      collapsedRouteAncestorIds,
    ),
    [collapsedRouteAncestorIds, disclosure.expandedIds, routeAncestorIds],
  );

  const navRef = useRef<HTMLElement>(null);
  // Changes when a hidden Outline is shown again, so a reveal it could not
  // scroll while hidden lands then.
  useObservedSize(navRef);
  const followedRef = useRef<{ readonly tabId: string; readonly routeKey: string } | null>(null);
  // Whether the current row is still to be brought into view; anything the
  // reader does in the tree first settles it.
  const revealPendingRef = useRef(false);

  // Before paint, so the tree never draws a frame with the path still shut.
  useLayoutEffect(() => {
    const followed = followedRef.current;
    followedRef.current = { tabId, routeKey };
    const activated = followed?.tabId !== tabId;
    if (activated || followed?.routeKey !== routeKey) {
      revealPendingRef.current = true;
      settledAncestorsRef.current = null;
    }
    updateDisclosure((current) => (activated ? reopenInspectionOutlineRoute : revealInspectionOutlineRoute)(
      current,
      routeKey,
      routeAncestorIds,
    ));
  }, [routeAncestorIds, routeKey, tabId]);

  const rows = useMemo(
    () => projectInspectionOutline(
      session,
      labels,
      expandedIds,
      formatCapabilities,
    ),
    [formatCapabilities, expandedIds, labels, session],
  );
  const effectiveFocusedId = disclosure.focusedId
      && rows.some((row) => row.id === disclosure.focusedId)
    ? disclosure.focusedId
    : rows.find((row) => row.current)?.id ?? rows[0]?.id ?? null;

  useEffect(() => {
    if (
      disclosure.focusedId
      && rows.some((row) => row.id === disclosure.focusedId)
    ) return;
    updateDisclosure((current) => focusInspectionOutlineItem(current, effectiveFocusedId));
  }, [disclosure.focusedId, effectiveFocusedId, rows]);

  // The current row, once drawn in a tree with layout: scrolled to the middle
  // of the tree unless it is already wholly in view (Code-OSS's Outline
  // reveal), and made the roving owner without taking DOM focus. A row that
  // only a later listing draws is waited for.
  useLayoutEffect(() => {
    if (!revealPendingRef.current) return;
    const nav = navRef.current;
    const current = rows.find((row) => row.current);
    if (!nav || nav.clientHeight === 0 || !current) return;
    const element = document.getElementById(`${treeId}-${current.id}`);
    if (!element || !nav.contains(element)) return;
    revealPendingRef.current = false;
    const box = nav.getBoundingClientRect();
    const item = element.getBoundingClientRect();
    const top = centredRevealScrollTop(
      { top: item.top - box.top - nav.clientTop + nav.scrollTop, height: item.height },
      { scrollTop: nav.scrollTop, height: nav.clientHeight },
    );
    if (top !== null) nav.scrollTop = top;
    updateDisclosure((state) => focusInspectionOutlineItem(state, current.id));
  });
  useInspectionPathListing(session, reveal.listing, () => revealPendingRef.current);
  const settleReveal = () => {
    revealPendingRef.current = false;
    // A late reply may discover more ancestors, but reader interaction also
    // ends automatic disclosure for this intent, not only reads and scroll.
    settledAncestorsRef.current = { tabId, routeKey, ids: routeAncestorIds };
  };

  const toggle = (row: InspectionOutlineRow) => {
    if (!row.expandable) return;
    const opening = !row.expanded;
    updateDisclosure((current) => toggleInspectionOutlineDisclosure(
      current,
      routeKey,
      routeAncestorIds,
      row.id,
      opening,
    ));
    // A lazily listed node lists its first children when it first opens; the
    // listing is Session evidence and changes neither the Route nor a page.
    if (opening && row.listOnExpand) void session.actions.loadOutlineChildren(row.listOnExpand);
  };
  const focusRow = (index: number) => {
    const row = rows[index];
    if (!row) return;
    updateDisclosure((current) => focusInspectionOutlineItem(current, row.id));
    window.requestAnimationFrame(() => {
      document.getElementById(`${treeId}-${row.id}`)?.focus();
    });
  };
  const onTreeKeyDown = (
    event: KeyboardEvent<HTMLDivElement>,
    row: InspectionOutlineRow,
    index: number,
  ) => {
    if (event.target instanceof Element && event.target.closest("[data-operation-failure-details]")) return;
    if (event.key === "ArrowDown" || event.key === "ArrowUp") {
      event.preventDefault();
      focusRow(Math.max(0, Math.min(
        rows.length - 1,
        index + (event.key === "ArrowDown" ? 1 : -1),
      )));
      return;
    }
    if (event.key === "Home" || event.key === "End") {
      event.preventDefault();
      focusRow(event.key === "Home" ? 0 : rows.length - 1);
      return;
    }
    if (event.key === "ArrowRight" && row.expandable) {
      event.preventDefault();
      if (!row.expanded) toggle(row);
      else if (rows[index + 1]?.depth > row.depth) focusRow(index + 1);
      return;
    }
    if (event.key === "ArrowLeft") {
      event.preventDefault();
      if (row.expandable && row.expanded) {
        toggle(row);
        return;
      }
      for (let parent = index - 1; parent >= 0; parent -= 1) {
        if (rows[parent].depth < row.depth) {
          focusRow(parent);
          break;
        }
      }
      return;
    }
    if (event.key === "Enter" && activateInspectionOutlineRow(session, row, onNavigate, onSelectRunView)) {
      event.preventDefault();
      return;
    }
    if (event.key === " " && row.expandable) {
      event.preventDefault();
      toggle(row);
    }
  };

  return (
    <nav
      ref={navRef}
      id={id}
      className={cx("inspection-session-outline", className)}
      aria-label={labels.ariaLabel}
      onPointerDownCapture={settleReveal}
      onKeyDownCapture={settleReveal}
      onWheelCapture={settleReveal}
      onBlurCapture={(event) => {
        const nextTarget = event.relatedTarget as Node | null;
        if (nextTarget && event.currentTarget.contains(nextTarget)) return;
        onFocusLeave?.();
      }}
    >
      <div
        className="inspection-session-outline__tree"
        role="tree"
        aria-label={labels.ariaLabel}
      >
        {rows.map((row, index) => {
          const visual = inspectionOutlineRowVisual(session, row);
          const acts = rowActs(row, onSelectRunView !== undefined);
          return (
          <div
            key={row.id}
            id={`${treeId}-${row.id}`}
            className={cx(
              "inspection-session-outline__row",
              row.current && "is-current",
              row.placeholder && "is-placeholder",
              acts && "is-navigable",
              row.failure && "has-failure",
              pointedPage !== null && row.pageId === pointedPage && "is-pointed",
            )}
            role="treeitem"
            tabIndex={effectiveFocusedId === row.id ? 0 : -1}
            aria-level={row.depth + 1}
            aria-current={row.current ? "location" : undefined}
            aria-expanded={row.expandable ? row.expanded : undefined}
            aria-label={row.ariaLabel}
            style={{ "--outline-depth": row.depth } as CSSProperties}
            onPointerEnter={row.pageId === null ? undefined : () => pointer.point(row.pageId)}
            onPointerLeave={row.pageId === null ? undefined : () => {
              // Only the row's own pointing ends here; a node the picture
              // rested on since keeps its page.
              if (pointer.current() === row.pageId) pointer.point(null);
            }}
            onFocus={() => updateDisclosure((current) => (
              focusInspectionOutlineItem(current, row.id)
            ))}
            onKeyDown={(event) => onTreeKeyDown(event, row, index)}
            onClick={(event) => {
              if (event.target instanceof Element && event.target.closest("[data-operation-failure-details]")) return;
              if (!acts) return;
              event.currentTarget.focus();
              activateInspectionOutlineRow(session, row, onNavigate, onSelectRunView);
            }}
          >
            {row.expandable ? (
              <button
                type="button"
                tabIndex={-1}
                className="inspection-session-outline__disclosure"
                aria-label={t(
                  row.expanded
                    ? "workspace.outlineCollapse"
                    : "workspace.outlineExpand",
                  { item: row.label },
                )}
                onClick={(event) => {
                  event.stopPropagation();
                  event.currentTarget.parentElement?.focus();
                  toggle(row);
                }}
              >
                <span className={row.expanded ? "is-expanded" : ""}>
                  <WorkbenchIcon name="chevron" />
                </span>
              </button>
            ) : (
              <span className="inspection-session-outline__spacer" aria-hidden="true" />
            )}
            <span
              className={`inspection-session-outline__node-icon is-${visual.tone}`}
              aria-hidden="true"
            >
              <WorkbenchIcon name={visual.icon} />
            </span>
            {acts ? (
              <button
                type="button"
                tabIndex={-1}
                className="inspection-session-outline__route"
              >
                {row.label}
              </button>
            ) : (
              <span className="inspection-session-outline__group-label">
                {row.label}
              </span>
            )}
            {row.failure && <FailureDetails failure={row.failure} />}
          </div>
          );
        })}
      </div>
    </nav>
  );
}
