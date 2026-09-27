import { describe, expect, test } from "bun:test";
import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import {
  makeMockColumnChunks,
  makeMockParquetPages,
  mockOverview,
  mockRowGroups,
} from "../src/mockData";
import type {
  InspectionRoute,
  InspectionSessionBinding,
} from "../src/types";
import {
  inspectionOutlineAncestorIds,
  projectInspectionOutline as projectInspectionOutlineWith,
} from "../src/components/workbench/inspectionOutlineModel";
import {
  InspectionSessionOutline,
  inspectionOutlineRowVisual,
  loadInspectionOutlineRow,
  resolveInspectionOutlineExpandedIds,
} from "../src/components/workbench/InspectionSessionOutline";
import { I18nProvider } from "../src/i18n";
import {
  projectInspectionNavigation as projectInspectionNavigationWith,
  projectQuickInspectionNavigation as projectQuickInspectionNavigationWith,
  type InspectionNavigationLabels,
} from "../src/components/workbench/inspectionNavigationModel";
import {
  FormatFrontendProvider,
  createReducedFormatFrontendsForTest,
  createCompleteFormatFrontendsForTest,
  createFixedFormatCapabilityStore,
  type FormatCapabilities,
} from "../src/formats/frontend";

const completeFormatFrontends = createCompleteFormatFrontendsForTest();
/** Test-local default: production call sites read the live realm directory. */
const projectQuickInspectionNavigation = (
  a0: Parameters<typeof projectQuickInspectionNavigationWith>[0], a1: Parameters<typeof projectQuickInspectionNavigationWith>[1],
  capabilities: Parameters<typeof projectQuickInspectionNavigationWith>[2] = completeFormatFrontends,
) => projectQuickInspectionNavigationWith(a0, a1, capabilities);

/** Test-local default: production call sites read the live realm directory. */
const projectInspectionNavigation = (
  a0: Parameters<typeof projectInspectionNavigationWith>[0], a1: Parameters<typeof projectInspectionNavigationWith>[1],
  capabilities: Parameters<typeof projectInspectionNavigationWith>[2] = completeFormatFrontends,
) => projectInspectionNavigationWith(a0, a1, capabilities);

/** Test-local default: production call sites read the live realm directory. */
const projectInspectionOutline = (
  a0: Parameters<typeof projectInspectionOutlineWith>[0], a1: Parameters<typeof projectInspectionOutlineWith>[1], a2: Parameters<typeof projectInspectionOutlineWith>[2],
  capabilities: Parameters<typeof projectInspectionOutlineWith>[3] = completeFormatFrontends,
) => projectInspectionOutlineWith(a0, a1, a2, capabilities);

import { parquetPageCollectionKey } from "../src/workbench/previewScope";
import {
  createInspectionOutlineDisclosureState,
  revealInspectionOutlineRoute,
  retainInspectionOutlineTabState,
  toggleInspectionOutlineDisclosure,
} from "../src/workbench/outlineDisclosureState";
import { structureWindowRows } from "../src/workbench/inspectionPaging";
import { mockQueryRun } from "./tabularFixtures";
import { offeredRunPages } from "../src/workbench/runPages";

const labels: InspectionNavigationLabels = {
  ariaLabel: "Outline",
  fileOverview: "File",
  schema: "Schema",
  rowGroups: "Row Groups",
  revision: "Revision",
  query: "Query",
  run: "Run",
  runSummary: "Summary",
  plans: "Plans",
  arrow: "Arrow",
  rowGroup: (ordinal) => `Row Group #${ordinal}`,
  rowGroupRange: (start, end) => `Row Groups ${start}-${end}`,
  columnChunk: (ordinal) => `Column Chunk #${ordinal}`,
  columnRange: (start, end) => `Columns ${start}-${end}`,
  page: (ordinal, kind) => `Page #${ordinal}${kind ? ` ${kind}` : ""}`,
  pageRange: (start, end) => `Pages ${start}-${end}`,
  storedPayload: "Stored payload",
  loading: "Loading",
  counted: (label, count) => `${label} · ${count}`,
};

function session(
  route: InspectionSessionBinding["route"] = {
    root: "file",
    file: { kind: "parquetFile", page: { page: "overview" } },
  },
  rowGroupCount = mockOverview.rowGroupCount,
): InspectionSessionBinding {
  const overview = { ...mockOverview, rowGroupCount };
  return {
    tab: {
      tabId: "file-tab",
      kind: "file",
      route: route.root === "run" ? { root: "query" } : route,
      sessionId: "session-1",
      targetKind: "parquetFile",
      sourceName: "demo.parquet",
      sourcePath: "/demo.parquet",
      sourceRevision: "revision-1",
      fileSize: 1,
      modifiedAt: "2026-08-08T00:00:00Z",
      openedAt: "2026-08-08T00:00:00Z",
      duplicateOrdinal: 1,
      presentation: { state: "live" as const },
      resourceReport: "notReported" as const,
      producer: null,
      hasError: false,
      closing: false,
    },
    route,
    data: {
      quickLook: {},
      targetKind: "parquetFile",
      overview,
      rowGroups: [],
      rowGroupOffset: 0,
      rowGroupLimit: 100,
      rowGroupTotal: rowGroupCount,
      columnPaths: {},
      columnChunks: {},
      pages: {},
      preview: null,
      pageDetail: null,
      query: null,
    },
    latestRun: null,
    ui: {
      quickLookExpanded: [],
      quickLookHover: null,
      quickLookRowFilter: {},
      activeSection: "overview",
      selectedRowGroup: null,
      selectedColumn: null,
      busy: null,
      error: null,
      errorCategory: null,
      queryDraft: "select * from data",
    },
    actions: {} as InspectionSessionBinding["actions"],
  };
}

describe("full Inspection Outline projection", () => {
  test("Quick Access routes use the retained Session producer when the mutable default is unavailable", () => {
    const current = {
      ...session(),
      producer: {
        workerGroupId: "prisena.plugin.parquet.v1",
        entryReference: "parquet-entry",
        epochReference: "parquet-entry:1",
      },
    };
    const unscoped = {
      forProvider: (provider: { workerGroupId: string }) => {
        expect(provider.workerGroupId).toBe("prisena.plugin.parquet.v1");
        return completeFormatFrontends;
      },
      projectRoute: () => { throw new Error("No frontend module for parquetFile"); },
    } as unknown as FormatCapabilities;
    expect(projectQuickInspectionNavigation(current, labels, unscoped).map((item) => item.id))
      .toContain("file");
    expect(projectInspectionOutline(current, labels, new Set(), unscoped).map((item) => item.id))
      .toContain("file");
  });

  test("filters Parquet routes and Query through a reduced function snapshot", () => {
    const admitted = createReducedFormatFrontendsForTest({
      declared: [
        "parquet.recognize",
        "parquet.open",
        "parquet.row-groups",
      ],
    });
    const current = session({
      root: "file",
      file: { kind: "parquetFile", page: { page: "row-group", rowGroup: 0 } },
    });
    const navigation = projectInspectionNavigation(current, labels, admitted);
    const file = navigation.find((node) => node.id === "file");

    expect(navigation.map((node) => node.id)).toEqual(["file", "revision"]);
    expect(file?.children.map((node) => node.id)).toEqual(["row-groups"]);
    expect(file?.children[0]?.children[0]).toMatchObject({
      id: "row-group:0",
      route: { file: { page: { page: "row-group", rowGroup: 0 } } },
    });
    expect(projectQuickInspectionNavigation(current, labels, admitted).map((item) => item.id))
      .not.toContain("query");
  });

  test("starts with every structural branch collapsed", () => {
    const rows = projectInspectionOutline(session(), labels, new Set());
    expect(rows.map((row) => row.id)).toEqual(["file", "revision", "query"]);
    expect(rows[0]).toMatchObject({ expandable: true, expanded: false });
  });

  test("keeps Results in its Tool instead of projecting a duplicate Run leaf", () => {
    const base = session();
    const route = { root: "run", page: "summary" } as const;
    const run: InspectionSessionBinding = {
      ...base,
      tab: {
        ...base.tab,
        tabId: "run-tab",
        kind: "run",
        route,
        runId: mockQueryRun.runId,
        producer: null,
      },
      route,
      runSnapshot: mockQueryRun,
      runPages: offeredRunPages(mockQueryRun),
      data: { ...base.data, query: mockQueryRun },
      latestRun: mockQueryRun,
    };
    const rows = projectInspectionOutline(run, labels, new Set(["run"]));
    expect(rows.map((row) => row.id)).toEqual([
      "run",
      "run:summary",
      "run:plans",
      "run:arrow",
    ]);
    // Results is a route of the Run Result Tool, never an Outline leaf.
    expect(offeredRunPages(mockQueryRun)).not.toContain("results");
  });

  test("a produced Run exposes exactly the shared pages its evidence offers", () => {
    const base = session();
    const producer = { workerGroupId: "prisena.plugin.parquet.v1",
      entryReference: "entry-a", epochReference: "entry-a:1" };
    const route = { root: "run", page: "summary" } as const;
    const run: InspectionSessionBinding = {
      ...base,
      producer,
      tab: { ...base.tab, kind: "run", tabId: "run-tab", runId: mockQueryRun.runId,
        producer, route },
      route,
      runSnapshot: mockQueryRun,
      runPages: ["summary", "plans", "arrow"],
      data: { ...base.data, query: mockQueryRun },
    };
    const rows = projectInspectionOutline(run, labels, new Set(["run"]));
    expect(rows.map(row => row.id)).toEqual([
      "run", "run:summary", "run:plans", "run:arrow",
    ]);
    expect(rows[1]?.route).toEqual(route);
    expect(rows[2]?.route).toEqual({ root: "run", page: "plans" });
    expect(rows.some(row => row.id === "run:results")).toBe(false);
    const summaryOnly = projectInspectionOutline({ ...run, runPages: ["summary"] },
      labels, new Set(["run"]));
    expect(summaryOnly.map(row => row.id)).toEqual(["run", "run:summary"]);
  });

  test("maps typed structural kinds to stable icons instead of coloring by depth", () => {
    const parquet = session();
    const rows = projectInspectionOutline(
      parquet,
      labels,
      new Set(["file", "row-groups", "row-group-range:0:99"]),
    );
    expect(inspectionOutlineRowVisual(
      parquet,
      rows.find((row) => row.id === "file")!,
    )).toEqual({ icon: "parquet", tone: "file" });
    expect(inspectionOutlineRowVisual(
      parquet,
      rows.find((row) => row.id === "schema")!,
    )).toEqual({ icon: "schema", tone: "schema" });
    expect(inspectionOutlineRowVisual(
      parquet,
      rows.find((row) => row.id === "row-group:0")!,
    )).toEqual({ icon: "rowGroup", tone: "row-group" });
    expect(inspectionOutlineRowVisual(
      parquet,
      rows.find((row) => row.id === "query")!,
    )).toEqual({ icon: "query", tone: "query" });
  });

  test("states the structural level of a range row instead of leaving it to the id", () => {
    const parquet = session();
    const rows = projectInspectionOutline(
      parquet,
      labels,
      new Set(["file", "row-groups"]),
    );
    const range = rows.find((row) => row.id === "row-group-range:0:99")!;
    expect(range).toMatchObject({ route: null, level: "row-group" });
    expect(inspectionOutlineRowVisual(parquet, range))
      .toEqual({ icon: "rowGroup", tone: "row-group" });
    // Renaming the id must not repaint the row: the declared level decides.
    expect(inspectionOutlineRowVisual(parquet, { ...range, id: "span:0:99" }))
      .toEqual({ icon: "rowGroup", tone: "row-group" });
  });

  test("keeps 320 Row Group addresses reachable behind bounded ranges", () => {
    const rows = projectInspectionOutline(
      session(),
      labels,
      new Set(["file", "row-groups"]),
    );
    const ranges = rows.filter((row) => row.id.startsWith("row-group-range:"));
    expect(ranges.map((row) => row.id)).toEqual([
      "row-group-range:0:99",
      "row-group-range:100:199",
      "row-group-range:200:299",
      "row-group-range:300:319",
    ]);
    expect(rows.some((row) => row.id.startsWith("row-group:"))).toBe(false);

    const opened = projectInspectionOutline(
      session(),
      labels,
      new Set(["file", "row-groups", "row-group-range:300:319"]),
    );
    const groups = opened.filter((row) => row.id.startsWith("row-group:"));
    expect(groups).toHaveLength(20);
    expect(groups[0].id).toBe("row-group:300");
    expect(groups.at(-1)?.id).toBe("row-group:319");
  });

  test("projects the complete captured Schema rather than only current ancestry", () => {
    const rows = projectInspectionOutline(
      session(),
      labels,
      new Set(["file", "schema"]),
    );
    const fieldIds = new Set(rows
      .filter((row) => row.id.startsWith("schema-field:"))
      .map((row) => row.id));
    for (const field of mockOverview.schema) {
      expect(fieldIds.has(`schema-field:${field.id}`)).toBe(true);
    }
    expect(fieldIds.has("schema-field:payment.tip_amount")).toBe(false);

    const paymentExpanded = projectInspectionOutline(
      session(),
      labels,
      new Set(["file", "schema", "schema-field:payment"]),
    );
    expect(paymentExpanded.some(
      (row) => row.id === "schema-field:payment.tip_amount",
    )).toBe(true);
  });

  test("bounds very large collections behind 100-item range nodes", () => {
    const large = session(undefined, 1_001);
    const ranges = projectInspectionOutline(
      large,
      labels,
      new Set(["file", "row-groups"]),
    ).filter((row) => row.id.startsWith("row-group-range:"));
    expect(ranges).toHaveLength(11);
    expect(ranges[0].id).toBe("row-group-range:0:99");

    const opened = projectInspectionOutline(
      large,
      labels,
      new Set(["file", "row-groups", "row-group-range:0:99"]),
    );
    expect(opened.filter((row) => row.id.startsWith("row-group:"))).toHaveLength(100);
  });

  test("scopes Column ranges to their owning Row Group", () => {
    const base = session(undefined, 2);
    const wide: InspectionSessionBinding = {
      ...base,
      data: base.data.targetKind === "parquetFile"
        ? {
            ...base.data,
            overview: base.data.overview
              ? { ...base.data.overview, leafColumnCount: 501 }
              : null,
          }
        : base.data,
    };
    const rows = projectInspectionOutline(
      wide,
      labels,
      new Set(["file", "row-groups", "row-group:0", "row-group:1"]),
    );
    const ranges = rows.filter((row) => row.id.startsWith("column-range:"));
    // A Column range node is one Evidence window wide, so it names the window's
    // last ordinal rather than a fixed hundred.
    const last = structureWindowRows() - 1;
    expect(ranges.some((row) => row.id === `column-range:0:0:${last}`)).toBe(true);
    expect(ranges.some((row) => row.id === `column-range:1:0:${last}`)).toBe(true);
    expect(new Set(ranges.map((row) => row.id)).size).toBe(ranges.length);

    const oneOpened = projectInspectionOutline(
      wide,
      labels,
      new Set([
        "file",
        "row-groups",
        "row-group:0",
        "row-group:1",
        `column-range:0:0:${structureWindowRows() - 1}`,
      ]),
    );
    expect(oneOpened.filter((row) => row.id.startsWith("column:0:")))
      .toHaveLength(structureWindowRows());
    expect(oneOpened.filter((row) => row.id.startsWith("column:1:"))).toHaveLength(0);
  });

  test("expands the ancestors of the active structural route", () => {
    const active = session({
      root: "file",
      file: {
        kind: "parquetFile",
        page: { page: "row-group", rowGroup: 123 },
      },
    });
    const ancestors = inspectionOutlineAncestorIds(active);
    expect(ancestors).toEqual([
      "file",
      "row-groups",
      "row-group-range:100:199",
    ]);
    const rows = projectInspectionOutline(active, labels, new Set(ancestors));
    expect(rows.find((row) => row.id === "row-group:123")).toMatchObject({
      current: true,
      expanded: false,
    });
  });

  test("projects Stored payload directly under Page without an Introspect route", () => {
    const rowGroups = [mockRowGroups[0]];
    const columns = makeMockColumnChunks(0);
    const pages = makeMockParquetPages(0, 0);
    const route = {
      root: "file",
      file: {
        kind: "parquetFile",
        page: {
          page: "page-stored-payload",
          rowGroup: 0,
          column: 0,
          parquetPage: pages[0].ordinal,
        },
      },
    } as const;
    const base = session(route, 1);
    const active: InspectionSessionBinding = {
      ...base,
      data: base.data.targetKind === "parquetFile"
        ? {
            ...base.data,
            rowGroups,
            columnChunks: {
              0: {
                status: "available",
                offset: 0,
                limit: 100,
                total: columns.length,
                items: columns,
              },
            },
            pages: {
              [parquetPageCollectionKey(0, 0)]: {
                status: "available",
                rowGroup: 0,
                column: 0,
                offset: 0,
                limit: 100,
                total: pages.length,
                items: pages,
                warnings: [],
              },
            },
          }
        : base.data,
    };
    const ancestors = inspectionOutlineAncestorIds(active);
    expect(ancestors).toContain("page:0:0:0");
    const rows = projectInspectionOutline(active, labels, new Set(ancestors));
    expect(rows.find((row) => row.id === "page:0:0:0:stored-payload"))
      .toMatchObject({ label: "Stored payload", current: true });

    const throughPages = createReducedFormatFrontendsForTest({
      declared: [
        "parquet.recognize",
        "parquet.open",
        "parquet.row-groups",
        "parquet.column-chunks",
        "parquet.pages",
      ],
    });
    const reduced = projectInspectionOutline(
      active,
      labels,
      new Set(ancestors),
      throughPages,
    );
    expect(reduced.some((row) => row.id === "query")).toBe(false);
    expect(reduced.some((row) => row.id === "page:0:0:0:stored-payload"))
      .toBe(false);
    expect(reduced.find((row) => row.id === "page:0:0:0")).toMatchObject({
      expandable: false,
      expanded: false,
      loadOnExpand: undefined,
    });

    const throughRowGroups = createReducedFormatFrontendsForTest({
      declared: [
        "parquet.recognize",
        "parquet.open",
        "parquet.row-groups",
      ],
    });
    const rowGroupRows = projectInspectionOutline(
      active,
      labels,
      new Set(["file", "row-groups"]),
      throughRowGroups,
    );
    expect(rowGroupRows.find((row) => row.id === "row-group:0")).toMatchObject({
      expandable: false,
      expanded: false,
      loadOnExpand: undefined,
    });
    const wide: InspectionSessionBinding = {
      ...active,
      data: active.data.targetKind === "parquetFile" && active.data.overview
        ? {
            ...active.data,
            overview: { ...active.data.overview, leafColumnCount: 501 },
            columnChunks: {},
          }
        : active.data,
    };
    const blockedRanges = projectInspectionOutline(
      wide,
      labels,
      new Set(["file", "row-groups", "row-group:0"]),
      throughRowGroups,
    );
    expect(blockedRanges.some((row) => row.id.startsWith("column-range:")))
      .toBe(false);
    expect(blockedRanges.every((row) => (
      row.loadOnExpand?.kind !== "parquetColumnChunks"
    ))).toBe(true);

    const throughColumns = createReducedFormatFrontendsForTest({
      declared: [
        "parquet.recognize",
        "parquet.open",
        "parquet.row-groups",
        "parquet.column-chunks",
      ],
    });
    const columnRows = projectInspectionOutline(
      active,
      labels,
      new Set(["file", "row-groups", "row-group:0"]),
      throughColumns,
    );
    expect(columnRows.find((row) => row.id === "column:0:0")).toMatchObject({
      expandable: false,
      expanded: false,
      loadOnExpand: undefined,
    });
  });

  test("uses hierarchical ranges so even enormous collections have bounded fanout", () => {
    const total = 100_000_001;
    const large = session(undefined, total);
    const top = projectInspectionOutline(
      large,
      labels,
      new Set(["file", "row-groups"]),
    ).filter((row) => row.depth === 2 && row.id.startsWith("row-group-range:"));
    expect(top).toHaveLength(2);
    expect(top[0].id).toBe("row-group-range:0:99999999");

    const second = projectInspectionOutline(
      large,
      labels,
      new Set(["file", "row-groups", "row-group-range:0:99999999"]),
    ).filter((row) => row.depth === 3 && row.id.startsWith("row-group-range:"));
    expect(second).toHaveLength(100);
    expect(second[0].id).toBe("row-group-range:0:999999");

    const active = session({
      root: "file",
      file: {
        kind: "parquetFile",
        page: { page: "row-group", rowGroup: 12_345_678 },
      },
    }, total);
    expect(inspectionOutlineAncestorIds(active)).toEqual([
      "file",
      "row-groups",
      "row-group-range:0:99999999",
      "row-group-range:12000000:12999999",
      "row-group-range:12340000:12349999",
      "row-group-range:12345600:12345699",
    ]);
  });
});

describe("Outline disclosure ownership and accessibility", () => {
  test("loads Column paths through Outline without swapping the Editor window", async () => {
    const calls: Array<[number, number, "route" | "outline" | undefined]> = [];
    const actions = {
      targetKind: "parquetFile",
      loadColumnChunkPage: async (
        rowGroup: number,
        offset: number,
        owner?: "route" | "outline",
      ) => {
        calls.push([rowGroup, offset, owner]);
      },
    } as InspectionSessionBinding["actions"];
    const current = { ...session(), actions };
    const rows = projectInspectionOutline(
      current,
      labels,
      new Set(["file", "row-groups", "row-group-range:0:99"]),
    );
    const rowGroup = rows.find((row) => row.id === "row-group:0")!;
    const navigated: InspectionRoute[] = [];
    await loadInspectionOutlineRow(current, rowGroup, (route) => navigated.push(route));
    expect(calls).toEqual([[0, 0, "outline"]]);
    expect(navigated).toEqual([]);

    const wide: InspectionSessionBinding = {
      ...current,
      data: current.data.targetKind === "parquetFile"
        ? {
            ...current.data,
            overview: current.data.overview
              ? { ...current.data.overview, leafColumnCount: 501 }
              : null,
          }
        : current.data,
    };
    const ranged = projectInspectionOutline(
      wide,
      labels,
      new Set([
        "file",
        "row-groups",
        "row-group-range:0:99",
        "row-group:0",
      ]),
    // The second Column range starts one Evidence window in, and the load it
    // carries asks for exactly that window.
    ).find((row) => row.id === `column-range:0:${structureWindowRows()}:${structureWindowRows() * 2 - 1}`)!;
    await loadInspectionOutlineRow(wide, ranged, (route) => navigated.push(route));
    expect(calls).toEqual([
      [0, 0, "outline"],
      [0, structureWindowRows(), "outline"],
    ]);
    expect(navigated).toEqual([]);
  });

  test("keeps a stable Column Chunk ordinal prefix after its column name loads", () => {
    const base = session();
    const columns = makeMockColumnChunks(0);
    const loaded: InspectionSessionBinding = {
      ...base,
      data: base.data.targetKind === "parquetFile"
        ? {
            ...base.data,
            columnChunks: {
              0: {
                status: "available",
                offset: 0,
                limit: 100,
                total: columns.length,
                items: columns,
              },
            },
          }
        : base.data,
    };
    const rows = projectInspectionOutline(
      loaded,
      labels,
      new Set([
        "file",
        "row-groups",
        "row-group-range:0:99",
        "row-group:0",
      ]),
    );
    expect(rows.find((row) => row.id === "column:0:0")?.label)
      .toBe("Column Chunk #0 · vendor_id");
    expect(rows.find((row) => row.id === "column:0:1")?.label)
      .toBe("Column Chunk #1 · pickup_at");
  });

  test("shares retained Column paths with Outline and Quick Navigation", () => {
    const route: InspectionRoute = {
      root: "file",
      file: {
        kind: "parquetFile",
        page: { page: "column-chunk", rowGroup: 0, column: 1 },
      },
    };
    const base = session(route);
    const withDirectory: InspectionSessionBinding = {
      ...base,
      data: base.data.targetKind === "parquetFile"
        ? {
            ...base.data,
            columnPaths: {
              1: "pickup_at",
            },
            columnChunks: {},
          }
        : base.data,
    };
    const rows = projectInspectionOutline(
      withDirectory,
      labels,
      new Set(inspectionOutlineAncestorIds(withDirectory)),
    );
    expect(rows.find((row) => row.id === "column:0:1")?.label)
      .toBe("Column Chunk #1 · pickup_at");
    const navigation = projectInspectionNavigation(withDirectory, labels);
    expect(navigation[0].children[1].children[0].children[0]?.label)
      .toBe("pickup_at");
  });

  test("loads a non-addressed Column's Pages from disclosure without navigating", async () => {
    const calls: Array<[number, number, number, "route" | "outline" | undefined]> = [];
    const base = session();
    const current: InspectionSessionBinding = {
      ...base,
      actions: {
        targetKind: "parquetFile",
        loadParquetPagePage: async (rowGroup, column, offset, owner) => {
          calls.push([rowGroup, column, offset, owner]);
        },
      } as InspectionSessionBinding["actions"],
    };
    const rows = projectInspectionOutline(
      current,
      labels,
      new Set([
        "file",
        "row-groups",
        "row-group-range:0:99",
        "row-group:0",
      ]),
    );
    const column = rows.find((row) => row.id === "column:0:0")!;
    expect(column).toMatchObject({
      expandable: true,
      expanded: false,
      loadOnExpand: {
        kind: "parquetPages",
        rowGroup: 0,
        column: 0,
        offset: 0,
      },
    });
    const navigated: InspectionRoute[] = [];
    await loadInspectionOutlineRow(current, column, (route) => navigated.push(route));
    expect(calls).toEqual([[0, 0, 0, "outline"]]);
    expect(navigated).toEqual([]);
  });

  test("projects cached Outline Pages under a non-addressed Column", () => {
    const base = session();
    const pages = makeMockParquetPages(0, 0);
    const withRetainedPages: InspectionSessionBinding = {
      ...base,
      outline: {
        pages: {
          [parquetPageCollectionKey(0, 0)]: {
            status: "available",
            rowGroup: 0,
            column: 0,
            offset: 0,
            limit: 100,
            total: pages.length,
            items: pages,
            warnings: [],
          },
        },
        pendingColumn: null,
        pendingPage: null,
      },
    };
    const rows = projectInspectionOutline(
      withRetainedPages,
      labels,
      new Set([
        "file",
        "row-groups",
        "row-group-range:0:99",
        "row-group:0",
        "column:0:0",
      ]),
    );
    expect(rows.find((row) => row.id === "column:0:0")).toMatchObject({
      expandable: true,
      expanded: true,
      loadOnExpand: undefined,
    });
    expect(rows.some((row) => row.id.startsWith("page:0:0:"))).toBe(true);
  });

  test("shows Outline loading only beneath the requested Column", () => {
    const base = session();
    const loading: InspectionSessionBinding = {
      ...base,
      outline: {
        pages: {},
        pendingColumn: null,
        pendingPage: { rowGroup: 0, column: 0, offset: 0 },
      },
    };
    const rows = projectInspectionOutline(
      loading,
      labels,
      new Set([
        "file",
        "row-groups",
        "row-group-range:0:99",
        "row-group:0",
        "column:0:0",
        "column:0:1",
      ]),
    );
    expect(rows.find((row) => row.id === "column:0:0"))
      .toMatchObject({ expandable: true, expanded: true });
    expect(rows.find((row) => row.id === "column:0:1"))
      .toMatchObject({
        expandable: true,
        expanded: false,
        loadOnExpand: {
          kind: "parquetPages",
          rowGroup: 0,
          column: 1,
          offset: 0,
        },
      });
    expect(rows.some((row) => row.id === "page-loading:0:0")).toBe(true);
    expect(rows.some((row) => row.id === "page-loading:0:1")).toBe(false);
  });

  test("keeps an addressed Column expandable after its Route load settles", () => {
    const route: InspectionRoute = {
      root: "file",
      file: {
        kind: "parquetFile",
        page: { page: "column-chunk", rowGroup: 0, column: 0 },
      },
    };
    const base = session(route);
    const loading: InspectionSessionBinding = {
      ...base,
      ui: { ...base.ui, busy: "pages" },
    };
    const expanded = new Set([
      "file",
      "row-groups",
      "row-group-range:0:99",
      "row-group:0",
      "column:0:0",
    ]);
    const loadingRows = projectInspectionOutline(loading, labels, expanded);
    expect(loadingRows.find((row) => row.id === "column:0:0"))
      .toMatchObject({ expandable: true, expanded: true });
    expect(loadingRows.some((row) => row.id === "page-loading:0:0")).toBe(true);

    const readyRows = projectInspectionOutline(base, labels, expanded);
    expect(readyRows.find((row) => row.id === "column:0:0"))
      .toMatchObject({
        expandable: true,
        expanded: false,
        loadOnExpand: {
          kind: "parquetPages",
          rowGroup: 0,
          column: 0,
          offset: 0,
        },
      });
    expect(readyRows.some((row) => row.id === "page-loading:0:0")).toBe(false);
  });

  test("retains previously revealed Route branches while marking the new path current", () => {
    let disclosure = createInspectionOutlineDisclosureState();
    const pageAncestors = new Set([
      "file",
      "row-groups",
      "row-group:8",
      "column:8:1",
    ]);
    disclosure = revealInspectionOutlineRoute(
      disclosure,
      "page-route",
      pageAncestors,
    );
    const pageExpanded = resolveInspectionOutlineExpandedIds(
      disclosure.expandedIds,
      pageAncestors,
    );
    expect(pageExpanded).toEqual(new Set([
      "file",
      "row-groups",
      "row-group:8",
      "column:8:1",
    ]));

    const rowGroupAncestors = new Set(["file", "row-groups", "row-group:42"]);
    disclosure = revealInspectionOutlineRoute(
      disclosure,
      "row-group-route",
      rowGroupAncestors,
    );
    const rowGroupExpanded = resolveInspectionOutlineExpandedIds(
      disclosure.expandedIds,
      rowGroupAncestors,
    );
    expect(rowGroupExpanded).toEqual(new Set([
      "file",
      "row-groups",
      "row-group:8",
      "column:8:1",
      "row-group:42",
    ]));

    disclosure = toggleInspectionOutlineDisclosure(
      disclosure,
      "row-group-route",
      rowGroupAncestors,
      "row-group:8",
      false,
    );
    expect(disclosure.expandedIds.has("row-group:8")).toBe(false);
  });

  test("keeps independent disclosure memory when the active Tab changes", () => {
    const rowGroup = revealInspectionOutlineRoute(
      createInspectionOutlineDisclosureState(),
      "row-group-route",
      new Set(["file", "row-groups", "row-group:3"]),
    );
    const field = revealInspectionOutlineRoute(
      createInspectionOutlineDisclosureState(),
      "schema-field-route",
      new Set(["file", "schema", "schema-field:payment"]),
    );
    let tabs: ReadonlyMap<string, typeof rowGroup> = new Map();
    tabs = retainInspectionOutlineTabState(tabs, "tab-row-group", rowGroup);
    tabs = retainInspectionOutlineTabState(tabs, "tab-schema-field", field);

    expect(tabs.get("tab-row-group")?.expandedIds.has("row-group:3")).toBe(true);
    expect(tabs.get("tab-row-group")?.expandedIds.has("schema-field:payment")).toBe(false);
    expect(tabs.get("tab-schema-field")?.expandedIds.has("schema-field:payment")).toBe(true);
  });

  test("the tree owns an accessible name independently of its nav wrapper", () => {
    const markup = renderToStaticMarkup(createElement(
      I18nProvider,
      null,
      createElement(
        FormatFrontendProvider,
        {
          store: createFixedFormatCapabilityStore(completeFormatFrontends),
          children: createElement(InspectionSessionOutline, {
            session: session(),
            labels,
            onNavigate: () => undefined,
          }),
        },
      ),
    ));
    expect(markup).toContain('role="tree" aria-label="Outline"');
  });
});
