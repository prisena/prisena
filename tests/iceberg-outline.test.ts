import { describe, expect, test } from "bun:test";
import { createCompleteFormatFrontendsForTest } from "../src/formats/frontend";

const completeFormatFrontends = createCompleteFormatFrontendsForTest();
/** Test-local default: production call sites read the live realm directory. */
const projectInspectionOutline = (
  a0: Parameters<typeof projectInspectionOutlineWith>[0], a1: Parameters<typeof projectInspectionOutlineWith>[1], a2: Parameters<typeof projectInspectionOutlineWith>[2],
  capabilities: Parameters<typeof projectInspectionOutlineWith>[3] = completeFormatFrontends,
) => projectInspectionOutlineWith(a0, a1, a2, capabilities);

import { mockIcebergOverview, mockIcebergPage } from "../src/api/icebergBrowserFixtures";
import {
  inspectionOutlineAncestorIds,
  projectInspectionOutline as projectInspectionOutlineWith,
} from "../src/components/workbench/inspectionOutlineModel";
import { loadInspectionOutlineRow } from "../src/components/workbench/InspectionSessionOutline";
import type { InspectionNavigationLabels } from "../src/components/workbench/inspectionNavigationModel";
import type { InspectionSessionBinding, IcebergPageRequest } from "../src/types";

const labels = {
  fileOverview: "Iceberg Overview",
  schema: "Schema",
  formatSchema: "File Schema",
  rowGroups: "Row Groups",
  rowGroup: (ordinal: number) => `Row Group #${ordinal}`,
  columnChunk: (ordinal: number) => `Column Chunk #${ordinal}`,
  page: (ordinal: number) => `Page #${ordinal}`,
  storedPayload: "Stored payload",
  orcStripes: "Stripes",
  orcStripe: (ordinal: number) => `Stripe ${ordinal}`,
  orcStream: (ordinal: number) => `Stream ${ordinal}`,
  revision: "Revision",
  query: "Query",
  loading: "Loading",
  iceberg: {
    boundSnapshot: "Bound Snapshot",
    schema: "Selected Schema",
    partitionSpecs: "Partition Specs",
    sortOrders: "Sort Orders",
    manifestOccurrences: "Manifest Occurrences",
    manifestArtifacts: "Manifest Artifacts",
    fileIdentities: "File Identities",
    retainedValues: "Retained Values",
    occurrence: (ordinal: string) => `Occurrence ${ordinal}`,
    entry: (ordinal: string) => `Entry ${ordinal}`,
  },
} as InspectionNavigationLabels;

function session(loads: Array<{ request: IcebergPageRequest; owner?: "route" | "outline" }>): InspectionSessionBinding {
  const overview = mockIcebergOverview();
  return {
    tab: {
      tabId: "iceberg-tab",
      kind: "file",
      route: { root: "file", file: { kind: "icebergTable", page: { page: "overview" } } },
      sessionId: overview.sessionId,
      targetKind: "icebergTable",
      sourceName: overview.sourceName,
      sourcePath: overview.sourcePath,
      sourceRevision: overview.sourceRevision,
      fileSize: overview.fileSize,
      modifiedAt: overview.modifiedAt,
      openedAt: "2026-08-30T00:00:00Z",
      duplicateOrdinal: 1,
      presentation: { state: "live" as const },
      resourceReport: "notReported" as const,
      hasError: false,
      closing: false,
    },
    route: { root: "file", file: { kind: "icebergTable", page: { page: "overview" } } },
    data: {
      quickLook: {},
      targetKind: "icebergTable",
      overview,
      revisionRoot: null,
      revisionRootPending: false,
      revisionRootError: null,
      currentPage: null,
      currentPagePending: null,
      currentPageError: null,
      outlinePages: {},
      retainedValue: null,
      retainedValuePending: false,
      retainedValueError: null,
      nested: null,
      nestedOrc: null,
      nestedAvro: null,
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
      queryDraft: "SELECT * FROM data",
    },
    actions: {
      targetKind: "icebergTable",
      loadRevisionPage: async (request, owner) => { loads.push({ request, owner }); },
    } as InspectionSessionBinding["actions"],
  };
}

describe("Iceberg independent Outline", () => {
  test("discloses format-native accounts through the Outline-owned request lane", async () => {
    const loads: Array<{ request: IcebergPageRequest; owner?: "route" | "outline" }> = [];
    const active = session(loads);
    const rows = projectInspectionOutline(active, labels, new Set(["file"]));
    expect(rows.map((row) => row.label)).toEqual([
      // The Outline root names the table the Session is bound to, not its Route.
      mockIcebergOverview().sourceName,
      "Bound Snapshot",
      "Selected Schema",
      "Partition Specs",
      "Sort Orders",
      "Manifest Occurrences",
      "Manifest Artifacts",
      "File Identities",
      "Retained Values",
      "Revision",
      "Query",
    ]);
    const artifacts = rows.find((row) => row.id === "iceberg-artifacts");
    if (!artifacts) throw new Error("manifest artifacts row");
    expect(artifacts.loadOnExpand?.kind).toBe("icebergAccount");
    await loadInspectionOutlineRow(active, artifacts, () => {});
    expect(loads).toEqual([{
      request: { kind: "manifestArtifacts", parentRef: null, offset: 0, limit: 50 },
      owner: "outline",
    }]);
  });

  test("reveals artifact and entry ancestors without treating occurrences as artifacts", () => {
    const active = session([]);
    const deep: InspectionSessionBinding = {
      ...active,
      route: {
        root: "file",
        file: {
          kind: "icebergTable",
          page: {
            page: "manifest-entry",
            manifestRef: "iceberg-0123456789abcdef01234567:manifest:0",
            entryRef: "iceberg-0123456789abcdef01234567:entry:0",
          },
        },
      },
    };
    expect(inspectionOutlineAncestorIds(deep)).toEqual([
      "file",
      "iceberg-artifacts",
      "iceberg-artifact:iceberg-0123456789abcdef01234567:manifest:0",
    ]);
  });

  test("reveals an active Parquet member through Page and Stored payload", () => {
    const identityPage = mockIcebergPage({
      kind: "fileIdentities",
      parentRef: null,
      offset: 0,
      limit: 50,
    });
    const identity = identityPage.items.find((item) => (
      item.kind === "fileIdentity" && item.fileFormat === "parquet"
    ));
    if (!identity || identity.kind !== "fileIdentity" || !identity.fileRef) {
      throw new Error("Parquet member fixture");
    }
    const base = session([]);
    if (base.data.targetKind !== "icebergTable") throw new Error("Iceberg session fixture");
    const active: InspectionSessionBinding = {
      ...base,
      route: {
        root: "file",
        file: {
          kind: "icebergTable",
          page: {
            page: "file-identity",
            identityRef: identity.fileIdentityRef,
            fileRef: identity.fileRef,
            fileFormat: "parquet",
            content: identity.content,
            within: {
              page: "page-stored-payload",
              rowGroup: 2,
              column: 3,
              parquetPage: 5,
            },
            physical: null,
          },
        },
      },
      data: { ...base.data, currentPage: identityPage },
    };
    const ancestors = inspectionOutlineAncestorIds(active);
    expect(ancestors).toEqual([
      "file",
      "iceberg-files",
      `iceberg-file:${identity.fileIdentityRef}`,
      `iceberg-member-row-groups:${identity.fileIdentityRef}`,
      `iceberg-member-row-group:${identity.fileIdentityRef}:2`,
      `iceberg-member-column:${identity.fileIdentityRef}:2:3`,
      `iceberg-member-page:${identity.fileIdentityRef}:2:3:5`,
    ]);
    const rows = projectInspectionOutline(active, labels, new Set(ancestors));
    expect(rows.map((row) => row.label)).toContain("Stored payload");
    expect(rows.map((row) => row.label)).toContain("Page #5");
  });
});
