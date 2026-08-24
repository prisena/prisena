import { describe, expect, test } from "bun:test";
import { inspectorApi } from "../src/api";

describe("Browser Mock format fixtures", () => {
  test("walks ORC structure, Preview, Introspect, and standalone Paimon child Open", async () => {
    const picked = await inspectorApi.pickOrc("open-browser-orc");
    const overview = picked.file;
    if (!overview || overview.targetKind !== "orcFile") throw new Error("ORC overview");
    const [schema, stripes] = await Promise.all([
      inspectorApi.getOrcSchema(overview.sessionId),
      inspectorApi.getOrcStripes(overview.sessionId),
    ]);
    const columns = await inspectorApi.getOrcStripeColumns(overview.sessionId, 0);
    const streams = await inspectorApi.getOrcStreams(overview.sessionId, 0, undefined);
    const detail = await inspectorApi.introspectOrcStream(overview.sessionId, 0, 0);
    const preview = await inspectorApi.previewOrcData(overview.sessionId);
    expect(schema.total).toBe(3);
    expect(stripes.total).toBe(1);
    expect(columns.total).toBe(3);
    expect(streams.total).toBe(6);
    expect(detail.rowIndexEntries.total).toBe(1);
    expect(detail.storageEntries).toMatchObject({
      total: 1,
      items: [{ kind: "compressedChunk", headerBytes: 3, storedBytes: 11 }],
    });
    expect(detail.sampledBytes).toBeLessThanOrEqual(detail.stream.length);
    expect(preview).toMatchObject({
      kind: "rows",
      evidenceOrigin: "browserMock",
      rows: [[2, "b"], [3, "c"]],
    });

    const table = await inspectorApi.pickPaimonTable("open-browser-paimon");
    if (!table.file) throw new Error("Paimon overview");
    const identities = await inspectorApi.getPaimonAccountPage(table.file.sessionId, {
      kind: "dataFileIdentities",
      parent: null,
      offset: 0,
      limit: 100,
    });
    if (identities.kind !== "dataFileIdentities") throw new Error("identity page");
    const orc = identities.items.find((item) => item.fileFormat === "orc");
    if (!orc?.fileReference) throw new Error("browser ORC identity");
    const nested = await inspectorApi.getOrcStripes(
      table.file.sessionId,
      0,
      100,
      orc.fileReference,
    );
    const standalone = await inspectorApi.openPaimonDataFileAsTarget(
      table.file.sessionId,
      orc.fileReference,
      "open-browser-orc-child",
    );
    expect(nested.total).toBe(1);
    expect(standalone.targetKind).toBe("orcFile");
  });

  test("opens Avro and CSV through the same browser-only Session seam", async () => {
    const avro = await inspectorApi.pickAvro("open-browser-avro");
    if (!avro.file || avro.file.targetKind !== "avroFile") throw new Error("Avro overview");
    expect((await inspectorApi.getAvroHeader(avro.file.sessionId)).writerSchemaJson)
      .toContain("BrowserRow");
    expect((await inspectorApi.getAvroBlocks(avro.file.sessionId)).total).toBe(1);
    expect(await inspectorApi.previewAvroData(avro.file.sessionId)).toMatchObject({
      kind: "rows",
      evidenceOrigin: "browserMock",
      rows: [[4, "d"]],
    });

    const csv = await inspectorApi.pickCsv("open-browser-csv");
    if (!csv.file || csv.file.targetKind !== "csvFile") throw new Error("CSV overview");
    expect(csv.file.contract.contractId).toBe("csv-standard-v1");
    expect(await inspectorApi.previewCsvData(csv.file.sessionId)).toMatchObject({
      kind: "rows",
      evidenceOrigin: "browserMock",
      rows: [["1", "Ada", "first line"], ["2", "", "two\nlines"]],
    });
  });
});
