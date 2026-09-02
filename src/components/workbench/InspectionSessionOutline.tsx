import {
  useEffect,
  useId,
  useMemo,
  useState,
  type CSSProperties,
  type KeyboardEvent,
} from "react";
import { useI18n } from "../../i18n";
import type { InspectionRoute, InspectionSessionBinding } from "../../types";
import { inspectionRouteKey } from "../../workbench/inspectionRoute";
import {
  WorkbenchIcon,
  type WorkbenchIconName,
} from "../primitives/WorkbenchIcon";
import { targetKindIcon } from "../primitives/targetKindIcon";
import {
  inspectionOutlineAncestorIds,
  projectInspectionOutline,
  type InspectionOutlineLevel,
  type InspectionOutlineLoad,
  type InspectionOutlineRow,
} from "./inspectionOutlineModel";
import type { InspectionNavigationLabels } from "./inspectionNavigationModel";
import { cx } from "../../shared/classNames";
import {
  createInspectionOutlineDisclosureState,
  focusInspectionOutlineItem,
  retainInspectionOutlineTabState,
  revealInspectionOutlineRoute,
  toggleInspectionOutlineDisclosure,
  type InspectionOutlineDisclosureState,
} from "../../workbench/outlineDisclosureState";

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
  | "manifest"
  | "data-file"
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
  manifest: { icon: "manifest", tone: "manifest" },
  "data-file": { icon: "dataFile", tone: "data-file" },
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
  if (row.activation?.kind === "manifest") {
    return { icon: "manifest", tone: "manifest" };
  }
  if (row.activation?.kind === "dataFile") {
    return { icon: "dataFile", tone: "data-file" };
  }
  const route = row.route;
  if (route?.root === "query") return { icon: "query", tone: "query" };
  if (route?.root === "run") {
    if (route.page === "plans") return { icon: "plan", tone: "plan" };
    if (route.page === "results") return { icon: "results", tone: "results" };
    if (route.page === "arrow") return { icon: "arrow", tone: "arrow" };
    return { icon: "run", tone: "run" };
  }
  if (route?.root === "file") {
    const target = route.file;
    if (target.kind === "parquetFile") {
      return parquetOutlineVisual(target.page.page);
    }
    if (target.kind === "icebergTable") {
      const page = target.page;
      if (page.page === "schema") return { icon: "schema", tone: "schema" };
      if (page.page === "file-identities" || page.page === "file-identity") {
        return { icon: "dataFile", tone: "data-file" };
      }
      if (
        page.page === "manifest-occurrences"
        || page.page === "manifest-artifacts"
        || page.page === "manifest-occurrence"
        || page.page === "manifest"
        || page.page === "manifest-entry"
      ) return { icon: "manifest", tone: "manifest" };
      if (page.page === "bound-snapshot") return { icon: "snapshot", tone: "manifest" };
      return { icon: "iceberg", tone: "file" };
    }
    if (target.kind === "deltaTable") {
      const page = target.page.page;
      if (page === "active-files" || page === "active-file" || page === "cdf-file" || page === "partition-values" || page === "statistics" || page === "deletion-vector") return { icon: "dataFile", tone: "data-file" };
      if (page === "metadata") return { icon: "schema", tone: "schema" };
      return { icon: page === "bound-version" ? "snapshot" : "delta", tone: page === "bound-version" ? "manifest" : "file" };
    }
    if(target.kind==="hudiTable")return{icon:target.page.page.includes("base-file")?"dataFile":"hudi",tone:target.page.page.includes("base-file")?"data-file":"file"};
    const page = target.page;
    if (page.page === "snapshot") return { icon: "snapshot", tone: "manifest" };
    if (page.page === "schema") return { icon: "schema", tone: "schema" };
    if (page.page === "manifests" || page.page === "manifest") {
      return { icon: "manifest", tone: "manifest" };
    }
    if (page.page === "data-file") {
      if (page.physical?.kind === "orcFile") {
        return page.physical.page.page === "schema"
          ? { icon: "schema", tone: "schema" }
          : { icon: "dataFile", tone: "data-file" };
      }
      if (page.physical?.kind === "avroFile") {
        return page.physical.page.page === "schema"
          ? { icon: "schema", tone: "schema" }
          : { icon: "dataFile", tone: "data-file" };
      }
      return page.within
        ? parquetOutlineVisual(page.within.page)
        : { icon: "dataFile", tone: "data-file" };
    }
    // The Session's own target kind, not Paimon. This branch is reached by every
    // File Route the cases above do not name, so a standalone ORC, Avro or CSV
    // route was drawn with the Paimon glyph. `targetKindIcon` is exhaustive over
    // the union, which is why the same bug in the breadcrumb stayed fixed.
    return { icon: targetKindIcon[session.data.targetKind], tone: "file" };
  }

  if (row.level) return visualByLevel[row.level];
  return { icon: targetKindIcon[session.data.targetKind], tone: "file" };
}

function parquetOutlineVisual(
  page:
    | "overview"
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
  if (page === "page" || page === "page-stored-payload") {
    return { icon: "page", tone: "page" };
  }
  return { icon: "parquet", tone: "file" };
}

/**
 * Adapts an Outline address to the existing typed Session actions. Manifest
 * and data-file activation cannot be reduced to a generic Route mutation:
 * those actions also bind the corresponding bounded evidence window.
 */
export function activateInspectionOutlineRow(
  session: InspectionSessionBinding,
  row: InspectionOutlineRow,
  onNavigate: (route: InspectionRoute) => void,
): void | Promise<void> {
  const activation = row.activation;
  if (!activation || session.actions.targetKind !== "paimonTable") {
    if (row.route) onNavigate(row.route);
    return;
  }
  const currentPage = session.route.root === "file"
    && session.route.file.kind === "paimonTable"
    ? session.route.file.page
    : null;
  if (activation.kind === "manifest") {
    if (
      currentPage
      && (currentPage.page === "manifest" || currentPage.page === "data-file")
      && currentPage.manifest === activation.manifest
    ) {
      if (row.route) onNavigate(row.route);
      return;
    }
    return session.actions.selectManifest(activation.manifest);
  }
  if (
    currentPage?.page === "data-file"
    && currentPage.manifest === activation.manifest
    && currentPage.entry === activation.entry
  ) {
    if (row.route) onNavigate(row.route);
    return;
  }
  const entry = session.data.targetKind === "paimonTable"
    ? session.data.manifestEntries[activation.manifest]?.items.find(
        (candidate) => candidate.ordinal === activation.entry,
      )
    : undefined;
  if (entry) {
    return session.actions.selectDataFile(activation.manifest, entry);
  }
  // A current Route can remain addressable after its bounded entry page has
  // moved. Preserve that exact typed Route, but never fabricate an entry to
  // drive `selectDataFile`.
  if (row.route) onNavigate(row.route);
}

export function activateInspectionOutlineRowFromKey(
  key: string,
  session: InspectionSessionBinding,
  row: InspectionOutlineRow,
  onNavigate: (route: InspectionRoute) => void,
): boolean {
  if (key !== "Enter" || (!row.route && !row.activation)) return false;
  void activateInspectionOutlineRow(session, row, onNavigate);
  return true;
}

export function loadInspectionOutlineRow(
  session: InspectionSessionBinding,
  row: InspectionOutlineRow,
  _onNavigate: (route: InspectionRoute) => void,
): void | Promise<void> {
  const load: InspectionOutlineLoad | undefined = row.loadOnExpand;
  if (!load) return;
  if (session.actions.targetKind === "orcFile") {
    // The Outline is the same address tree a Paimon-owned child gets, so it
    // fills its windows the same way: on expand, without navigating. Schema
    // and Stripes are usually in hand from open — these fire only for a
    // session restored on a deep route, or a stripe outside the held window.
    if (load.kind === "orcSchema") {
      return session.actions.loadSchemaPage(0);
    }
    if (load.kind === "orcStripes") {
      return session.actions.loadStripePage(load.offset);
    }
    if (load.kind === "orcColumns") {
      return session.actions.loadOrcColumnPage(load.stripe, load.offset);
    }
    if (load.kind === "orcStreams") {
      return session.actions.loadOrcStreamPage(load.stripe, load.column);
    }
    return;
  }
  if (
    session.actions.targetKind === "avroFile"
    || session.actions.targetKind === "csvFile"
  ) return;
  if (session.actions.targetKind === "icebergTable") {
    if (load.kind === "icebergAccount") {
      return session.actions.loadRevisionPage(load.request, "outline");
    }
    if (load.kind === "parquetColumnChunks") {
      return session.actions.loadColumnChunkPage(load.rowGroup, load.offset, "outline");
    }
    if (load.kind === "parquetPages") {
      return session.actions.loadParquetPagePage(
        load.rowGroup,
        load.column,
        load.offset,
        "outline",
      );
    }
    return;
  }
  if (session.actions.targetKind === "deltaTable") {
    if (load.kind === "deltaAccount") return session.actions.loadRevisionPage(load.request, "outline");
    if (load.kind === "parquetColumnChunks") return session.actions.loadColumnChunkPage(load.rowGroup, load.offset, "outline");
    if (load.kind === "parquetPages") return session.actions.loadParquetPagePage(load.rowGroup, load.column, load.offset, "outline");
    return;
  }
  if(session.actions.targetKind==="hudiTable"){if(load.kind==="hudiAccount")return session.actions.loadRevisionPage(load.request,"outline");if(load.kind==="parquetColumnChunks")return session.actions.loadColumnChunkPage(load.rowGroup,load.offset,"outline");if(load.kind==="parquetPages")return session.actions.loadParquetPagePage(load.rowGroup,load.column,load.offset,"outline");return}
  if (load.kind === "parquetColumnChunks") {
    return session.actions.loadColumnChunkPage(
      load.rowGroup,
      load.offset,
      "outline",
    );
  }
  if (load.kind === "parquetPages") {
    return session.actions.loadParquetPagePage(
      load.rowGroup,
      load.column,
      load.offset,
      "outline",
    );
  }
  if (session.actions.targetKind !== "paimonTable") return;
  if (load.kind === "paimonStructure") {
    return session.actions.loadOutlineStructure(load.request);
  }
  if (load.kind === "manifests") {
    return session.actions.loadManifestPage(load.offset);
  }
  if (load.kind === "manifestEntries") {
    return session.actions.loadManifestEntryPage(load.manifest, load.offset);
  }
  if (load.kind === "paimonAccount") {
    return session.actions.loadCurrentRevisionPage(load.request, "outline");
  }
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
    () => projectInspectionOutline(session, labels, expandedIds),
    [expandedIds, labels, session],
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
    if (
      activateInspectionOutlineRowFromKey(
        event.key,
        session,
        row,
        onNavigate,
      )
    ) {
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
          return (
          <div
            key={row.id}
            id={`${treeId}-${row.id}`}
            className={cx(
              "inspection-session-outline__row",
              row.current && "is-current",
              row.placeholder && "is-placeholder",
              (row.route || row.activation) && "is-navigable",
            )}
            role="treeitem"
            tabIndex={effectiveFocusedId === row.id ? 0 : -1}
            aria-level={row.depth + 1}
            aria-current={row.current ? "location" : undefined}
            aria-expanded={row.expandable ? row.expanded : undefined}
            style={{ "--outline-depth": row.depth } as CSSProperties}
            onFocus={() => updateDisclosure((current) => (
              focusInspectionOutlineItem(current, row.id)
            ))}
            onKeyDown={(event) => onTreeKeyDown(event, row, index)}
            onClick={(event) => {
              if (!row.route && !row.activation) return;
              event.currentTarget.focus();
              void activateInspectionOutlineRow(session, row, onNavigate);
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
            {row.route || row.activation ? (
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
