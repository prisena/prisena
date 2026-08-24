import { describe, expect, test } from "bun:test";
import { inspectorApi } from "../src/api";
import { mockPaimonOverview } from "../src/mockData";

/**
 * The browser preview is how the Paimon surfaces are looked at without a
 * native build, so the whole walk has to work there — not just the open call.
 */
describe("Paimon in the browser preview", () => {
  test("opens a table, walks it, and previews one data file's rows", async () => {
    const picked = await inspectorApi.pickPaimonTable();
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

  test("keeps browser-only ORC structure explicitly synthetic-free", async () => {
    const picked = await inspectorApi.pickPaimonTable();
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
    const picked = await inspectorApi.pickPaimonTable();
    const overview = picked.file;
    if (!overview) throw new Error("the browser preview should open a table");

    await expect(
      inspectorApi.previewPaimonFileRows(overview.sessionId, "df-forged", 0, 5),
    ).rejects.toThrow("validated walk");
    await expect(
      inspectorApi.openPaimonDataFileAsTarget(overview.sessionId, "df-forged"),
    ).rejects.toThrow("validated walk");
  });
});
