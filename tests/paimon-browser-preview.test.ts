import { describe, expect, test } from "bun:test";
import { createOpenRequestId, inspectorApi } from "../src/api";
import { mockPaimonOverview } from "../src/mockData";

/**
 * The browser preview is how the Paimon surfaces are looked at without a
 * native build, so the whole walk has to work there — not just the open call.
 */
describe("Paimon in the browser preview", () => {
  test("opens a table, walks it, and previews one data file's rows", async () => {
    const picked = await inspectorApi.pickPaimonTable(createOpenRequestId());
    expect(picked.canceled).toBe(false);
    const overview = picked.file;
    if (!overview || overview.targetKind !== "paimonTable") {
      throw new Error("the browser preview should open a Paimon table");
    }
    expect(overview.sourceRevision).toBe(mockPaimonOverview.sourceRevision);
    expect(overview.query.status).toBe("enabled");

    const manifests = await inspectorApi.getPaimonManifests(overview.sessionId);
    expect(manifests.total).toBeGreaterThan(0);
    const base = manifests.items.find((item) => item.role === "base");
    if (!base) throw new Error("the mock snapshot should have a base manifest");

    const entries = await inspectorApi.getPaimonManifestEntries(
      overview.sessionId,
      base.reference,
    );
    expect(entries.manifest).toBe(base.reference);
    expect(entries.items.length).toBeGreaterThan(0);

    const drillable = entries.items.find(
      (entry) => entry.drillIn.status === "available",
    );
    if (!drillable || drillable.drillIn.status !== "available") {
      throw new Error("a Parquet data file should offer drill-in");
    }

    const rows = await inspectorApi.previewPaimonFileRows(
      overview.sessionId,
      drillable.drillIn.fileReference,
      0,
      5,
    );
    expect(rows.kind).toBe("rows");
    if (rows.kind !== "rows") throw new Error("unreachable");
    // The label is the whole point of this surface existing separately from
    // Query, so the preview must arrive already carrying it.
    expect(rows.semantics).toBe("physicalFileRows");
    expect(rows.evidenceOrigin).toBe("browserMock");
    expect(rows.rows.length).toBeGreaterThan(0);
  });

  test("keeps a data identity and its nested Parquet fixture on one physical axis", async () => {
    const picked = await inspectorApi.pickPaimonTable(createOpenRequestId());
    const overview = picked.file;
    if (!overview || overview.targetKind !== "paimonTable") {
      throw new Error("the browser preview should open a Paimon table");
    }

    const identities = await inspectorApi.getPaimonAccountPage(
      overview.sessionId,
      { kind: "dataFileIdentities", parent: null, offset: 0, limit: 100 },
    );
    if (identities.kind !== "dataFileIdentities") throw new Error("identity page");
    const identity = identities.items.find((item) => (
      item.fileFormat === "parquet"
      && item.fileReference !== null
      && item.structureAvailability.status === "available"
    ));
    if (!identity?.fileReference) throw new Error("active Parquet identity");

    const rowGroups = await inspectorApi.getRowGroups(
      overview.sessionId,
      0,
      100,
      identity.fileReference,
    );
    expect(rowGroups.status).toBe("available");
    if (rowGroups.status !== "available") throw new Error("row groups unavailable");
    expect(rowGroups.items.reduce((total, rowGroup) => total + rowGroup.rows, 0))
      .toBe(Number(identity.physicalRecords));
    expect(rowGroups.items.reduce((total, rowGroup) => total + rowGroup.compressedBytes, 0))
      .toBeLessThanOrEqual(Number(identity.fileBytes));

    const [partitions, buckets] = await Promise.all([
      inspectorApi.getPaimonAccountPage(
        overview.sessionId,
        { kind: "partitions", parent: null, offset: 0, limit: 100 },
      ),
      inspectorApi.getPaimonAccountPage(
        overview.sessionId,
        { kind: "bucketCoordinates", parent: null, offset: 0, limit: 100 },
      ),
    ]);
    if (partitions.kind !== "partitions" || buckets.kind !== "bucketCoordinates") {
      throw new Error("layout pages");
    }
    const active = identities.items.filter((item) => item.membership === "active");
    const activeBytes = active.reduce(
      (total, item) => total + BigInt(item.fileBytes ?? "0"),
      0n,
    );
    expect(partitions.items.reduce((total, item) => total + item.activeFiles, 0))
      .toBe(active.length);
    expect(buckets.items.reduce((total, item) => total + item.activeFiles, 0))
      .toBe(active.length);
    expect(partitions.items.reduce((total, item) => total + BigInt(item.fileBytes), 0n))
      .toBe(activeBytes);
    expect(buckets.items.reduce((total, item) => total + BigInt(item.fileBytes), 0n))
      .toBe(activeBytes);

    const preview = await inspectorApi.previewPaimonFileRows(
      overview.sessionId,
      identity.fileReference,
      0,
      5,
    );
    expect(preview.kind).toBe("rows");
    if (preview.kind !== "rows") throw new Error("preview unavailable");
    expect(preview.total).toBe(Number(identity.physicalRecords));

    const opened = await inspectorApi.openPaimonDataFileAsTarget(
      overview.sessionId,
      identity.fileReference,
      "open-browser-child-axis",
    );
    expect(opened.targetKind).toBe("parquetFile");
    if (opened.targetKind !== "parquetFile" || opened.openEvidence === "minimum") {
      throw new Error("Parquet child expected with full structural Open evidence");
    }
    expect(opened.sourceName).toBe(identity.fileName);
    expect(opened.rowCount).toBe(Number(identity.physicalRecords));
    expect(opened.fileSize).toBe(Number(identity.fileBytes));
  });

  test("keeps browser-only ORC structure explicitly synthetic-free", async () => {
    const picked = await inspectorApi.pickPaimonTable(createOpenRequestId());
    const overview = picked.file;
    if (!overview) throw new Error("the browser preview should open a table");
    const manifests = await inspectorApi.getPaimonManifests(overview.sessionId);
    const base = manifests.items.find((item) => item.role === "base")!;
    const entries = await inspectorApi.getPaimonManifestEntries(
      overview.sessionId,
      base.reference,
    );

    const orc = entries.items.find((entry) => entry.fileFormat === "orc");
    if (!orc) throw new Error("the mock table should include an ORC data file");
    expect(orc.drillIn.status).toBe("notImplemented");
    if (orc.drillIn.status !== "notImplemented") throw new Error("unreachable");
    expect(orc.drillIn.reason).toContain("does not fabricate native ORC structure evidence");
    expect(orc.drillIn).not.toHaveProperty("fileReference");
  });

  test("refuses a file reference the walk did not mint", async () => {
    const picked = await inspectorApi.pickPaimonTable(createOpenRequestId());
    const overview = picked.file;
    if (!overview) throw new Error("the browser preview should open a table");

    await expect(
      inspectorApi.previewPaimonFileRows(overview.sessionId, "df-forged", 0, 5),
    ).rejects.toThrow("validated walk");
    await expect(
      inspectorApi.openPaimonDataFileAsTarget(
        overview.sessionId,
        "df-forged",
        "open-request-forged",
      ),
    ).rejects.toThrow("validated walk");
  });
});
