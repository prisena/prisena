import { describe, expect, test } from "bun:test";
import { normalizeFormatPreview, normalizeOverview } from "../src/api/decode";
import { defaultQueryForOverview } from "../src/queryDraft";
import {
  avroRoute,
  csvRoute,
  inspectionRouteKey,
  normalizeInspectionRoute,
  orcRoute,
  paimonRoute,
} from "../src/workbench/inspectionRoute";
import type { PaimonTableRoute } from "../src/types";
import { inspectionPreviewScopeForRoute } from "../src/workbench/previewScope";
import { evidenceTargetLabelKey } from "../src/components/workbench/ActiveEvidenceView";
import { fixtureReference } from "./paimonFixtureReferences";

const identity = {
  sessionId: "session-format",
  sourceName: "sample",
  sourcePath: "/tmp/sample",
  sourceRevision: "rev-format",
  modifiedAt: "2026-08-24T00:00:00.000Z",
  sourceAccess: { kind: "local" },
};

describe("additional format target contracts", () => {
  test("normalizes ORC without translating Stripes or Streams into Parquet levels", () => {
    const overview = normalizeOverview({
      ...identity,
      targetKind: "orcFile",
      sourceBytes: 345,
      rows: 2,
      compression: "ZSTD",
      compressionBlockSize: 262144,
      typeCount: 3,
      stripeCount: 1,
      streamCount: 6,
      rowIndexStreams: 3,
      bloomStreams: 0,
      formatVersion: [0, 12],
    });
    expect(overview?.targetKind).toBe("orcFile");
    expect(overview && overview.targetKind === "orcFile" && overview.stripeCount).toBe(1);
    expect(inspectionRouteKey({ root: "file", file: orcRoute({ page: "stripe", stripe: 0 }) }))
      .toBe("file/stripes/0");
  });

  test("normalizes Avro OCF Header and Block counts as native evidence", () => {
    const overview = normalizeOverview({
      ...identity,
      targetKind: "avroFile",
      sourceBytes: 287,
      headerBytes: 240,
      codec: "zstandard",
      metadataEntryCount: 2,
      schemaNodeCount: 3,
      blockCount: 1,
      objectCount: 1,
    });
    expect(overview?.targetKind).toBe("avroFile");
    expect(overview && overview.targetKind === "avroFile" && overview.blockCount).toBe(1);
    expect(inspectionRouteKey({ root: "file", file: avroRoute({ page: "block", block: 0 }) }))
      .toBe("file/blocks/0");
    expect(inspectionRouteKey({
      root: "file",
      file: avroRoute({ page: "block-stored-payload", block: 0 }),
    })).toBe("file/blocks/0/stored-payload");
  });

  test("freezes csv-standard-v1 and keeps empty fields out of null inference", () => {
    const overview = normalizeOverview({
      ...identity,
      targetKind: "csvFile",
      sourceBytes: 20,
      rowCount: 2,
      columnCount: 2,
      bom: "absent",
      recordEnding: "LF",
      fields: ["id", "name"],
      contract: {
        contractId: "csv-standard-v1",
        encoding: "UTF-8",
        delimiter: ",",
        quote: "double quote",
        escape: "doubled quote",
        header: "required",
        comments: "none",
        emptyField: "empty string",
        schema: "all Utf8",
      },
    });
    expect(overview?.targetKind).toBe("csvFile");
    expect(overview && overview.targetKind === "csvFile" && overview.contract.emptyField)
      .toBe("empty string");
    expect(overview && defaultQueryForOverview(overview)).toContain('"name"');
  });

  test("fails a route from another format closed to the target overview", () => {
    const overview = normalizeOverview({
      ...identity,
      targetKind: "csvFile",
      sourceBytes: 10,
      rowCount: 0,
      columnCount: 1,
      bom: "absent",
      recordEnding: "none",
      fields: ["id"],
      contract: {
        contractId: "csv-standard-v1",
        encoding: "UTF-8",
        delimiter: ",",
        quote: "double quote",
        escape: "doubled quote",
        header: "required",
        comments: "none",
        emptyField: "empty string",
        schema: "all Utf8",
      },
    });
    if (!overview) throw new Error("expected CSV overview");
    expect(normalizeInspectionRoute(
      { root: "file", file: avroRoute({ page: "blocks" }) },
      overview,
      null,
    )).toEqual({ root: "file", file: csvRoute({ page: "overview" }) });
  });

  test("projects a format-native whole-file Preview through the shared Preview Tool contract", () => {
    const route = { root: "file", file: orcRoute({ page: "stripes" }) } as const;
    expect(inspectionPreviewScopeForRoute(route)).toEqual({ kind: "file" });
    expect(normalizeFormatPreview({
      offset: 0,
      limit: 100,
      totalRows: 2,
      columns: [{ name: "id", type: "Int64", typeFamily: "number" }, { name: "name", type: "Utf8", typeFamily: "text" }],
      rows: [[1, "a"], [2, ""]],
      warnings: [],
      remoteReadSummary: {
        policyVersion: 1,
        operation: "liveRead",
        outcome: "succeeded",
        logicalRequests: 2,
        httpAttempts: 2,
        admittedSourceBytes: 32,
        wireBodyBytes: 32,
        objectsObserved: 0,
        listPages: 0,
        listItems: 0,
        retries: 0,
        cacheHitRequests: 0,
        cacheHitBytes: 0,
        elapsedMillis: 1,
        deadlineMillis: 5_000,
      },
    }, 0, 100)).toMatchObject({
      kind: "rows",
      semantics: "logicalRows",
      positions: { kind: "none" },
      total: 2,
      rows: [[1, "a"], [2, ""]],
      remoteReadSummary: { operation: "liveRead" },
    });
  });

  test("keeps a Paimon-owned ORC route distinct while preserving its File Reference", () => {
    // Held narrowed, because the Stored payload Route below is this page with
    // one field replaced: spreading it back out of the `PaimonTableRoute` union
    // loses the discriminant and produces a page no member describes.
    const dataFile: Extract<PaimonTableRoute, { page: "data-file" }> = {
      page: "data-file",
      dataFileIdentityReference: fixtureReference("paimon-data-file-identity-format-0"),
      fileReference: "paimon-file-format-0",
      within: null,
      physical: {
        kind: "orcFile",
        page: { page: "stream", stripe: 2, stream: 7 },
      },
    };
    const route = { root: "file", file: paimonRoute(dataFile) } as const;
    expect(inspectionRouteKey(route)).toBe(
      "file/current-revision/data-files/paimon-data-file-identity-format-0/orc/stripes/2/streams/7",
    );
    expect(inspectionPreviewScopeForRoute(route)).toEqual({ kind: "file" });
    const stored = {
      root: "file",
      file: paimonRoute({
        ...dataFile,
        physical: {
          kind: "orcFile",
          page: { page: "stream-stored-payload", stripe: 2, stream: 7 },
        },
      }),
    } as const;
    expect(inspectionRouteKey(stored)).toBe(
      "file/current-revision/data-files/paimon-data-file-identity-format-0/orc/stripes/2/streams/7/stored-payload",
    );
  });

  test("keeps Evidence target labels format-native", () => {
    expect(evidenceTargetLabelKey("parquetFile")).toBe("evidence.targetParquet");
    expect(evidenceTargetLabelKey("orcFile")).toBe("evidence.targetOrc");
    expect(evidenceTargetLabelKey("avroFile")).toBe("evidence.targetAvro");
    expect(evidenceTargetLabelKey("csvFile")).toBe("evidence.targetCsv");
    expect(evidenceTargetLabelKey("paimonTable")).toBe("evidence.targetPaimon");
  });
});
