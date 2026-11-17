import { operationFailureFromError } from "../src/api/operationFailure";
import { describe, expect, test } from "bun:test";
import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import {
  FormatFrontendProvider,
  createCompleteFormatFrontendsForTest,
  createFixedFormatCapabilityStore,
  createReducedFormatFrontendsForTest,
} from "../src/formats/frontend";
import { I18nProvider } from "../src/i18n";
import {
  InspectionSessionOutline,
  activateInspectionOutlineRow,
  inspectionOutlineRowVisual,
} from "../src/components/workbench/InspectionSessionOutline";
import {
  inspectionOutlineAncestorIds,
  outlineRowId,
  projectInspectionOutline,
  projectInspectionOutlineReveal,
  type InspectionOutlineRow,
} from "../src/components/workbench/inspectionOutlineModel";
import {
  projectQuickInspectionNavigation,
  type InspectionNavigationLabels,
} from "../src/components/workbench/inspectionNavigationModel";
import {
  createInspectionOutlineDisclosureState,
  reopenInspectionOutlineRoute,
  retainInspectionOutlineTabState,
  revealInspectionOutlineRoute,
  toggleInspectionOutlineDisclosure,
} from "../src/workbench/outlineDisclosureState";
import type {
  DocumentLinkTarget,
  DocumentOutlineChildren,
  InspectionRoute,
  InspectionSessionBinding,
} from "../src/types";
import { MAX_SESSION_OUTLINE_NODES } from "../src/workbench/documentState";
import { offeredRunAddresses } from "../src/workbench/runPages";
import { PARQUET_PAGES, mockOverview, operation, parquetDocument, recordedListing, recordedPage } from "./documentFixtures";
import { fileTabBinding, runExecution, sessionBinding } from "./sessionFixtures";
import { mockQueryRun } from "./tabularFixtures";

const completeFormatFrontends = createCompleteFormatFrontendsForTest();

const labels: InspectionNavigationLabels = {
  ariaLabel: "Outline",
  revision: "Revision",
  query: "Query",
  run: "Run",
  runResults: "Results",
  runRows: "Rows",
  runBatches: "Batches",
  runPlan: "Plan",
  runProfile: "Profile",
  runOperators: "Operators",
  runObservations: "Observations",
  loading: "Listing…",
  loadMore: "Load more",
  loadMoreAria: (label) => `Load more children of ${label}`,
  listFailed: (label, error) => `Could not list ${label}: ${error}`,
  truncated: "Truncated",
  counted: (label, count) => `${label} (${count})`,
};

const rowGroupsListing = recordedListing(parquetDocument, PARQUET_PAGES.rowGroupsOutline);

function loaded(listing: typeof rowGroupsListing, more = listing.more): DocumentOutlineChildren {
  return { status: "loaded", requestId: null, nodes: listing.nodes, more, truncated: false, error: null };
}

function route(pageId: string): InspectionRoute {
  return pageId === "overview"
    ? { root: "file", file: { kind: "parquetFile", page: { page: "overview" } } }
    : { root: "file", file: { kind: "parquetFile", page: { page: "document", pageId } } };
}

function session(overrides: Parameters<typeof sessionBinding>[0] = {}): InspectionSessionBinding {
  return sessionBinding(overrides);
}

function rows(current: InspectionSessionBinding, expanded: readonly string[] = [],
  capabilities = completeFormatFrontends): readonly InspectionOutlineRow[] {
  return projectInspectionOutline(current, labels, new Set(expanded), capabilities);
}

describe("the document Outline", () => {
  test("starts from the document's own outline, collapsed, with the Workbench's roots beside it", () => {
    const projected = rows(session());
    expect(projected.map((row) => [row.id, row.label, row.depth])).toEqual([
      [outlineRowId("file"), "File", 0],
      ["revision", "Revision", 0],
      ["query", "Query", 0],
    ]);
    expect(projected[0]).toMatchObject({ kind: "target", expandable: true, expanded: false, current: true });
  });

  test("opens the document's static children, stating each count the plugin gave", () => {
    const projected = rows(session(), [outlineRowId("file")]);
    expect(projected.map((row) => row.label)).toEqual([
      "File", "Schema (13)", "Row Groups (12)", "Revision", "Query",
    ]);
    const rowGroups = projected.find((row) => row.id === outlineRowId("row-groups"))!;
    // A lazily listed node lists its children only when the reader opens it.
    expect(rowGroups).toMatchObject({ expandable: true, expanded: false, listOnExpand: "row-groups" });
    expect(rowGroups.route).toEqual(route("row-groups"));
  });

  test("lists lazily listed children in place, and offers the rest by an explicit Load more", () => {
    const partial = { ...rowGroupsListing, nodes: rowGroupsListing.nodes.slice(0, 3) };
    const more = PARQUET_PAGES.rowGroupsOutline;
    const current = session({ document: { outline: { "row-groups": loaded(partial, more) } } });
    const projected = rows(current, [outlineRowId("file"), outlineRowId("row-groups")]);
    const listed = projected.filter((row) => row.depth === 2);
    expect(listed.map((row) => row.label)).toEqual(["Row Group #0 (15)", "Row Group #1 (15)", "Row Group #2 (15)", "Load more"]);
    const loadMore = listed.at(-1)!;
    expect(loadMore).toMatchObject({ kind: "status", listMore: "row-groups", ariaLabel: "Load more children of Row Groups" });
    // A listed Row Group is a deferred page: opening it records its descriptor.
    const first = listed[0]!;
    expect(first.deferredPage?.id).toBe("row-group:0");
    expect(first.route).toBeNull();
    expect(first.listOnExpand).toBe("row-group:0");
  });

  test("a listing in flight, failed or cut at the Session bound says which it is", () => {
    const base = { nodes: [], more: null, truncated: false, error: null } as const;
    const loading = rows(session({ document: { outline: { "row-groups": { ...base, status: "loading", requestId: "r1" } } } }),
      [outlineRowId("file"), outlineRowId("row-groups")]);
    expect(loading.find((row) => row.kind === "status")).toMatchObject({ label: "Listing…", placeholder: true });
    const failed = rows(session({ document: { outline: { "row-groups": {
      ...base, status: "failed", requestId: null, error: operationFailureFromError("boom"),
    } } } }), [outlineRowId("file"), outlineRowId("row-groups")]);
    expect(failed.find((row) => row.kind === "status")).toMatchObject({
      label: "Could not list Row Groups: boom", listMore: "row-groups",
    });
    const cut = rows(session({ document: { outline: { "row-groups": {
      ...loaded(rowGroupsListing), truncated: true, more: null,
    } } } }), [outlineRowId("file"), outlineRowId("row-groups")]);
    expect(cut.at(-3)).toMatchObject({ label: "Truncated", placeholder: true });
  });

  test("marks the current page and reveals the known path before its listing arrives", () => {
    const current = session({
      route: route("row-group:0"),
      document: {
        outline: { "row-groups": loaded(rowGroupsListing) },
        descriptors: { "row-group:0": rowGroupsListing.nodes[0]!.deferredPage! },
      },
    });
    expect(inspectionOutlineAncestorIds(current)).toEqual([outlineRowId("file"), outlineRowId("row-groups")]);
    const projected = rows(current, inspectionOutlineAncestorIds(current));
    expect(projected.filter((row) => row.current).map((row) => row.id)).toEqual([outlineRowId("row-group:0")]);
    // A direct page link has a real breadcrumb path before its Outline listing arrives.
    const unlisted = session({ route: route("row-group:0"),
      document: { descriptors: { "row-group:0": rowGroupsListing.nodes[0]!.deferredPage! } } });
    expect(inspectionOutlineAncestorIds(unlisted)).toEqual([outlineRowId("file"), outlineRowId("row-groups")]);
  });

  test("selects only the missing branch named by the full breadcrumb trail", () => {
    const current = session({ route: route("row-group:0"), document: {
      descriptors: { "row-group:0": rowGroupsListing.nodes[0]!.deferredPage! },
    } });
    expect(projectInspectionOutlineReveal(current)).toEqual({
      ancestorIds: [outlineRowId("file"), outlineRowId("row-groups")],
      listing: { nodeId: "row-groups", operation: PARQUET_PAGES.rowGroupsOutline, retainedNodes: 0 },
    });
    const complete = session({ route: current.route, document: {
      descriptors: current.document.descriptors, outline: { "row-groups": loaded(rowGroupsListing) },
    } });
    expect(projectInspectionOutlineReveal(complete).listing).toBeNull();
  });

  test("real listing trails outrank an unopened parent's placeholder descriptor", () => {
    const chunks = recordedListing(parquetDocument, operation("parquet.column-chunks", {
      rowGroup: 0, offset: 0, limit: 100, outline: true,
    }));
    const pages = recordedListing(parquetDocument, operation("parquet.pages", {
      rowGroup: 0, column: 0, offset: 0, limit: 100, outline: true,
    }));
    const chunk = chunks.nodes[0]!.deferredPage!;
    const page = pages.nodes[0]!.deferredPage!;
    const current = session({ route: route(page.id), document: {
      descriptors: {
        [page.id]: page,
        [chunk.id]: { ...chunk, breadcrumbs: [...chunk.breadcrumbs.slice(0, -1), { label: "Column Chunk #0" }] },
      },
      outline: { "row-groups": loaded(rowGroupsListing), "row-group:0": loaded(chunks) },
    } });
    const reveal = projectInspectionOutlineReveal(current);
    expect(reveal.ancestorIds).toEqual([
      outlineRowId("file"), outlineRowId("row-groups"), outlineRowId("row-group:0"), outlineRowId(chunk.id),
    ]);
    expect(reveal.listing?.nodeId).toBe(chunk.id);
  });

  test("follows a nested schema field through the group's own retained listing", () => {
    const schema = recordedListing(parquetDocument, PARQUET_PAGES.schemaOutline);
    const parent = schema.nodes.find((node) => node.label === "payment")!;
    const load = operation("parquet.schema", { fieldPath: "payment.type" });
    const page = recordedPage(parquetDocument, load, "schema-field:b65a31ff2460b325");
    const descriptor = { id: page.id, title: page.title, breadcrumbs: page.breadcrumbs, load };
    const current = session({ route: route(page.id), document: {
      descriptors: { [page.id]: descriptor }, outline: { schema: loaded(schema) },
    } });
    expect(projectInspectionOutlineReveal(current)).toEqual({
      ancestorIds: [outlineRowId("file"), outlineRowId("schema"), outlineRowId(parent.id)],
      listing: { nodeId: parent.id, operation: parent.more!, retainedNodes: schema.nodes.length },
    });
  });

  test("a repeated retained node id cannot make the reveal walk cycle", () => {
    const current = session({ route: route("row-group:0"), document: {
      descriptors: { "row-group:0": rowGroupsListing.nodes[0]!.deferredPage! },
      outline: { "row-groups": loaded({ nodes: [mockOverview.document.outline[0]!], more: null }) },
    } });
    expect(projectInspectionOutlineReveal(current)).toEqual({
      ancestorIds: [outlineRowId("file"), outlineRowId("row-groups")], listing: null,
    });
  });

  test("does not guess between two branches naming the same breadcrumb trail", () => {
    const root = mockOverview.document.outline[0]!;
    const rowGroups = root.children![1]!;
    const overview = { ...mockOverview, document: { ...mockOverview.document, outline: [{
      ...root, children: [...root.children!, { ...rowGroups, id: "ambiguous-row-groups" }],
    }] } };
    const current = session({ overview, route: route("row-group:0"), document: {
      descriptors: { "row-group:0": rowGroupsListing.nodes[0]!.deferredPage! },
    } });
    expect(projectInspectionOutlineReveal(current)).toEqual({ ancestorIds: [], listing: null });
  });

  test("stops automatic listing at loading, failure, truncation and the Session bound", () => {
    const base = loaded({ nodes: [], more: PARQUET_PAGES.rowGroupsOutline });
    const states: DocumentOutlineChildren[] = [
      { ...base, status: "loading", requestId: "in-flight" },
      { ...base, status: "failed", error: operationFailureFromError("failed") },
      { ...base, truncated: true },
      { ...base, more: null },
      { ...base, nodes: Array.from({ length: MAX_SESSION_OUTLINE_NODES }, (_, index) => ({
        id: `other-${index}`, label: "Other",
      })) },
    ];
    for (const state of states) {
      const current = session({ route: route("row-group:0"), document: {
        descriptors: { "row-group:0": rowGroupsListing.nodes[0]!.deferredPage! },
        outline: { "row-groups": state },
      } });
      expect(projectInspectionOutlineReveal(current).listing).toBeNull();
    }
    const lost = session({ route: route("row-group:0"), document: {
      descriptors: { "row-group:0": rowGroupsListing.nodes[0]!.deferredPage! },
    }, tab: fileTabBinding(mockOverview, { presentation: {
      state: "lost", entryReference: "entry", epochReference: "entry:1", directoryRevision: "2",
    } }) });
    expect(projectInspectionOutlineReveal(lost).listing).toBeNull();
  });

  test("activation opens a listed page, a deferred page through its link, or the next listing", () => {
    const opened: [string, DocumentLinkTarget, string][] = [];
    const listed: string[] = [];
    const navigated: InspectionRoute[] = [];
    const current = session({
      document: { outline: { "row-groups": loaded({ ...rowGroupsListing, nodes: rowGroupsListing.nodes.slice(0, 1) },
        PARQUET_PAGES.rowGroupsOutline) } },
      actions: {
        openDocumentLink: (from, target, label) => { opened.push([from, target, label]); },
        loadOutlineChildren: async (nodeId) => { listed.push(nodeId); },
      },
    });
    const projected = rows(current, [outlineRowId("file"), outlineRowId("row-groups")]);
    const byId = (id: string) => projected.find((row) => row.id === id)!;
    expect(activateInspectionOutlineRow(current, byId(outlineRowId("row-groups")), (next) => navigated.push(next))).toBe(true);
    expect(navigated).toEqual([route("row-groups")]);
    activateInspectionOutlineRow(current, byId(outlineRowId("row-group:0")), () => undefined);
    expect(opened).toEqual([["overview", { kind: "deferredPage", page: rowGroupsListing.nodes[0]!.deferredPage! }, "Row Group #0 (15)"]]);
    activateInspectionOutlineRow(current, projected.find((row) => row.kind === "status")!, () => undefined);
    expect(listed).toEqual(["row-groups"]);
  });

  test("a lost Session keeps its tree but offers no page and no listing", () => {
    const lost = session({ tab: fileTabBinding(mockOverview, { presentation: {
      state: "lost", entryReference: "entry", epochReference: "entry:1", directoryRevision: "2",
    } }) });
    const projected = rows(lost, [outlineRowId("file")]);
    expect(projected.filter((row) => row.route?.root === "file" || row.deferredPage !== null)).toEqual([]);
    expect(projected.some((row) => row.listOnExpand !== null)).toBe(false);
    expect(projected.map((row) => row.id)).toContain("revision");
    expect(projected.map((row) => row.id)).not.toContain("query");
  });

  test("a reduced build without Query offers no Query root", () => {
    const reduced = createReducedFormatFrontendsForTest({ declared: ["parquet.recognize", "parquet.open"] });
    const projected = rows(session(), [], reduced);
    expect(projected.map((row) => row.id)).toEqual([outlineRowId("file"), "revision"]);
  });

  test("row marks follow what a row stands for, never its depth", () => {
    const current = session();
    const projected = rows(current, [outlineRowId("file")]);
    const row = (id: string) => projected.find((candidate) => candidate.id === id)!;
    const visual = (id: string) => inspectionOutlineRowVisual(current, row(id));
    // A document row draws the icon its node names, in that level's tone.
    expect(visual(outlineRowId("file"))).toEqual({ icon: "parquet", tone: "file" });
    expect(visual(outlineRowId("schema"))).toEqual({ icon: "schema", tone: "schema" });
    expect(visual(outlineRowId("row-groups"))).toEqual({ icon: "rowGroup", tone: "level-1" });
    expect(visual("query")).toEqual({ icon: "query", tone: "query" });
    expect(visual("revision")).toEqual({ icon: "evidence", tone: "file" });
    // A name this build does not bind falls back to the row kind's mark.
    expect(inspectionOutlineRowVisual(current, { ...row(outlineRowId("schema")), icon: "notAnIcon" }))
      .toEqual({ icon: "page", tone: "page" });
    expect(inspectionOutlineRowVisual(current, { ...row(outlineRowId("file")), icon: "constructor" }).tone).toBe("file");
  });

  test("a node without its own icon draws the icon of the page it opens", () => {
    // The recorded listing names each Row Group's icon on the node itself.
    const recorded = rows(session({ document: { outline: { "row-groups": loaded(rowGroupsListing) } } }),
      [outlineRowId("file"), outlineRowId("row-groups")]);
    expect(recorded.find((row) => row.id === outlineRowId("row-group:0"))?.icon).toBe("rowGroup");
    // Without it, the deferred page's descriptor names the icon.
    const bare = { ...rowGroupsListing, nodes: rowGroupsListing.nodes.map(({ icon: _icon, ...node }) => node) };
    const current = session({ document: { outline: { "row-groups": loaded(bare) } } });
    const projected = rows(current, [outlineRowId("file"), outlineRowId("row-groups")]);
    const first = projected.find((row) => row.id === outlineRowId("row-group:0"))!;
    expect(first.icon).toBe(rowGroupsListing.nodes[0]!.deferredPage!.icon);
    expect(inspectionOutlineRowVisual(current, first)).toEqual({ icon: "rowGroup", tone: "level-1" });
  });
});

describe("Run Tabs and Quick Access", () => {
  test("a produced Run lists its page's addresses: Results, its phases and Profile (ADR-0182)", () => {
    const runTab = {
      ...fileTabBinding(),
      kind: "run" as const,
      tabId: "run-tab",
      runId: mockQueryRun.runId,
      displayOrdinal: 1,
      pinned: false,
      execution: runExecution({ runId: mockQueryRun.runId }),
      route: { root: "run" as const, view: "results" as const, part: "rows" as const },
      producer: null,
    };
    const current: InspectionSessionBinding = { ...sessionBinding({ tab: runTab, runSnapshot: mockQueryRun }),
      runAddresses: offeredRunAddresses(mockQueryRun, mockQueryRun.evidence) };
    const projected = rows(current, ["run", "run:results", "run:plan", "run:profile"]);
    expect(projected.map((row) => row.id)).toEqual([
      "run",
      "run:results", "run:results:rows", "run:results:batches",
      "run:plan", ...mockQueryRun.evidence.plan.artifacts.map((artifact) => `run:plan:${artifact.phase.nativeId}`),
      "run:profile", "run:profile:operators", "run:profile:observations",
    ]);
    expect(projected.filter((row) => row.current).map((row) => row.id)).toEqual(["run:results:rows"]);
  });

  test("Quick Access offers the pages the Session can open without a read", () => {
    const current = session({ document: { descriptors: { "row-group:0": rowGroupsListing.nodes[0]!.deferredPage! } } });
    const items = projectQuickInspectionNavigation(current, labels, completeFormatFrontends);
    expect(items.map((item) => item.label)).toEqual([
      mockOverview.document.title, "Schema", "Row Groups", "Row Groups › Row Group #0", "Revision", "Query",
    ]);
  });
});

describe("Outline disclosure ownership and accessibility", () => {
  test("keeps independent disclosure memory when the active Tab changes", () => {
    const rowGroup = revealInspectionOutlineRoute(
      createInspectionOutlineDisclosureState(),
      "row-group-route",
      new Set([outlineRowId("file"), outlineRowId("row-groups")]),
    );
    const field = revealInspectionOutlineRoute(
      createInspectionOutlineDisclosureState(),
      "schema-field-route",
      new Set([outlineRowId("file"), outlineRowId("schema")]),
    );
    let tabs: ReadonlyMap<string, typeof rowGroup> = new Map();
    tabs = retainInspectionOutlineTabState(tabs, "tab-row-group", rowGroup);
    tabs = retainInspectionOutlineTabState(tabs, "tab-schema-field", field);
    expect(tabs.get("tab-row-group")?.expandedIds.has(outlineRowId("row-groups"))).toBe(true);
    expect(tabs.get("tab-row-group")?.expandedIds.has(outlineRowId("schema"))).toBe(false);
    expect(tabs.get("tab-schema-field")?.expandedIds.has(outlineRowId("schema"))).toBe(true);
  });

  test("a Tab made active again reopens a path the reader shut on the same Route", () => {
    const ancestors = new Set([outlineRowId("file"), outlineRowId("row-groups")]);
    const revealed = revealInspectionOutlineRoute(createInspectionOutlineDisclosureState(), "row-group-route", ancestors);
    const shut = toggleInspectionOutlineDisclosure(revealed, "row-group-route", ancestors, outlineRowId("row-groups"), false);
    expect(shut.routeCollapse.ids.has(outlineRowId("row-groups"))).toBe(true);
    // Re-rendering the same Route keeps the reader's choice.
    expect(revealInspectionOutlineRoute(shut, "row-group-route", ancestors).routeCollapse.ids.size).toBe(1);
    // Coming back to the Tab does not.
    const reopened = reopenInspectionOutlineRoute(shut, "row-group-route", ancestors);
    expect(reopened.routeCollapse).toEqual({ routeKey: "row-group-route", ids: new Set() });
    expect([...ancestors].every((id) => reopened.expandedIds.has(id))).toBe(true);
    // A path nobody shut is left as it is.
    expect(reopenInspectionOutlineRoute(revealed, "row-group-route", ancestors)).toBe(revealed);
  });

  test("the tree owns an accessible name, and a Load more row names what it lists", () => {
    const current = session({ route: route("row-group:0"), document: {
      outline: { "row-groups": loaded({ ...rowGroupsListing, nodes: rowGroupsListing.nodes.slice(0, 1) },
        PARQUET_PAGES.rowGroupsOutline) },
      descriptors: { "row-group:0": rowGroupsListing.nodes[0]!.deferredPage! },
    } });
    const markup = renderToStaticMarkup(createElement(
      I18nProvider,
      null,
      createElement(FormatFrontendProvider, {
        store: createFixedFormatCapabilityStore(completeFormatFrontends),
        children: createElement(InspectionSessionOutline, { session: current, labels, onNavigate: () => undefined }),
      }),
    ));
    expect(markup).toContain('role="tree" aria-label="Outline"');
    expect(markup).toContain('aria-label="Load more children of Row Groups"');
    expect(markup).toContain('aria-current="location"');
  });
});
