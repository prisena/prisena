import {
  useEffect,
  useId,
  useMemo,
  useState,
  type CSSProperties,
  type KeyboardEvent,
} from "react";
import { quickLookKey } from "../../api/quickLookDecode";
import { BUILD_FORMAT_AVRO, BUILD_FORMAT_DELTA, BUILD_FORMAT_HUDI, BUILD_FORMAT_ICEBERG, BUILD_FORMAT_ORC, BUILD_FORMAT_PAIMON } from "../../buildSelection";
import { quickLookFilteredSubject } from "../quicklook/quickLookModel";
import { useI18n } from "../../i18n";
import type {
  InspectionRoute,
  InspectionSessionBinding,
  QuickLookAccount,
  QuickLookSubject,
} from "../../types";
import {
  addressedFileReference,
  addressedParquetPage,
  inspectionRouteKey,
} from "../../workbench/inspectionRoute";
import {
  avroQuickLookOutlineIds,
  avroQuickLookSubject,
} from "../avro/quickLookAvro";
import { DELTA_QUICK_LOOK_OUTLINE_IDS } from "../delta/quickLookDelta";
import { HUDI_QUICK_LOOK_OUTLINE_IDS } from "../hudi/quickLookHudi";
import { ICEBERG_QUICK_LOOK_OUTLINE_IDS } from "../iceberg/quickLookIceberg";
import {
  orcQuickLookOutlineIds,
  orcQuickLookSubject,
} from "../orc/quickLookOrc";
import {
  paimonQuickLookOutlineIds,
  paimonQuickLookSubject,
} from "../paimon/quickLookPaimon";
import {
  parquetQuickLookOutlineIds,
  parquetQuickLookSubject,
} from "../parquet/quickLookParquet";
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
import { useFormatCapabilities } from "../../formats/frontend";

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
    if (page.page === "current-revision") return { icon: "boundRevision", tone: "file" };
    // The Account collections under Current state. Each names a different kind
    // of thing the Revision holds, and before ADR-0111 they all fell through to
    // the Target Icon below, so a Paimon Outline drew one repeated mark.
    if (page.page === "data-files") return { icon: "fileMembership", tone: "data-file" };
    if (page.page === "layout") {
      return page.bucketReference
        ? { icon: "bucket", tone: "data-file" }
        : { icon: "partition", tone: "data-file" };
    }
    if (page.page === "changelog") return { icon: "changelog", tone: "manifest" };
    if (page.page === "index") return { icon: "tableIndex", tone: "manifest" };
    if (page.page === "deletion-vector") return { icon: "deletionVector", tone: "manifest" };
    // A manifest Route addresses one occurrence; the Manifest List that groups
    // them carries no Route and is placed by node id below.
    if (page.page === "manifests") return { icon: "manifestOccurrence", tone: "manifest" };
    if (page.page === "manifest") {
      return page.manifestOccurrenceReference
        ? { icon: "manifestOccurrence", tone: "manifest" }
        : { icon: "manifestList", tone: "manifest" };
    }
    if (page.page === "manifest-entry") return { icon: "manifestEntry", tone: "manifest" };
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
  const grouping = groupingOutlineVisual(row.id);
  if (grouping) return grouping;
  return { icon: targetKindIcon[session.data.targetKind], tone: "file" };
}

/**
 * The Outline rows that carry no Route.
 *
 * A Structure View and a Manifest List group their children without addressing
 * anything, so `route` is null and the branches above cannot see them. They are
 * still distinct concepts, and ADR-0111 gives each one its own mark rather than
 * letting the Target Icon stand for all of them; the id is the only thing the
 * row carries, so it is what places them.
 */
function groupingOutlineVisual(id: string): InspectionOutlineVisual | null {
  if (id === "current-state") return { icon: "currentState", tone: "file" };
  if (id === "metadata-lineage") return { icon: "metadataLineage", tone: "manifest" };
  if (id.startsWith("manifest-list:")) return { icon: "manifestList", tone: "manifest" };
  if (id.startsWith("manifest-artifact-view:")) return { icon: "manifest", tone: "manifest" };
  return null;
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
 * A Paimon table's own Layout nodes, and a standalone Parquet, ORC or Avro
 * file's levels. A member file's Outline qualifies its ids with the identity
 * that owns them, so a picture drawn for a member matches nothing and rings
 * nothing; the addresses themselves are unaffected.
 */
export function projectQuickLookOutlineRing(
  session: InspectionSessionBinding,
): { outlineIdByNode: ReadonlyMap<string, string>; nodeByOutlineId: ReadonlyMap<string, string> } {
  const outlineIdByNode = quickLookOutlineIdByNode(session);
  const nodeByOutlineId = new Map<string, string>();
  for (const [node, id] of outlineIdByNode) {
    if (!nodeByOutlineId.has(id)) nodeByOutlineId.set(id, node);
  }
  return { outlineIdByNode, nodeByOutlineId };
}

const NO_QUICK_LOOK_RING: ReadonlyMap<string, string> = new Map();

/**
 * The account a page is actually drawing, of the two a subject has.
 *
 * The ring maps the picture's own node keys to Outline ids, and a folded head
 * and the members it stands for do not share a key — so an Outline that read
 * the folded account while the reader is looking at the un-elided one would
 * ring nothing at all. The Tab's remembered choice decides, exactly as the card
 * decides (ADR-0087, Phase 7), and a refused `all` leaves the folded picture
 * standing here too.
 */
function drawnQuickLookAccount(
  session: InspectionSessionBinding,
  routeSubject: QuickLookSubject,
  fileReference?: string,
): QuickLookAccount | null {
  const accounts = session.data.quickLook;
  // A narrowed picture is a picture of a different SUBJECT (Phase 13, V4), and
  // the ring maps the nodes of the account a page is actually drawing: an
  // Outline that read the whole target's account while the reader is looking at
  // three partitions of it would ring rows that are not on screen.
  const subject = quickLookFilteredSubject(
    routeSubject,
    session.ui.quickLookRowFilter[
      quickLookKey({ subject: routeSubject, detail: "folded" }, fileReference)
    ],
  );
  const foldedKey = quickLookKey({ subject, detail: "folded" }, fileReference);
  const all = accounts[quickLookKey({ subject, detail: "all" }, fileReference)]?.data ?? null;
  if (
    session.ui.quickLookExpanded.includes(foldedKey)
    && all !== null
    && all.coverage.kind !== "notRetained"
  ) {
    return all;
  }
  return accounts[foldedKey]?.data ?? null;
}

/**
 * The account this Route's page drew, walked by its own format's adapter.
 *
 * Dispatched on the Route rather than on the Session's target kind, because a
 * Paimon Route reaches two different pictures: the table's Layout, whose nodes
 * this Outline draws, and a member data file's Parquet levels, whose ids belong
 * to the member's own qualified subtree. Iceberg, Delta and Hudi ring nothing
 * and say so. Every remaining branch is a standalone file, where the Route's
 * own kind is the format that minted the account.
 */
function quickLookOutlineIdByNode(
  session: InspectionSessionBinding,
): ReadonlyMap<string, string> {
  const route = session.route;
  if (BUILD_FORMAT_PAIMON && route.root === "file" && route.file.kind === "paimonTable") {
    const asked = paimonQuickLookSubject(route.file.page);
    // A member's picture is Parquet's, and its ids are qualified elsewhere.
    if (asked === null || asked.fileReference !== undefined) return NO_QUICK_LOOK_RING;
    const account = drawnQuickLookAccount(session, asked.subject);
    const filePage = session.data.targetKind === "paimonTable"
      ? session.data.sessionProjection.currentRevisionPage
      : null;
    const retainedPages = session.data.targetKind === "paimonTable"
      ? Object.values(session.data.sessionProjection.outlineAccountPages ?? {})
      : [];
    return account === null
      ? NO_QUICK_LOOK_RING
      : paimonQuickLookOutlineIds(account, route, filePage, retainedPages);
  }
  // A standalone ORC or Avro Session, whose Outline ids are unqualified. A
  // member file's Outline prefixes the same coordinates with the identity that
  // owns them, so the branches below deliberately do not answer for one: the
  // ring would name ids that Outline never mints.
  if (BUILD_FORMAT_ORC && route.root === "file" && route.file.kind === "orcFile") {
    const subject = orcQuickLookSubject(route.file.page);
    const account = subject === null ? null : drawnQuickLookAccount(session, subject);
    return account === null ? NO_QUICK_LOOK_RING : orcQuickLookOutlineIds(account);
  }
  if (BUILD_FORMAT_AVRO && route.root === "file" && route.file.kind === "avroFile") {
    const subject = avroQuickLookSubject(route.file.page);
    const account = subject === null ? null : drawnQuickLookAccount(session, subject);
    return account === null ? NO_QUICK_LOOK_RING : avroQuickLookOutlineIds(account);
  }
  // Iceberg, Delta and Hudi answer nothing, and answer it here rather than by
  // falling through: their own pictures carry no identity at all (the contract
  // has no variant for a partition of any of the three), and a member file's
  // picture is Parquet's, whose ids these Outlines qualify with the identity
  // that owns them. Reaching the Parquet branch below would ring ids no Iceberg,
  // Delta or Hudi Outline ever mints.
  if (BUILD_FORMAT_ICEBERG && route.root === "file" && route.file.kind === "icebergTable") {
    return ICEBERG_QUICK_LOOK_OUTLINE_IDS;
  }
  if (BUILD_FORMAT_DELTA && route.root === "file" && route.file.kind === "deltaTable") {
    return DELTA_QUICK_LOOK_OUTLINE_IDS;
  }
  if (BUILD_FORMAT_HUDI && route.root === "file" && route.file.kind === "hudiTable") {
    return HUDI_QUICK_LOOK_OUTLINE_IDS;
  }
  const page = addressedParquetPage(route);
  const subject = page === null ? null : parquetQuickLookSubject(page);
  const account = subject === null
    ? null
    : drawnQuickLookAccount(session, subject, addressedFileReference(route));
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
  const paimonFilePage = session.data.targetKind === "paimonTable"
    ? session.data.sessionProjection.currentRevisionPage
    : null;
  const paimonOutlinePages = session.data.targetKind === "paimonTable"
    ? session.data.sessionProjection.outlineAccountPages
    : null;
  const quickLookRing = useMemo(
    () => projectQuickLookOutlineRing(session),
    [routeKey, session.data.quickLook, session.ui.quickLookExpanded, paimonFilePage, paimonOutlinePages],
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
              (row.route || row.activation) && "is-navigable",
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
