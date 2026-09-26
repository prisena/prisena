import { defineTestParquetPlugin as defineParquetPlugin } from "./completePluginTestAdapter";
import { describe, expect, test } from "bun:test";
import type { ReactNode } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { I18nProvider } from "../src/i18n";
import { mockOverview } from "../src/mockData";
import { BUNDLED_PARQUET_PLUGINS } from "../src/formats/frontend/plugins.generated";
import {
  admitOfferedRunPages,
  validatePluginCapabilities
} from "../src/formats/frontend/pluginCapabilities";
import { BUNDLED_FORMAT_FRONTEND_MODULES, validateFormatFrontendRegistry } from "../src/formats/frontend";
import { parquetAuditorFrontendModule, PARQUET_AUDITOR_PROVIDER_ID } from "../src/formats/frontend/parquetAuditor";
import { parquetAuditorCapabilities, PARQUET_AUDITOR_QUERY_SCHEMA } from "../src/formats/frontend/parquetAuditorCapabilities";
import {
  pluginRunEvidenceRows, renderPluginRunOutlineDetail,
  renderPluginRunPage, renderPluginRunResult
} from "../src/formats/frontend/pluginRunPresentation";
import type { PluginRunSnapshot } from "../src/types";

const full = BUNDLED_PARQUET_PLUGINS[0]!;
const declaration = {
  ...full.declaration, pluginId: "parquet-auditor",
  providerId: PARQUET_AUDITOR_PROVIDER_ID, legacyDefault: false,
  functionIds: full.declaration.functionIds,
  capabilities: ["open", "metadataPreview", "dataPreview", "query", "generate"] as const,
};
const auditor = defineParquetPlugin(declaration, parquetAuditorFrontendModule,
  parquetAuditorCapabilities);
const targetBinding = {
  targetKind: "parquetFile" as const,
  sourceName: "demo.parquet", sourceRevision: "rev-auditor",
  sourceAccess: { kind: "local" as const }
};
const context = {
  runId: "run-auditor", workerJobId: "job-auditor", durationMs: 7,
  sql: "SELECT 7 AS answer FROM data LIMIT 1", targetBinding
};
const response = {
  schemaVersion: PARQUET_AUDITOR_QUERY_SCHEMA,
  runId: context.workerJobId, sql: context.sql,
  targetRevision: targetBinding.sourceRevision,
  result: { fields: [{ label: "answer", type: "Int64" }], cells: [[7]], total: 1 },
};
const markup = (node: ReactNode) => renderToStaticMarkup(<I18nProvider>{node}</I18nProvider>);

function decodedRun(): PluginRunSnapshot {
  const privateResult = auditor.contributions.query!.decode(response, context);
  return {
    kind: "plugin", providerId: PARQUET_AUDITOR_PROVIDER_ID,
    runId: context.runId, status: "completed", durationMs: context.durationMs,
    sql: context.sql, targetBinding, privateResult,
    offeredRunPageKeys: admitOfferedRunPages(auditor.contributions.query!, privateResult)
  };
}

describe("independent non-shipping Parquet auditor", () => {
  test("owns both Previews and validates all five declared capabilities", () => {
    validatePluginCapabilities(declaration.capabilities, auditor.contributions);
    validateFormatFrontendRegistry([...BUNDLED_FORMAT_FRONTEND_MODULES, auditor.frontend]);
    expect(auditor.contributions.metadataPreview).toBeDefined();
    expect(auditor.contributions.dataPreview).toBeDefined();
    expect(auditor.contributions.generate).toBeDefined();
    expect(auditor.frontend.sessionState).not.toBe(full.frontend.sessionState);
    expect(auditor.frontend.fileState).not.toBe(full.frontend.fileState);
    expect(auditor.frontend.sessionState!.create(mockOverview)).toMatchObject({
      auditorModel: "parquet-auditor-session-v1",
    });
    expect(auditor.frontend.fileState!.create()).toEqual({
      auditorModel: "parquet-auditor-file-v1", preview: null,
    });
  });

  test("its Open retains validated metadata and rejects a foreign producer model", () => {
    const open = { ...mockOverview, auditorModel: "parquet-auditor-open-v1" };
    const result = auditor.contributions.open.decode(open);
    if (!result) throw new Error("Auditor Open returned no Session");
    expect(result).toMatchObject({ targetKind: "parquetFile", rowCount: mockOverview.rowCount });
    expect(() => auditor.contributions.open.decode({ ...open, auditorModel: "foreign" }))
      .toThrow("foreign model");
    const data = auditor.frontend.projectData!({
      overview: result,
      parquet: {
        rowGroups: [], rowGroupOffset: 0, rowGroupLimit: 0,
        rowGroupTotal: 0, columnPaths: {}, columnChunks: {}, pages: {}
      },
      quickLook: {}, preview: null, pageDetail: null, query: null
    });
    expect(data.targetKind).toBe("parquetFile");
    expect(data.overview === result).toBe(true);
  });

  test("its private Summary/Rows result cannot become Plans or Arrow", () => {
    const run = decodedRun();
    expect(run.offeredRunPageKeys).toEqual(["summary", "rows"]);
    expect("planEvidence" in (run.privateResult as object)).toBe(false);
    expect("batches" in (run.privateResult as object)).toBe(false);
    const page = {
      root: "run" as const, page: "plugin" as const,
      providerId: run.providerId, key: "summary"
    };
    const summary = markup(renderPluginRunPage(run, page,
      "tab-auditor", () => { }, [auditor]));
    expect(summary).toContain("Verified query");
    expect(summary).toContain("1 output rows");
    expect(summary).toContain("retains no Plan or Arrow evidence");
    const rows = markup(renderPluginRunPage(run, { ...page, key: "rows" },
      "tab-auditor", () => { }, [auditor]));
    expect(rows).toContain("Auditor result rows");
    expect(rows).toContain("answer");
    const tool = renderPluginRunResult(run, "demo.parquet", "tab-auditor", 0,
      () => { }, [auditor]);
    expect(markup(tool.rail)).toContain("1 of 1 rows captured");
    expect(markup(tool.content)).toContain("Auditor result rows");
    expect(pluginRunEvidenceRows(run, () => "Output rows", [auditor]))
      .toEqual([{ term: "Output rows", value: { kind: "count", value: 1 } }]);
    expect(renderPluginRunOutlineDetail(run, page, null, [auditor])).toBeNull();
    expect(() => renderPluginRunPage(run, { ...page, key: "plans" },
      "tab-auditor", () => { }, [auditor])).toThrow("outside its producing snapshot");
    expect(() => auditor.contributions.query!.decode({
      ...response,
      targetRevision: "wrong"
    }, context)).toThrow("accepted Run binding");
  });
});
