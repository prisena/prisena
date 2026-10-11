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
import { offeredRunPages } from "../src/workbench/runPages";
import { PARQUET_PAGES, mockOverview, parquetDocument, recordedListing } from "./documentFixtures";
import { fileTabBinding, sessionBinding } from "./sessionFixtures";
import { mockQueryRun } from "./tabularFixtures";

const completeFormatFrontends = createCompleteFormatFrontendsForTest();

const labels: InspectionNavigationLabels = {
  ariaLabel: "Outline",
  revision: "Revision",
  query: "Query",
  run: "Run",
  runSummary: "Summary",
  plans: "Plans",
  arrow: "Arrow",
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
      ...base, status: "failed", requestId: null, error: "boom",
    } } } }), [outlineRowId("file"), outlineRowId("row-groups")]);
    expect(failed.find((row) => row.kind === "status")).toMatchObject({
      label: "Could not list Row Groups: boom", listMore: "row-groups",
    });
    const cut = rows(session({ document: { outline: { "row-groups": {
      ...loaded(rowGroupsListing), truncated: true, more: null,
    } } } }), [outlineRowId("file"), outlineRowId("row-groups")]);
    expect(cut.at(-3)).toMatchObject({ label: "Truncated", placeholder: true });
  });

  test("marks the current page, and reveals only the listings already delivered", () => {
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
    // An unlisted page reveals nothing; the reveal lists nothing.
    const unlisted = session({ route: route("row-group:0"),
      document: { descriptors: { "row-group:0": rowGroupsListing.nodes[0]!.deferredPage! } } });
    expect(inspectionOutlineAncestorIds(unlisted)).toEqual([]);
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
  test("a produced Run exposes exactly the shared pages its evidence offers", () => {
    const runTab = {
      ...fileTabBinding(),
      kind: "run" as const,
      tabId: "run-tab",
      runId: mockQueryRun.runId,
      route: { root: "run" as const, page: "summary" as const },
      producer: null,
    };
    const current: InspectionSessionBinding = { ...sessionBinding({ tab: runTab, runSnapshot: mockQueryRun }),
      runPages: offeredRunPages(mockQueryRun) };
    const projected = rows(current, ["run"]);
    expect(projected.map((row) => row.id)).toEqual(["run", "run:summary", "run:plans", "run:arrow"]);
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
