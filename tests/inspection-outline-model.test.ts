import { describe, expect, test } from "bun:test";
import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import {
  makeMockColumnChunks,
  makeMockPaimonEntries,
  makeMockParquetPages,
  mockOverview,
  mockPaimonManifests,
  mockPaimonOverview,
  mockQueryResult,
  mockRowGroups,
} from "../src/mockData";
import type {
  InspectionRoute,
  InspectionSessionBinding,
  PaimonInspectorData,
  PaimonManifestPage,
} from "../src/types";
import {
  inspectionOutlineAncestorIds,
  projectInspectionOutline,
} from "../src/components/workbench/inspectionOutlineModel";
import {
  InspectionSessionOutline,
  activateInspectionOutlineRow,
  activateInspectionOutlineRowFromKey,
  inspectionOutlineRowVisual,
  loadInspectionOutlineRow,
  resolveInspectionOutlineExpandedIds,
} from "../src/components/workbench/InspectionSessionOutline";
import { I18nProvider } from "../src/i18n";
import {
  projectInspectionNavigation,
  type InspectionNavigationLabels,
} from "../src/components/workbench/inspectionNavigationModel";
import { parquetPageCollectionKey } from "../src/workbench/previewScope";
import {
  createInspectionOutlineDisclosureState,
  revealInspectionOutlineRoute,
  retainInspectionOutlineTabState,
  toggleInspectionOutlineDisclosure,
} from "../src/workbench/outlineDisclosureState";
import { fixtureReference } from "./paimonFixtureReferences";
import { structureWindowRows } from "../src/workbench/inspectionPaging";
import { windowOffsetFor } from "../src/shared/paging";

const labels: InspectionNavigationLabels = {
  ariaLabel: "Outline",
  fileOverview: "File",
  schema: "Schema",
  rowGroups: "Row Groups",
  query: "Query",
  run: "Run",
  runSummary: "Summary",
  plans: "Plans",
  queryScanAccount: "Query Scan Account",
  arrow: "Arrow",
  rowGroup: (ordinal) => `Row Group #${ordinal}`,
  rowGroupRange: (start, end) => `Row Groups ${start}-${end}`,
  columnChunk: (ordinal) => `Column Chunk #${ordinal}`,
  columnRange: (start, end) => `Columns ${start}-${end}`,
  page: (ordinal, kind) => `Page #${ordinal}${kind ? ` ${kind}` : ""}`,
  pageRange: (start, end) => `Pages ${start}-${end}`,
  storedPayload: "Stored payload",
  orcStripes: "Stripes",
  orcStripe: (value) => `Stripe ${value}`,
  orcColumn: (value) => `Column ${value}`,
  orcStream: (value) => `Stream ${value}`,
  loading: "Loading",
  snapshot: "Snapshot",
  currentRevision: "Current Revision",
  metadataLineage: "Metadata lineage",
  currentState: "Current state",
  manifests: "Manifests",
  manifestList: (role) => `${role} Manifest List`,
  manifestOccurrence: (ordinal, manifest) => `Occurrence ${ordinal} · ${manifest}`,
  sharedManifestArtifact: (manifest) => `Shared artifact · ${manifest}`,
  dataFiles: "Data files",
  dataFile: "Data file",
  revealDataFileIdentity: (fileName) => `Reveal data file · ${fileName}`,
  layout: "Layout",
  partitionIdentity: "Partition identity",
  unpartitioned: "Unpartitioned",
  bucketCoordinate: (mode, bucket) => `${mode} · bucket ${bucket}`,
  changelog: "Changelog",
  indexes: "Indexes",
  deletionVectors: "Deletion vectors",
  manifestRange: (start, end) => `Manifests ${start}-${end}`,
  entryRange: (start, end) => `Entries ${start}-${end}`,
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
      hasError: false,
      closing: false,
    },
    route,
    data: {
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

function paimonSession({
  route = {
    root: "file",
    file: { kind: "paimonTable", page: { page: "overview" } },
  },
  data = {},
  actions,
}: {
  route?: InspectionRoute;
  data?: Partial<PaimonInspectorData>;
  actions?: InspectionSessionBinding["actions"];
} = {}): InspectionSessionBinding {
  const manifests: PaimonManifestPage = {
    status: "available",
    offset: 0,
    limit: 100,
    total: mockPaimonManifests.length,
    items: mockPaimonManifests,
  };
  return {
    tab: {
      tabId: "paimon-tab",
      kind: "file",
      route: route.root === "run" ? { root: "query" } : route,
      sessionId: "paimon-session",
      targetKind: "paimonTable",
      sourceName: mockPaimonOverview.sourceName,
      sourcePath: mockPaimonOverview.sourcePath,
      sourceRevision: mockPaimonOverview.sourceRevision,
      fileSize: mockPaimonOverview.fileSize,
      modifiedAt: mockPaimonOverview.modifiedAt,
      openedAt: "2026-08-08T00:00:00Z",
      duplicateOrdinal: 1,
      hasError: false,
      closing: false,
    },
    route,
    data: legacyPaimonData({
      targetKind: "paimonTable",
      overview: mockPaimonOverview,
      manifests,
      manifestEntries: {},
      nested: null,
      nestedOrc: null,
      nestedAvro: null,
      preview: null,
      pageDetail: null,
      query: null,
      ...data,
    }),
    latestRun: null,
    ui: {
      activeSection: "overview",
      selectedRowGroup: null,
      selectedColumn: null,
      busy: null,
      error: null,
      errorCategory: null,
      queryDraft: "select * from data",
    },
    actions: actions ?? ({} as InspectionSessionBinding["actions"]),
  };
}

/**
 * A Paimon Session with no Bound Revision projection, which is the state the
 * Outline's legacy Manifest path answers for.
 *
 * `PaimonInspectorData` declares `sessionProjection` as always present and the
 * only producer builds one unconditionally, so this shape does not occur — but
 * `inspectionOutlineModel` still branches on its absence through a cast that
 * widens the field back to optional, and the tests below are that branch's only
 * coverage. Keeping the widening in one named place is what makes the reach
 * visible; see the note in the suite header.
 */
function legacyPaimonData(
  data: Omit<PaimonInspectorData, "sessionProjection">,
): PaimonInspectorData {
  return data as unknown as PaimonInspectorData;
}

function nestedLevels(rowGroupTotal = 3): NonNullable<PaimonInspectorData["nested"]> {
  const columns = makeMockColumnChunks(0);
  const pages = makeMockParquetPages(0, 0);
  return {
    rowGroups: mockRowGroups.slice(0, Math.min(rowGroupTotal, 100)),
    rowGroupOffset: 0,
    rowGroupLimit: 100,
    rowGroupTotal,
    columnPaths: Object.fromEntries(columns.map((column) => [
      column.ordinal,
      column.path,
    ])),
    columnChunks: {
      0: { status: "available", offset: 0, limit: 100, total: columns.length, items: columns },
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
  };
}

function manifestAt(ordinal: number) {
  return {
    ...mockPaimonManifests[0],
    reference: `mf-${ordinal}`,
    fileName: `manifest-${ordinal}`,
    entryCount: 250,
  };
}

function entryAt(ordinal: number) {
  const base = makeMockPaimonEntries("mf-0")[0];
  return {
    ...base,
    ordinal,
    fileName: `data-${ordinal}.parquet`,
    drillIn: { status: "available" as const, fileReference: `df-${ordinal}` },
  };
}

describe("full Inspection Outline projection", () => {
  test("starts with every structural branch collapsed", () => {
    const rows = projectInspectionOutline(session(), labels, new Set());
    expect(rows.map((row) => row.id)).toEqual(["file", "query"]);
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
        runId: mockQueryResult.runId,
      },
      route,
      data: { ...base.data, query: mockQueryResult },
      latestRun: mockQueryResult,
    };
    const rows = projectInspectionOutline(run, labels, new Set(["run"]));
    expect(rows.map((row) => row.id)).toEqual([
      "run",
      "run:summary",
      "run:plans",
      "run:query-scan-account",
      "run:arrow",
    ]);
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

describe("Paimon Inspection Outline projection", () => {
  test("is default-collapsed instead of falling back to the current trace", () => {
    const rows = projectInspectionOutline(paimonSession(), labels, new Set());
    expect(rows.map((row) => row.id)).toEqual(["file", "query"]);
  });

  test("projects Snapshot, every captured field, and every loaded Manifest", () => {
    const rows = projectInspectionOutline(
      paimonSession(),
      labels,
      new Set(["file", "schema", "manifests"]),
    );
    expect(rows.some((row) => row.id === "snapshot")).toBe(true);
    expect(rows.filter((row) => row.id.startsWith("paimon-schema-field:")))
      .toHaveLength(mockPaimonOverview.fields.length);
    expect(rows.filter((row) => row.id.startsWith("manifest:")))
      .toHaveLength(mockPaimonManifests.length);
    expect(rows.filter((row) => row.id.startsWith("manifest:"))
      .every((row) => row.depth === 2)).toBe(true);
    expect(rows.some((row) => row.id.startsWith("manifest-page:"))).toBe(false);
  });

  test("keeps legacy Manifest entries action-only until identity evidence is loaded", () => {
    const entries = makeMockPaimonEntries("mf-0");
    const rows = projectInspectionOutline(
      paimonSession({
        data: {
          manifestEntries: {
            "mf-0": {
              status: "available",
              manifest: "mf-0",
              manifestFileName: mockPaimonManifests[0].fileName,
              offset: 0,
              limit: 100,
              total: entries.length,
              items: entries,
              entries: { status: "decoded" },
            },
          },
        },
      }),
      labels,
      new Set([
        "file",
        "manifests",
        "manifest:mf-0",
      ]),
    );
    const dataFiles = rows.filter((row) => row.id.startsWith("data-file:mf-0:"));
    expect(dataFiles).toHaveLength(entries.length);
    expect(dataFiles.every((row) => row.depth === 3)).toBe(true);
    expect(rows.some((row) => row.id.startsWith("entry-page:"))).toBe(false);
    expect(dataFiles.every((row) => row.route === null)).toBe(true);
    expect(dataFiles[0].activation).toEqual({
      kind: "dataFile",
      manifest: "mf-0",
      entry: entries[0].ordinal,
    });
  });

  test("loads an unloaded single entry page from its Manifest disclosure", async () => {
    const manifest = { ...manifestAt(0), entryCount: 5 };
    const route: InspectionRoute = {
      root: "file",
      file: {
        kind: "paimonTable",
        page: {
          page: "data-file",
          dataFileIdentityReference: fixtureReference("id-2"),
          manifest: manifest.reference,
          entry: 2,
          fileReference: "df-2",
          within: null,
        },
      },
    };
    const calls: Array<[string, number]> = [];
    const actions = {
      targetKind: "paimonTable",
      loadManifestEntryPage: async (reference: string, offset: number) => {
        calls.push([reference, offset]);
      },
      // A stub with only the members this projection exercises; the cast goes
      // through `unknown` because it is deliberately not the whole surface.
    } as unknown as InspectionSessionBinding["actions"];
    const current = paimonSession({
      route,
      actions,
      data: {
        overview: { ...mockPaimonOverview, manifestCount: 1 },
        manifests: { status: "available", offset: 0, limit: 100, total: 1, items: [manifest] },
      },
    });

    expect(inspectionOutlineAncestorIds(current)).toEqual([
      "file",
      "manifests",
      `manifest:${manifest.reference}`,
    ]);
    const collapsed = projectInspectionOutline(
      current,
      labels,
      new Set(["file", "manifests"]),
    );
    const manifestRow = collapsed.find(
      (row) => row.id === `manifest:${manifest.reference}`,
    )!;
    expect(manifestRow.loadOnExpand).toEqual({
      kind: "manifestEntries",
      manifest: manifest.reference,
      offset: 0,
    });
    await loadInspectionOutlineRow(current, manifestRow, () => {
      throw new Error("Manifest disclosure must not navigate");
    });
    expect(calls).toEqual([[manifest.reference, 0]]);

    const expanded = projectInspectionOutline(
      { ...current, ui: { ...current.ui, busy: "manifests" } },
      labels,
      new Set(["file", "manifests", `manifest:${manifest.reference}`]),
    );
    expect(expanded.find((row) => row.id === `entry-loading:${manifest.reference}`))
      .toMatchObject({ label: "Loading", depth: 3, placeholder: true });
    expect(expanded.some((row) => row.id.startsWith("entry-page:"))).toBe(false);
    expect(expanded.find(
      (row) => row.id === `data-file:${manifest.reference}:2`,
    )).toMatchObject({ current: true, depth: 3 });

    const settled = projectInspectionOutline(
      current,
      labels,
      new Set(["file", "manifests", `manifest:${manifest.reference}`]),
    );
    expect(settled.some((row) => row.id.startsWith("entry-loading:"))).toBe(false);

    const expandedRange = projectInspectionOutline(
      current,
      labels,
      new Set([
        "file",
        "manifests",
        `manifest:${manifest.reference}`,
        `entry-page:${manifest.reference}:0:4`,
      ]),
    );
    expect(expandedRange.filter(
      (row) => row.id === `data-file:${manifest.reference}:2`,
    )).toEqual([
      expect.objectContaining({ current: true, depth: 3 }),
    ]);
  });

  test("keeps the bounded entry page when the retained single page is incomplete", () => {
    const entries = makeMockPaimonEntries("mf-0").slice(0, 4);
    const rows = projectInspectionOutline(
      paimonSession({
        data: {
          manifestEntries: {
            "mf-0": {
              status: "available",
              manifest: "mf-0",
              manifestFileName: mockPaimonManifests[0].fileName,
              offset: 0,
              limit: 100,
              total: 5,
              items: entries,
              entries: { status: "decoded" },
            },
          },
        },
      }),
      labels,
      new Set(["file", "manifests", "manifest:mf-0"]),
    );

    expect(rows.find((row) => row.id === "entry-page:mf-0:0:4"))
      .toMatchObject({ depth: 3, expandable: true, expanded: false });
    expect(rows.some((row) => row.id.startsWith("data-file:mf-0:"))).toBe(false);
  });

  test("retains an exact current data-file Route outside loaded pages and exposes nested Parquet addresses", () => {
    const route: InspectionRoute = {
      root: "file",
      file: {
        kind: "paimonTable",
        page: {
          page: "data-file",
          dataFileIdentityReference: fixtureReference("id-current"),
          manifest: "mf-current",
          entry: 742,
          fileReference: "df-current",
          within: { page: "row-group", rowGroup: 2 },
        },
      },
    };
    const current = paimonSession({ route, data: { nested: nestedLevels() } });
    const ancestors = inspectionOutlineAncestorIds(current);
    expect(ancestors).toEqual([
      "file",
      "manifests",
      "manifest:mf-current",
      "data-file:mf-current:742",
      "nested-row-groups:mf-current:742",
    ]);
    const rows = projectInspectionOutline(
      current,
      labels,
      new Set(ancestors),
    );
    expect(rows.some((row) => row.id === "manifest:mf-current")).toBe(true);
    const dataFile = rows.find((row) => row.id === "data-file:mf-current:742");
    expect(dataFile?.route).toEqual({
      root: "file",
      file: {
        kind: "paimonTable",
        page: {
          page: "data-file",
          dataFileIdentityReference: fixtureReference("id-current"),
          manifest: "mf-current",
          entry: 742,
          fileReference: "df-current",
          within: null,
        },
      },
    });
    const groups = rows.filter((row) => row.id.startsWith(
      "nested-row-group:mf-current:742:",
    ));
    expect(groups).toHaveLength(3);
    expect(groups[2].route).toEqual(route);
  });

  test("uses existing Paimon actions for lazy Manifest and Data File activation", async () => {
    const entries = makeMockPaimonEntries("mf-0");
    const calls: string[] = [];
    const actions = {
      targetKind: "paimonTable",
      loadManifestPage: async (offset: number) => { calls.push(`manifests:${offset}`); },
      selectManifest: async (manifest: string) => { calls.push(`manifest:${manifest}`); },
      loadManifestEntryPage: async (manifest: string, offset: number) => {
        calls.push(`entries:${manifest}:${offset}`);
      },
      selectDataFile: async (manifest: string, entry: { ordinal: number }) => {
        calls.push(`data:${manifest}:${entry.ordinal}`);
      },
      // A stub with only the members this projection exercises; the cast goes
      // through `unknown` because it is deliberately not the whole surface.
    } as unknown as InspectionSessionBinding["actions"];
    const current = paimonSession({
      actions,
      data: {
        manifestEntries: {
          "mf-0": {
            status: "available",
            manifest: "mf-0",
            manifestFileName: mockPaimonManifests[0].fileName,
            offset: 0,
            limit: 100,
            total: entries.length,
            items: entries,
            entries: { status: "decoded" },
          },
        },
      },
    });
    const rows = projectInspectionOutline(
      current,
      labels,
      new Set([
        "file",
        "manifests",
        "manifest:mf-0",
      ]),
    );
    const manifest = rows.find((row) => row.id === "manifest:mf-1")!;
    const dataFile = rows.find((row) => row.id === "data-file:mf-0:0")!;
    const navigated: InspectionRoute[] = [];
    await activateInspectionOutlineRow(current, manifest, (route) => navigated.push(route));
    await activateInspectionOutlineRow(current, dataFile, (route) => navigated.push(route));
    expect(calls).toEqual(["manifest:mf-1", "data:mf-0:0"]);
    expect(navigated).toEqual([]);

    calls.length = 0;
    expect(
      activateInspectionOutlineRowFromKey(
        "Enter",
        current,
        manifest,
        (route) => navigated.push(route),
      ),
    ).toBe(true);
    expect(
      activateInspectionOutlineRowFromKey(
        "Enter",
        current,
        dataFile,
        (route) => navigated.push(route),
      ),
    ).toBe(true);
    expect(
      activateInspectionOutlineRowFromKey(
        " ",
        current,
        manifest,
        (route) => navigated.push(route),
      ),
    ).toBe(false);
    await Promise.resolve();
    expect(calls).toEqual(["manifest:mf-1", "data:mf-0:0"]);
    expect(navigated).toEqual([]);
  });
});

describe("paged Paimon Outline addresses", () => {
  test("reprojects every Manifest page from total/offset and loads the selected offset", async () => {
    const calls: number[] = [];
    const actions = {
      targetKind: "paimonTable",
      loadManifestPage: async (offset: number) => { calls.push(offset); },
    } as InspectionSessionBinding["actions"];
    const firstPage = Array.from({ length: 100 }, (_, index) => manifestAt(index));
    const first = paimonSession({
      actions,
      data: {
        overview: { ...mockPaimonOverview, manifestCount: 250 },
        manifests: { status: "available", offset: 0, limit: 100, total: 250, items: firstPage },
      },
    });
    const ranges = projectInspectionOutline(
      first,
      labels,
      new Set(["file", "manifests"]),
    );
    expect(ranges.filter((row) => row.id.startsWith("manifest-page:"))
      .map((row) => row.id)).toEqual([
      "manifest-page:0:99",
      "manifest-page:100:199",
      "manifest-page:200:249",
    ]);
    const secondRange = ranges.find((row) => row.id === "manifest-page:100:199")!;
    expect(secondRange.loadOnExpand).toEqual({ kind: "manifests", offset: 100 });
    const navigated: InspectionRoute[] = [];
    await loadInspectionOutlineRow(first, secondRange, (route) => navigated.push(route));
    expect(calls).toEqual([100]);
    expect(navigated).toEqual([]);

    const secondPage = Array.from({ length: 100 }, (_, index) => manifestAt(100 + index));
    const replaced = paimonSession({
      data: {
        overview: { ...mockPaimonOverview, manifestCount: 250 },
        manifests: { status: "available", offset: 100, limit: 100, total: 250, items: secondPage },
      },
    });
    const opened = projectInspectionOutline(
      replaced,
      labels,
      new Set(["file", "manifests", "manifest-page:100:199"]),
    );
    expect(opened.filter((row) => row.id.startsWith("manifest:mf-")))
      .toHaveLength(100);
    expect(opened.some((row) => row.id === "manifest:mf-199")).toBe(true);
  });

  test("keeps Manifest page fanout bounded through hierarchical ranges", () => {
    const total = 100_000_001;
    const rows = projectInspectionOutline(
      paimonSession({
        data: {
          overview: { ...mockPaimonOverview, manifestCount: total },
          manifests: { status: "available", offset: 0, limit: 100, total, items: [] },
        },
      }),
      labels,
      new Set(["file", "manifests"]),
    );
    const top = rows.filter((row) => row.id.startsWith("manifest-page-range:"));
    expect(top.length).toBeGreaterThan(0);
    expect(top.length).toBeLessThanOrEqual(500);
  });

  test("pages Manifest entries independently and preserves a current entry outside the retained page", async () => {
    const manifest = manifestAt(0);
    const entries = Array.from({ length: 100 }, (_, index) => entryAt(index));
    const route: InspectionRoute = {
      root: "file",
      file: {
        kind: "paimonTable",
        page: {
          page: "data-file",
          dataFileIdentityReference: fixtureReference("id-242"),
          manifest: manifest.reference,
          entry: 242,
          fileReference: "df-242",
          within: null,
        },
      },
    };
    const calls: Array<[string, number]> = [];
    const actions = {
      targetKind: "paimonTable",
      loadManifestEntryPage: async (reference: string, offset: number) => {
        calls.push([reference, offset]);
      },
      // A stub with only the members this projection exercises; the cast goes
      // through `unknown` because it is deliberately not the whole surface.
    } as unknown as InspectionSessionBinding["actions"];
    const current = paimonSession({
      route,
      actions,
      data: {
        overview: { ...mockPaimonOverview, manifestCount: 1 },
        manifests: { status: "available", offset: 0, limit: 100, total: 1, items: [manifest] },
        manifestEntries: {
          [manifest.reference]: {
            status: "available",
            manifest: manifest.reference,
            manifestFileName: manifest.fileName,
            offset: 0,
            limit: 100,
            total: 250,
            items: entries,
            entries: { status: "decoded" },
          },
        },
      },
    });
    const ancestors = inspectionOutlineAncestorIds(current);
    expect(ancestors).toEqual([
      "file",
      "manifests",
      `manifest:${manifest.reference}`,
      `entry-page:${manifest.reference}:200:249`,
    ]);
    const rows = projectInspectionOutline(current, labels, new Set(ancestors));
    expect(rows.find((row) => row.id === `data-file:${manifest.reference}:242`))
      .toMatchObject({ current: true, expandable: false, expanded: false });
    const second = rows.find(
      (row) => row.id === `entry-page:${manifest.reference}:100:199`,
    )!;
    await loadInspectionOutlineRow(current, second, () => {
      throw new Error("entry disclosure must not navigate");
    });
    expect(calls).toEqual([[manifest.reference, 100]]);
  });

  test("keeps the current data file visible after its entry cache is evicted", () => {
    const manifest = { ...manifestAt(0), entryCount: 250 };
    const route: InspectionRoute = {
      root: "file",
      file: {
        kind: "paimonTable",
        page: {
          page: "data-file",
          dataFileIdentityReference: fixtureReference("id-142"),
          manifest: manifest.reference,
          entry: 142,
          fileReference: "df-142",
          within: null,
        },
      },
    };
    const current = paimonSession({
      route,
      data: {
        overview: { ...mockPaimonOverview, manifestCount: 250 },
        manifests: {
          status: "available",
          offset: 0,
          limit: 100,
          total: 250,
          items: [manifest, ...Array.from(
            { length: 99 },
            (_, index) => manifestAt(index + 1),
          )],
        },
        manifestEntries: {},
      },
    });
    const ancestors = inspectionOutlineAncestorIds(current);
    // Nothing is retained, so the width is the one the read will ask for — the
    // Evidence window, 50 by default (ADR-0078). It used to be a private 100,
    // which meant the range a reader opened was replaced by two narrower ones
    // the moment the page arrived, losing the disclosure they had just made.
    expect(ancestors).toContain(`entry-page:${manifest.reference}:100:149`);

    const rows = projectInspectionOutline(current, labels, new Set(ancestors));
    expect(rows.find(
      (row) => row.id === `data-file:${manifest.reference}:142`,
    )).toMatchObject({ current: true });
  });

  test("predicts the range a load will land in, so disclosure survives the load", () => {
    // The bug this pins: the Outline used to guess a private width of 100 when
    // nothing was retained, while the read it triggered asked for the Evidence
    // window. Opening `entry-page:mf-0:100:199` fetched rows 100–149, the tree
    // redrew as `:100:149` and `:150:199`, and the node the reader had just
    // opened no longer existed — so the press looked like it did nothing.
    const manifest = { ...manifestAt(0), entryCount: 250 };
    const route: InspectionRoute = {
      root: "file",
      file: {
        kind: "paimonTable",
        page: {
          page: "data-file",
          dataFileIdentityReference: fixtureReference("id-142"),
          manifest: manifest.reference,
          entry: 142,
          fileReference: "df-142",
          within: null,
        },
      },
    };
    const manifests = {
      status: "available" as const,
      offset: 0,
      limit: structureWindowRows(),
      total: 1,
      items: [manifest],
    };
    const predicted = inspectionOutlineAncestorIds(paimonSession({
      route,
      data: {
        overview: { ...mockPaimonOverview, manifestCount: 1 },
        manifests,
        manifestEntries: {},
      },
    }));
    const offset = windowOffsetFor(142, structureWindowRows());
    const settled = inspectionOutlineAncestorIds(paimonSession({
      route,
      data: {
        overview: { ...mockPaimonOverview, manifestCount: 1 },
        manifests,
        manifestEntries: {
          [manifest.reference]: {
            status: "available",
            manifest: manifest.reference,
            manifestFileName: manifest.fileName,
            offset,
            limit: structureWindowRows(),
            total: 250,
            items: Array.from(
              { length: structureWindowRows() },
              (_, index) => entryAt(offset + index),
            ),
            entries: { status: "decoded" },
          },
        },
      },
    }));
    expect(predicted).toEqual(settled);
  });

  test("levels Schema fields and entry ranges by what they are, not what their id spells", () => {
    // The Manifest reference is part of every entry id below, so an id-matched
    // level would read these data-file ranges as Manifests.
    const manifest = { ...manifestAt(0), reference: "manifest-0000.avro" };
    const current = paimonSession({
      data: {
        overview: { ...mockPaimonOverview, manifestCount: 1 },
        manifests: { status: "available", offset: 0, limit: 100, total: 1, items: [manifest] },
      },
    });
    const rows = projectInspectionOutline(current, labels, new Set([
      "file",
      "schema",
      "manifests",
      `manifest:${manifest.reference}`,
    ]));
    const field = rows.find((row) => row.id === "paimon-schema-field:0")!;
    expect(field).toMatchObject({ route: null, level: "schema" });
    expect(inspectionOutlineRowVisual(current, field))
      .toEqual({ icon: "schema", tone: "schema" });
    const range = rows.find(
      (row) => row.id === `entry-page:${manifest.reference}:0:49`,
    )!;
    expect(range).toMatchObject({ route: null, level: "data-file" });
    expect(inspectionOutlineRowVisual(current, range))
      .toEqual({ icon: "dataFile", tone: "data-file" });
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
    const bucket = revealInspectionOutlineRoute(
      createInspectionOutlineDisclosureState(),
      "bucket-route",
      new Set(["file", "current-revision", "layout", "bucket"]),
    );
    const manifest = revealInspectionOutlineRoute(
      createInspectionOutlineDisclosureState(),
      "manifest-route",
      new Set(["file", "current-revision", "manifests", "entry"]),
    );
    let tabs: ReadonlyMap<string, typeof bucket> = new Map();
    tabs = retainInspectionOutlineTabState(tabs, "tab-bucket", bucket);
    tabs = retainInspectionOutlineTabState(tabs, "tab-manifest", manifest);

    expect(tabs.get("tab-bucket")?.expandedIds.has("bucket")).toBe(true);
    expect(tabs.get("tab-bucket")?.expandedIds.has("entry")).toBe(false);
    expect(tabs.get("tab-manifest")?.expandedIds.has("entry")).toBe(true);
  });

  test("the legacy projection never attributes the current file's evidence to a sibling", () => {
    const manifest = manifestAt(0);
    const entries = [entryAt(0), entryAt(1)];
    const route: InspectionRoute = {
      root: "file",
      file: {
        kind: "paimonTable",
        page: {
          page: "data-file",
          dataFileIdentityReference: fixtureReference("id-1"),
          manifest: manifest.reference,
          entry: 1,
          fileReference: "df-1",
          within: null,
        },
      },
    };
    const current = paimonSession({
      route,
      data: {
        overview: { ...mockPaimonOverview, manifestCount: 1 },
        manifests: { status: "available", offset: 0, limit: 100, total: 1, items: [manifest] },
        manifestEntries: {
          [manifest.reference]: {
            status: "available",
            manifest: manifest.reference,
            manifestFileName: manifest.fileName,
            offset: 0,
            limit: 100,
            total: 2,
            items: entries,
            entries: { status: "decoded" },
          },
        },
        nested: nestedLevels(),
      },
    });
    const rows = projectInspectionOutline(current, labels, new Set([
      "file",
      "manifests",
      `manifest:${manifest.reference}`,
      `data-file:${manifest.reference}:0`,
    ]));
    expect(inspectionOutlineAncestorIds(current)).toEqual([
      "file",
      "manifests",
      `manifest:${manifest.reference}`,
    ]);
    expect(rows.some((row) => row.id.startsWith("entry-page:"))).toBe(false);
    expect(rows.find((row) => row.id === `data-file:${manifest.reference}:0`))
      .toMatchObject({ expandable: false, expanded: false });
    expect(rows.find((row) => row.id === `data-file:${manifest.reference}:1`))
      .toMatchObject({ expandable: true, expanded: false });
  });

  test("does not advertise disclosure for an uncached nested Row Group", () => {
    const route: InspectionRoute = {
      root: "file",
      file: {
        kind: "paimonTable",
        page: {
          page: "data-file",
          dataFileIdentityReference: fixtureReference("id-current"),
          manifest: "mf-current",
          entry: 742,
          fileReference: "df-current",
          within: { page: "row-group", rowGroup: 100 },
        },
      },
    };
    const current = paimonSession({ route, data: { nested: nestedLevels(101) } });
    const rows = projectInspectionOutline(
      current,
      labels,
      new Set(inspectionOutlineAncestorIds(current)),
    );
    expect(rows.find(
      (row) => row.id === "nested-row-group:mf-current:742:100",
    )).toMatchObject({ current: true, expandable: false, expanded: false });
  });

  test("the tree owns an accessible name independently of its nav wrapper", () => {
    const markup = renderToStaticMarkup(createElement(
      I18nProvider,
      null,
      createElement(InspectionSessionOutline, {
        session: session(),
        labels,
        onNavigate: () => undefined,
      }),
    ));
    expect(markup).toContain('role="tree" aria-label="Outline"');
  });
});
