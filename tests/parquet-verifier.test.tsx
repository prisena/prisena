import { defineTestParquetPlugin as defineParquetPlugin } from "./completePluginTestAdapter";
import { describe, expect, test } from "bun:test";
import type { ReactNode } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { I18nProvider } from "../src/i18n";
import { mockOverview } from "../src/mockData";
import { BUNDLED_PARQUET_PLUGINS } from "../src/formats/frontend/plugins.generated";
import { admitOfferedRunPages,
  validatePluginCapabilities } from "../src/formats/frontend/pluginCapabilities";
import { BUNDLED_FORMAT_FRONTEND_MODULES, validateFormatFrontendRegistry } from "../src/formats/frontend";
import { parquetVerifierFrontendModule, PARQUET_VERIFIER_PROVIDER_ID } from "../src/formats/frontend/parquetVerifier";
import { parquetVerifierCapabilities, PARQUET_VERIFIER_QUERY_SCHEMA } from "../src/formats/frontend/parquetVerifierCapabilities";
import { pluginRunEvidenceRows, renderPluginRunOutlineDetail,
  renderPluginRunPage, renderPluginRunResult } from "../src/formats/frontend/pluginRunPresentation";
import type { PluginRunSnapshot } from "../src/types";

const full = BUNDLED_PARQUET_PLUGINS[0]!;
const declaration = {
  ...full.declaration, pluginId: "parquet-verifier",
  providerId: PARQUET_VERIFIER_PROVIDER_ID, legacyDefault: false,
  functionIds: ["parquet.generate", "parquet.open", "parquet.query", "parquet.recognize"] as const,
  capabilities: ["open", "query", "generate"] as const,
};
const verifier = defineParquetPlugin(declaration, parquetVerifierFrontendModule,
  parquetVerifierCapabilities);
const targetBinding = { targetKind: "parquetFile" as const,
  sourceName: "demo.parquet", sourceRevision: "rev-verifier",
  sourceAccess: { kind: "local" as const } };
const context = { runId: "run-verifier", workerJobId: "job-verifier", durationMs: 7,
  sql: "SELECT 7 AS answer FROM data LIMIT 1", targetBinding };
const response = {
  schemaVersion: PARQUET_VERIFIER_QUERY_SCHEMA,
  runId: context.workerJobId, sql: context.sql,
  targetRevision: targetBinding.sourceRevision,
  result: { fields: [{ label: "answer", type: "Int64" }], cells: [[7]], total: 1 },
};
const markup = (node: ReactNode) => renderToStaticMarkup(<I18nProvider>{node}</I18nProvider>);

function decodedRun(): PluginRunSnapshot {
  const privateResult = verifier.contributions.query!.decode(response, context);
  return { kind: "plugin", providerId: PARQUET_VERIFIER_PROVIDER_ID,
    runId: context.runId, status: "completed", durationMs: context.durationMs,
    sql: context.sql, targetBinding, privateResult,
    offeredRunPageKeys: admitOfferedRunPages(verifier.contributions.query!, privateResult) };
}

describe("independent non-shipping Parquet verifier", () => {
  test("owns Open, Query and Generate while both Previews remain optional", () => {
    validatePluginCapabilities(declaration.capabilities, verifier.contributions);
    validateFormatFrontendRegistry([...BUNDLED_FORMAT_FRONTEND_MODULES, verifier.frontend]);
    expect(verifier.contributions.metadataPreview).toBeUndefined();
    expect(verifier.contributions.dataPreview).toBeUndefined();
    expect(verifier.contributions.generate).toBeDefined();
    const queryOnly = defineParquetPlugin({ ...declaration,
      functionIds: declaration.functionIds.filter(id => id !== "parquet.generate"),
      capabilities: ["open", "query"],
    }, parquetVerifierFrontendModule, {
      open: verifier.contributions.open, query: verifier.contributions.query,
    });
    validatePluginCapabilities(queryOnly.declaration.capabilities, queryOnly.contributions);
    expect(queryOnly.contributions.generate).toBeUndefined();
    expect(verifier.frontend.sessionState).not.toBe(full.frontend.sessionState);
    expect(verifier.frontend.fileState).not.toBe(full.frontend.fileState);
    expect(verifier.frontend.sessionState!.create(mockOverview)).toMatchObject({
      verifierModel: "parquet-verifier-session-v1",
    });
    expect(verifier.frontend.fileState!.create()).toEqual({
      verifierModel: "parquet-verifier-file-v1",
    });
  });

  test("its Open decoder publishes minimum evidence and rejects a foreign schema", () => {
    const open = { targetKind: "parquetFile", sessionId: mockOverview.sessionId,
      sourceName: mockOverview.sourceName, sourcePath: mockOverview.sourcePath,
      sourceRevision: mockOverview.sourceRevision, fileSize: mockOverview.fileSize,
      modifiedAt: mockOverview.modifiedAt, warnings: mockOverview.warnings,
      sourceAccess: { kind: "local" },
      verifierModel: "parquet-verifier-open-v1" };
    const result = verifier.contributions.open.decode(open);
    if (!result) throw new Error("Verifier Open returned no Session");
    expect(result).toMatchObject({ targetKind: "parquetFile", openEvidence: "minimum",
      sourceRevision: mockOverview.sourceRevision });
    expect("rowCount" in result).toBe(false);
    expect(() => verifier.contributions.open.decode({ ...open, verifierModel: "foreign" }))
      .toThrow("foreign model");
    expect(() => verifier.contributions.open.decode({ ...open, rowCount: 1 }))
      .toThrow("undeclared fields");
    const data = verifier.frontend.projectData!({ overview: result,
      parquet: { rowGroups: [], rowGroupOffset: 0, rowGroupLimit: 0,
        rowGroupTotal: 0, columnPaths: {}, columnChunks: {}, pages: {} },
      quickLook: {}, preview: null, pageDetail: null, query: null });
    expect(data.targetKind).toBe("parquetFile");
    expect(data.overview).toBeNull();
  });

  test("its private Summary/Rows result cannot become Plans or Arrow", () => {
    const run = decodedRun();
    expect(run.offeredRunPageKeys).toEqual(["summary", "rows"]);
    expect("planEvidence" in (run.privateResult as object)).toBe(false);
    expect("batches" in (run.privateResult as object)).toBe(false);
    const page = { root: "run" as const, page: "plugin" as const,
      providerId: run.providerId, key: "summary" };
    const summary = markup(renderPluginRunPage(run, page,
      "tab-verifier", () => {}, [verifier]));
    expect(summary).toContain("Verified query");
    expect(summary).toContain("1 output rows");
    expect(summary).toContain("retains no Plan or Arrow evidence");
    const rows = markup(renderPluginRunPage(run, { ...page, key: "rows" },
      "tab-verifier", () => {}, [verifier]));
    expect(rows).toContain("Verifier result rows");
    expect(rows).toContain("answer");
    const tool = renderPluginRunResult(run, "demo.parquet", "tab-verifier", 0,
      () => {}, [verifier]);
    expect(markup(tool.rail)).toContain("1 of 1 rows captured");
    expect(markup(tool.content)).toContain("Verifier result rows");
    expect(pluginRunEvidenceRows(run, () => "Output rows", [verifier]))
      .toEqual([{ term: "Output rows", value: { kind: "count", value: 1 } }]);
    expect(renderPluginRunOutlineDetail(run, page, null, [verifier])).toBeNull();
    expect(() => renderPluginRunPage(run, { ...page, key: "plans" },
      "tab-verifier", () => {}, [verifier])).toThrow("outside its producing snapshot");
    expect(() => verifier.contributions.query!.decode({ ...response,
      targetRevision: "wrong" }, context)).toThrow("accepted Run binding");
  });
});
