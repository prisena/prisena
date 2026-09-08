import { describe, expect, test } from "bun:test";
import { renderToStaticMarkup } from "react-dom/server";
import { inspectorApi } from "../src/api";
import { normalizePaimonRowsPreview } from "../src/api/decode";
import { Pager } from "../src/components/table/Pager";
import { I18nProvider } from "../src/i18n";
import { paimonRoute } from "../src/workbench/inspectionRoute";
import { inspectionPreviewNextOffset, inspectionPreviewScopeForRoute, inspectionPreviewScopeKey } from "../src/workbench/previewScope";
import type { InspectionPreviewState } from "../src/types";
import { fixtureReference } from "./paimonFixtureReferences";

describe("Paimon logical Preview", () => {
  test("addresses table, partition and bucket without turning metadata or physical rows into table rows", () => {
    const partitionReference = fixtureReference<"partition">("paimon-partition-test-0");
    const bucketReference = fixtureReference<"bucket-coordinate">("paimon-bucket-coordinate-test-0");
    for (const page of ["overview", "snapshot", "schema", "current-revision", "data-files"] as const) {
      expect(inspectionPreviewScopeForRoute({ root: "file", file: paimonRoute({ page }) }))
        .toEqual({ kind: "paimon", scope: { kind: "table" } });
    }
    const partition = inspectionPreviewScopeForRoute({ root: "file", file: paimonRoute({ page: "layout", partitionReference }) });
    const bucket = inspectionPreviewScopeForRoute({ root: "file", file: paimonRoute({ page: "layout", partitionReference, bucketReference }) });
    expect(partition).toEqual({ kind: "paimon", scope: { kind: "partition", partitionReference } });
    expect(bucket).toEqual({ kind: "paimon", scope: { kind: "bucket", bucketReference } });
    expect(inspectionPreviewScopeKey(partition!)).not.toBe(inspectionPreviewScopeKey(bucket!));
    for (const page of ["manifests", "index", "changelog", "capabilities"] as const) {
      expect(inspectionPreviewScopeForRoute({ root: "file", file: paimonRoute({ page }) })).toBeNull();
    }
    expect(inspectionPreviewScopeForRoute({ root: "file", file: paimonRoute({
      page: "data-file", fileReference: "file-a", within: { page: "row-group", rowGroup: 2 },
    }) })).toEqual({ kind: "rowGroup", rowGroup: 2 });
  });

  const wire = () => ({ evidenceOrigin: "native", offset: 0, limit: 1, total: 2,
    totalIsExact: false, totalColumns: 1, byteLimited: false,
    columns: [{ name: "id", type: "Int32", typeFamily: "number" }], rows: [["1"]],
  });
  test("decodes bounded logical rows without inventing physical positions", () => {
    const decoded = normalizePaimonRowsPreview(wire(), 0, 1);
    expect(decoded.kind).toBe("rows");
    if (decoded.kind !== "rows") throw new Error("rows");
    expect(decoded.semantics).toBe("paimonLogicalRows");
    expect(decoded.totalIsExact).toBe(false);
    expect(decoded.positions).toEqual({ kind: "none" });
    expect("rowGroupOrdinals" in decoded).toBe(false);
    expect("pageOrdinals" in decoded).toBe(false);
    expect(() => normalizePaimonRowsPreview({ ...wire(), evidenceOrigin: "browserMock" }, 0, 1)).toThrow();
    expect(() => normalizePaimonRowsPreview({ ...wire(), total: 99 }, 0, 1)).toThrow();
    expect(() => normalizePaimonRowsPreview({ ...wire(), totalColumns: 2 }, 0, 1)).toThrow();
    expect(() => normalizePaimonRowsPreview({ ...wire(), totalIsExact: "false" }, 0, 1)).toThrow();
    expect(() => normalizePaimonRowsPreview({ ...wire(), rows: [["x".repeat(4097)]] }, 0, 1)).toThrow();
    expect(() => normalizePaimonRowsPreview(wire(), 1, 1)).toThrow();
  });

  test("unknown totals always use steps and never expose speculative counts or page marks", () => {
    for (const compact of [true, false]) {
      const html = renderToStaticMarkup(<I18nProvider><Pager offset={0} limit={50} total={51}
        totalIsExact={false} itemCount={50} compact={compact} subject="Preview" onPageChange={() => {}} /></I18nProvider>);
      expect(html).toContain("0–49 · more rows");
      expect(html).not.toContain("51");
      expect(html).not.toContain('class="pager__marks"');
    }
  });

  test("the last admitted Paimon window keeps previous navigation and closes the next step", () => {
    const data = normalizePaimonRowsPreview({ ...wire(), offset: 500, limit: 50, total: 551,
      rows: Array.from({ length: 50 }, (_, index) => [String(index)]),
    }, 500, 50);
    const preview: InspectionPreviewState = { requestId: "last-window", scope: { kind: "paimon", scope: { kind: "table" } },
      scopeKey: "table", offset: 500, limit: 50, data, loading: false, error: null,
      navigationOffsets: [0, 50, 100, 150, 200, 250, 300, 350, 400, 450, 500],
    };
    expect(inspectionPreviewNextOffset(preview)).toBeNull();
    const html = renderToStaticMarkup(<I18nProvider><Pager offset={500} limit={50} total={551}
      totalIsExact={false} itemCount={50} nextOffset={inspectionPreviewNextOffset(preview)}
      nextUnavailableReason="Preview limit reached. Use Query to continue." subject="Preview" onPageChange={() => {}} /></I18nProvider>);
    expect(html).toContain("500–549 · more rows");
    expect(html).not.toContain("551");
    expect(html).toContain('aria-label="Next window of Preview"');
    expect(html).toContain("Preview limit reached. Use Query to continue.");
    expect(html).not.toContain('class="pager__marks"');
  });

  test("browser presentation follows opaque layout references and rejects another Session", async () => {
    const open = await inspectorApi.pickPaimonTable("paimon-logical-preview");
    if (!open.file) throw new Error("table");
    const id = open.file.sessionId;
    const partitions = await inspectorApi.getPaimonAccountPage(id, { kind: "partitions", parent: null, offset: 0, limit: 100 });
    const buckets = await inspectorApi.getPaimonAccountPage(id, { kind: "bucketCoordinates", parent: null, offset: 0, limit: 100 });
    if (partitions.kind !== "partitions" || buckets.kind !== "bucketCoordinates") throw new Error("layout");
    const table = await inspectorApi.previewPaimonRows(id, { kind: "table" });
    const partition = await inspectorApi.previewPaimonRows(id, { kind: "partition", partitionReference: partitions.items[0]!.partitionReference });
    const bucket = await inspectorApi.previewPaimonRows(id, { kind: "bucket", bucketReference: buckets.items[0]!.bucketCoordinateReference });
    if (table.kind !== "rows" || partition.kind !== "rows" || bucket.kind !== "rows") throw new Error("rows");
    expect(table.evidenceOrigin).toBe("browserMock");
    expect(table.rows.length).toBe(partition.rows.length);
    expect(bucket.rows).toEqual(partition.rows);
    const empty = await inspectorApi.previewPaimonRows(id, { kind: "partition", partitionReference: partitions.items[1]!.partitionReference });
    if (empty.kind !== "rows") throw new Error("rows");
    expect(empty.rows).toEqual([]);
    const other = await inspectorApi.pickPaimonTable("other-paimon-logical-preview");
    if (!other.file) throw new Error("table");
    await expect(inspectorApi.previewPaimonRows(other.file.sessionId, { kind: "partition", partitionReference: partitions.items[0]!.partitionReference })).rejects.toThrow();
    await inspectorApi.closeInspectionSession(id);
    await inspectorApi.closeInspectionSession(other.file.sessionId);
  });
});
