import {
  useEffect,
  useId,
  useMemo,
  useState,
  type CSSProperties,
  type KeyboardEvent,
} from "react";
import {
  bundledFormatFrontendModule,
  useFormatCapabilities,
  type FormatCapabilities,
} from "../../formats/frontend";
import { useI18n } from "../../i18n";
import { cx } from "../../shared/classNames";
import type {
  InspectionRoute,
  InspectionSessionBinding,
} from "../../types";
import {
  addressedParquetPage,
  inspectionRouteKey,
} from "../../workbench/inspectionRoute";
import {
  createInspectionOutlineDisclosureState,
  focusInspectionOutlineItem,
  retainInspectionOutlineTabState,
  revealInspectionOutlineRoute,
  toggleInspectionOutlineDisclosure,
  type InspectionOutlineDisclosureState,
} from "../../workbench/outlineDisclosureState";
import {
  parquetQuickLookOutlineIds,
  parquetQuickLookSubject,
} from "../parquet/quickLookParquet";
import {
  WorkbenchIcon,
  type WorkbenchIconName,
} from "../primitives/WorkbenchIcon";
import { targetKindIcon } from "../primitives/targetKindIcon";
import { drawnQuickLookAccount } from "../quicklook/drawnQuickLookAccount";
import type { InspectionNavigationLabels } from "./inspectionNavigationModel";
import {
  inspectionOutlineAncestorIds,
  projectInspectionOutline,
  type InspectionOutlineLevel,
  type InspectionOutlineLoad,
  type InspectionOutlineRow,
} from "./inspectionOutlineModel";

export type InspectionSessionOutlineLabels = InspectionNavigationLabels;

export interface InspectionSessionOutlineProps {
  session: InspectionSessionBinding;
  labels: InspectionSessionOutlineLabels;
  onNavigate(route: InspectionRoute): void;
  onFocusLeave?(): void;
  id?: string;
  className?: string;
}

type InspectionOutlineTone =
  | "file"
  | "schema"
  | "row-group"
  | "column-chunk"
  | "page"
  | "query"
  | "run"
  | "plan"
  | "results"
  | "arrow"
  | "range";

export interface InspectionOutlineVisual {
  readonly icon: WorkbenchIconName;
  readonly tone: InspectionOutlineTone;
}

const EMPTY_OUTLINE_IDS: ReadonlySet<string> = new Set();

const visualByLevel: Record<InspectionOutlineLevel, InspectionOutlineVisual> = {
  schema: { icon: "schema", tone: "schema" },
  "row-group": { icon: "rowGroup", tone: "row-group" },
  "column-chunk": { icon: "columnChunk", tone: "column-chunk" },
  page: { icon: "page", tone: "page" },
};

/**
 * Adapts typed structure addresses to the pinned Codicon grammar. Colors name
 * semantic kinds — never nesting depth — matching VS Code's Outline model.
 */
export function inspectionOutlineRowVisual(
  session: InspectionSessionBinding,
  row: InspectionOutlineRow,
): InspectionOutlineVisual {
  if (row.placeholder) return { icon: "range", tone: "range" };
  const route = row.route;
  if (route?.root === "query") return { icon: "query", tone: "query" };
  // Evidence mark, file tone: this leaf is about the target the Outline's
  // first row names, not about a kind of its own (ADR-0109).
  if (route?.root === "revision") return { icon: "evidence", tone: "file" };
  if (route?.root === "run") {
    if (route.page === "plans") return { icon: "plan", tone: "plan" };
    if (route.page === "results") return { icon: "results", tone: "results" };
    if (route.page === "arrow") return { icon: "arrow", tone: "arrow" };
    return { icon: "run", tone: "run" };
  }
  if (route?.root === "file") {
    const page = route.file.page;
    if (page.page === "plugin") return { icon: "evidence", tone: "file" };
    // An Inspection Document page; its landing page is the overview row.
    if (page.page === "document") return { icon: "page", tone: "page" };
    // The overview row is the target itself and draws its own manifest emblem.
    if (page.page === "overview") return { icon: targetKindIcon(route.file.kind), tone: "file" };
    return parquetOutlineVisual(page.page);
  }

  if (row.level) return visualByLevel[row.level];
  return { icon: targetKindIcon(session.data.targetKind), tone: "file" };
}

/** Parquet page structure until the Inspection Document replaces it (ADR-0155 P5). */
function parquetOutlineVisual(
  page:
    | "schema"
    | "schema-field"
    | "row-groups"
    | "row-group"
    | "column-chunk"
    | "page"
    | "page-stored-payload",
): InspectionOutlineVisual {
  if (page === "schema" || page === "schema-field") {
    return { icon: "schema", tone: "schema" };
  }
  if (page === "row-groups" || page === "row-group") {
    return { icon: "rowGroup", tone: "row-group" };
  }
  if (page === "column-chunk") {
    return { icon: "columnChunk", tone: "column-chunk" };
  }
  return { icon: "page", tone: "page" };
}

/** Enter activates a row's Route; a row without one addresses nothing. */
export function activateInspectionOutlineRowFromKey(
  key: string,
  row: InspectionOutlineRow,
  onNavigate: (route: InspectionRoute) => void,
): boolean {
  if (key !== "Enter" || !row.route) return false;
  onNavigate(row.route);
  return true;
}

/**
 * Fills the bounded Outline-owned window a disclosed row asked for, without
 * changing the Editor Route or replacing its route-local evidence window.
 */
export function loadInspectionOutlineRow(
  session: InspectionSessionBinding,
  row: InspectionOutlineRow,
  _onNavigate: (route: InspectionRoute) => void,
): void | Promise<void> {
  const load: InspectionOutlineLoad | undefined = row.loadOnExpand;
  if (!load) return;
  switch (load.kind) {
    case "parquetColumnChunks":
      return session.actions.loadColumnChunkPage(
        load.rowGroup,
        load.offset,
        "outline",
      );
    case "parquetPages":
      return session.actions.loadParquetPagePage(
        load.rowGroup,
        load.column,
        load.offset,
        "outline",
      );
  }
}

/**
 * Which Outline node each node of the page's picture names, and the reverse
 * (ADR-0087).
 *
 * One Tab, one hovered id: the picture sets it from a head or cell key and the
 * Outline sets it from the same key, so both light the same node instead of
 * each lighting its own idea of what the pointer is over. The account is the
 * one this Route's page drew — looking a key up across every retained account
 * would let two subjects that minted the same head key ring each other's rows.
 *
 * The ids are the level ids the Outline mints for the Session's own file:
 * Row Groups, Column Chunks, Pages and Schema fields.
 */
export function projectQuickLookOutlineRing(
  session: InspectionSessionBinding,
  formatCapabilities?: FormatCapabilities,
): { outlineIdByNode: ReadonlyMap<string, string>; nodeByOutlineId: ReadonlyMap<string, string> } {
  const outlineIdByNode = quickLookOutlineIdByNode(session, formatCapabilities);
  const nodeByOutlineId = new Map<string, string>();
  for (const [node, id] of outlineIdByNode) {
    if (!nodeByOutlineId.has(id)) nodeByOutlineId.set(id, node);
  }
  return { outlineIdByNode, nodeByOutlineId };
}

const NO_QUICK_LOOK_RING: ReadonlyMap<string, string> = new Map();

/**
 * The account this Route's page drew, walked by its producing plugin when it
 * supplies the mapping, and otherwise by the Parquet levels the Route
 * addresses.
 */
function quickLookOutlineIdByNode(
  session: InspectionSessionBinding,
  formatCapabilities?: FormatCapabilities,
): ReadonlyMap<string, string> {
  const module = formatCapabilities?.frontendModule(session.data.targetKind)
    ?? bundledFormatFrontendModule(session.data.targetKind, session.producer ?? undefined);
  const moduleIds = module.projectQuickLookOutlineIds?.(session);
  if (moduleIds !== undefined) return moduleIds;
  const page = addressedParquetPage(session.route);
  const subject = page === null ? null : parquetQuickLookSubject(page);
  const account = subject === null ? null : drawnQuickLookAccount(session, subject);
  return account === null ? NO_QUICK_LOOK_RING : parquetQuickLookOutlineIds(account);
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
 * activation still enters the typed Workspace navigation seam.
 */
export function InspectionSessionOutline({
  session,
  labels,
  onNavigate,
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
  const routeKey = inspectionRouteKey(session.route);
  const routeAncestorIds = useMemo(
    () => new Set(inspectionOutlineAncestorIds(session)),
    [routeKey, session.data],
  );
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

  useEffect(() => {
    updateDisclosure((current) => revealInspectionOutlineRoute(
      current,
      routeKey,
      routeAncestorIds,
    ));
  }, [routeAncestorIds, routeKey]);

  const rows = useMemo(
    () => projectInspectionOutline(
      session,
      labels,
      expandedIds,
      formatCapabilities,
    ),
    [formatCapabilities, expandedIds, labels, session],
  );
  // Memoized on the Route and the account map rather than on the binding: the
  // binding is rebuilt on every hover, and the walk this does is over an
  // account that can carry thousands of cells.
  const quickLookRing = useMemo(
    () => projectQuickLookOutlineRing(session, formatCapabilities),
    [formatCapabilities, routeKey, session.data.quickLook, session.ui.quickLookExpanded],
  );
  const hoveredNode = session.ui.quickLookHover;
  const quickLookHoverId = hoveredNode === null
    ? null
    : quickLookRing.outlineIdByNode.get(hoveredNode) ?? null;
  const setQuickLookHover = session.actions.setQuickLookHover;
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
    // Collection disclosure uses bounded caches keyed by its structural owner.
    // Parquet disclosure loads an Outline-owned page without changing the
    // Editor Route or replacing its route-local evidence window.
    if (opening) void loadInspectionOutlineRow(session, row, onNavigate);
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
    if (activateInspectionOutlineRowFromKey(event.key, row, onNavigate)) {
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
      id={id}
      className={cx("inspection-session-outline", className)}
      aria-label={labels.ariaLabel}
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
          // The picture node this row stands for, when the page drew one.
          // Absent on every other row, which is what keeps a Schema node from
          // clearing a reading the picture is showing.
          const quickLookNode = quickLookRing.nodeByOutlineId.get(row.id) ?? null;
          return (
          <div
            key={row.id}
            id={`${treeId}-${row.id}`}
            className={cx(
              "inspection-session-outline__row",
              row.current && "is-current",
              row.placeholder && "is-placeholder",
              row.route && "is-navigable",
              quickLookHoverId === row.id && "is-quick-look-hover",
            )}
            role="treeitem"
            tabIndex={effectiveFocusedId === row.id ? 0 : -1}
            aria-level={row.depth + 1}
            aria-current={row.current ? "location" : undefined}
            aria-expanded={row.expandable ? row.expanded : undefined}
            style={{ "--outline-depth": row.depth } as CSSProperties}
            onPointerEnter={quickLookNode === null
              ? undefined
              : () => setQuickLookHover(quickLookNode)}
            onPointerLeave={quickLookNode === null
              ? undefined
              : () => setQuickLookHover(null)}
            onFocus={() => updateDisclosure((current) => (
              focusInspectionOutlineItem(current, row.id)
            ))}
            onKeyDown={(event) => onTreeKeyDown(event, row, index)}
            onClick={(event) => {
              if (!row.route) return;
              event.currentTarget.focus();
              onNavigate(row.route);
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
            {row.route ? (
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
          </div>
          );
        })}
      </div>
    </nav>
  );
}
