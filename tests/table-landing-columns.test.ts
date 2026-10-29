import { describe, expect, test } from "bun:test";
import { defaultQueryForColumns, defaultQueryForOverview } from "../src/queryDraft";
import type { DocumentPage, DocumentValue, TargetKind } from "../src/types";
import { recordedDocument, recordedOverview, recordedRows } from "./documentFixtures";

/** The table plugins' recordings, with the landing read each records. */
const TABLES: readonly { readonly pluginId: string; readonly targetKind: TargetKind; readonly preview: string }[] = [
  { pluginId: "delta", targetKind: "deltaTable", preview: "delta.preview" },
  { pluginId: "paimon", targetKind: "paimonTable", preview: "paimon.preview" },
  { pluginId: "hudi", targetKind: "hudiTable", preview: "hudi.preview" },
];

/** A landing's Properties card's rows, by label. */
function properties(page: DocumentPage, title: string): ReadonlyMap<string, DocumentValue> {
  const card = page.blocks.find((block) => block.type === "keyValues" && block.title === title);
  if (card?.type !== "keyValues" || card.tool !== "properties") throw new Error(`${title} in the Properties Tool`);
  return new Map(card.rows.map((row) => [row.label, row.value]));
}

describe("a table landing's columns (D23)", () => {
  for (const table of TABLES) {
    test(`${table.pluginId} names the columns its Preview reads and drafts the first Query from them`, () => {
      const recording = recordedDocument(table.pluginId);
      const overview = recordedOverview(recording, table.targetKind);
      const rows = overview.document.pages[0]!.blocks.find((block) => block.type === "rows");
      if (rows?.type !== "rows") throw new Error("the landing's Rows block");
      // The hint is what the read returned, before it is read.
      const window = recordedRows(recording, { functionId: table.preview, request: {} });
      expect((rows.columnsHint ?? []).map((column) => column.id))
        .toEqual(window.columns.map((column) => column.name));
      // These tables state their Query table's top-level columns, so the
      // generic first draft lists them, as Parquet's lists its file's.
      expect(overview.queryColumns).toEqual(window.columns.map((column) => column.name));
      expect(defaultQueryForOverview(overview)).toBe(defaultQueryForColumns(overview.queryColumns ?? []));
      expect(defaultQueryForOverview(overview)).not.toContain("*");
    });
  }
});

describe("a table landing's declared properties (D24)", () => {
  test("Paimon states its table kind and storage declarations", () => {
    const overview = recordedOverview(recordedDocument("paimon"), "paimonTable");
    const declared = properties(overview.document.pages[0]!, "Declared table");
    expect([...declared.keys()]).toEqual([
      "Table kind", "Partition keys", "Bucket", "File format", "Deletion vectors",
    ]);
    expect(declared.get("Table kind")).toEqual({ kind: "text", value: "Append" });
    expect(declared.get("File format")).toEqual({ kind: "text", value: "parquet" });
    expect(declared.get("Partition keys")).toEqual({ kind: "absent", reason: "not partitioned" });
  });

  test("Hudi states its record keys and storage declarations, and its Revision as a revision", () => {
    const overview = recordedOverview(recordedDocument("hudi"), "hudiTable");
    const captured = properties(overview.document.pages[0]!, "Captured properties");
    expect(captured.get("Declared record key fields")).toEqual({ kind: "text", value: "id" });
    expect(captured.get("Declared precombine field")).toEqual({ kind: "text", value: "longField" });
    for (const label of ["Declared partition fields", "Declared base file format"]) {
      expect(captured.get(label)).toEqual({ kind: "absent", reason: "not declared in captured properties" });
    }
    expect(captured.get("Revision")).toEqual({ kind: "revision", value: overview.sourceRevision });
  });
});
