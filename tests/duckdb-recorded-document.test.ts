import { expect, test } from "bun:test";
import type { Table } from "apache-arrow";
import { browserMockDocumentQueryRun } from "../src/api/browserMockDocuments";
import { validateWire } from "../src/api/wire";
import { decodeQueryRunPayload } from "../src/api/tabularPayload";
import { validateFormatJobResultEnvelope } from "../src/generated/wire/validators";
import type { DocumentPage, DocumentValue } from "../src/types";
import { recordedDocument, recordedOverview, recordedPage, recordedRows } from "./documentFixtures";

// Missing real files fail at import; this suite must never silently skip or
// synthesize a DuckDB recording. Run only after the explicit Worker recorder.
const recording = recordedDocument("duckdb");
const overview = recordedOverview(recording, "duckdbFile");
const relations = recording.index.projections.filter((entry) => (
  entry.functionId === "duckdb.catalog" && entry.request.section === "table"
));
const pages = relations.map((entry) => recordedPage(
  recording, { functionId: entry.functionId, request: entry.request }, `table-${entry.request.table}`, overview,
));
const expectedBindings = [
  '"main"."parent"', '"main"."子""δ"', '"模式""catalog"."data"',
].sort();

function fact(page: DocumentPage, label: string): DocumentValue {
  const value = page.blocks.flatMap((block) => block.type === "keyValues" ? block.rows : [])
    .find((row) => row.label === label)?.value;
  if (!value) throw new Error(`The real relation page states ${label}`);
  return value;
}
function literal(page: DocumentPage, label: string): string {
  const value = fact(page, label);
  if (value.kind !== "text" && value.kind !== "code") throw new Error(`Expected a retained literal ${label}`);
  return value.value;
}
function values(table: Table, columns: readonly string[]): unknown[][] {
  const vectors = columns.map((name) => {
    const vector = table.getChild(name);
    if (!vector) throw new Error(`The real recorded Arrow schema contains ${name}`);
    return vector;
  });
  return Array.from({ length: table.numRows }, (_, row) => vectors.map((vector) => {
    const value: unknown = vector.get(row);
    return value;
  })).sort((left, right) => String(left[0]).localeCompare(String(right[0])));
}

test("real DuckDB Open retains four relation pages and only three callable raw pairs", () => {
  expect(recording.index.pluginId).toBe("duckdb");
  expect(recording.index.source).toBe("test-data/duckdb-metadata-small.duckdb");
  expect(recording.index.classes).toMatchObject({ "duckdb.catalog": "retainedProjection", "duckdb.preview": "liveRead" });
  expect(pages).toHaveLength(4);
  const catalog = overview.queryCatalog;
  if (!catalog) throw new Error("The actual Open records eligible catalog hints");
  expect(catalog.tables.map((table) => JSON.stringify([table.relation.schema, table.relation.table])).sort()).toEqual([
    JSON.stringify(["main", "parent"]), JSON.stringify(["main", '子"δ']), JSON.stringify(['模式"catalog', "data"]),
  ].sort());
  expect(catalog.defaultTable).toEqual(catalog.tables[0]!.relation);
  const views = pages.filter((page) => literal(page, "Kind") === "View");
  expect(views).toHaveLength(1);
  expect(literal(views[0]!, "Native name")).toBe("parent_view");
  expect(views[0]!.blocks.some((block) => block.type === "rows")).toBe(false);
  expect(views[0]!.actions?.some((action) => action.kind === "link" && action.target.kind === "rows") ?? false).toBe(false);
  for (const page of pages) expect(fact(page, "Rows").kind).toBe("absent");
});

test("three published Rows operations replay actual defaults, quoted names and NULL", () => {
  expect(recording.index.rows).toHaveLength(3);
  const basePages = pages.filter((candidate) => literal(candidate, "Kind") === "Base table");
  expect(basePages).toHaveLength(3);
  for (const page of basePages) {
    const rows = page.blocks.find((block) => block.type === "rows");
    if (!rows || rows.type !== "rows") throw new Error("An eligible actual Page publishes its Rows operation");
    const window = recordedRows(recording, rows.operation, 0, 50);
    expect(window.table.numRows).toBe(3);
    const schema = literal(page, "Schema");
    const name = literal(page, "Native name");
    if (schema === "main" && name === "parent") {
      expect(values(window.table, ["a", "b", "label"])).toEqual([[1n, 10n, "one"], [2n, 20n, "two"], [3n, 30n, "parent"]]);
    } else if (schema === "main" && name === '子"δ') {
      expect(values(window.table, ["id", "a", "b", "note"])).toEqual([[1n, 1n, 10n, "child"], [2n, 2n, 20n, "child"], [3n, 3n, 30n, "child"]]);
    } else if (schema === '模式"catalog' && name === "data") {
      expect(values(window.table, ["id", "value"])).toEqual([[1n, 1.5], [2n, -2], [3n, null]]);
    } else {
      throw new Error("The bounded fixed fixture records only its three real base tables");
    }
  }
});

test("the same recorded JOIN replays real Results, envelope and evidence in collect/off modes", async () => {
  const query = recording.index.query;
  if (!query) throw new Error("The real DuckDB recording must contain the shared Query runs");
  expect(query.partial).toBeUndefined();
  expect(query.notKept).toBeUndefined();
  const nativeTarget = validateWire(recording.queryEnvelope("collect"), validateFormatJobResultEnvelope, "real DuckDB Query envelope").queryRun?.target;
  expect(nativeTarget).toBeDefined();
  for (const runtimeMetrics of ["collect", "off"] as const) {
    const envelope = validateWire(recording.queryEnvelope(runtimeMetrics), validateFormatJobResultEnvelope, "real DuckDB Query envelope");
    expect(envelope.queryRun?.functionId).toBe("duckdb.query");
    expect(envelope.queryRun?.worker.workerGroupId).toBe("prisena.plugin.duckdb.v1");
    // The envelope uses the SDK's safe wire Revision ID; the frame and
    // evidence retain the original source Revision. Validate both bindings
    // through their existing decoders instead of treating the IDs as equal.
    expect(envelope.queryRun?.target.targetKind).toBe(overview.targetKind);
    expect(envelope.queryRun?.target).toEqual(nativeTarget);
    const result = decodeQueryRunPayload(recording.queryFrame(runtimeMetrics), {
      runId: envelope.workerJobId, sql: query.sql, targetRevision: overview.sourceRevision,
    });
    expect(result.header.targetRevision).toBe(overview.sourceRevision);
    expect(result.table.numRows).toBe(3);
    const run = await browserMockDocumentQueryRun(overview, {
      runId: `duckdb-recorded-${runtimeMetrics}`, sql: query.sql, durationMs: 0, captureProfile: { runtimeMetrics },
    });
    expect(run.tables.slice().sort()).toEqual(expectedBindings);
    expect(run.totalRows).toBe(3);
    expect(values(run.table, ["编号", "label", "note", "value"])).toEqual([
      [1n, "one", "child", 1.5], [2n, "two", "child", -2], [3n, "parent", "child", null],
    ]);
    expect(run.targetBinding?.sourceRevision).toBe(overview.sourceRevision);
    expect(run.evidence.origin).toBe("browserMock");
    expect(run.evidence.interruption).toBeNull();
  }
});

test("an unrecorded catalog request refuses instead of inventing metadata", () => {
  expect(() => recording.projection({ functionId: "duckdb.catalog", request: { section: "table", table: 9999 } }))
    .toThrow("has no recording");
});
