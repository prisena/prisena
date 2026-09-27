import { defineTestPlugin } from "./completePluginTestAdapter";
import { describe, expect, test } from "bun:test";
import type { ReactNode } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { tableFromArrays } from "apache-arrow";
import { I18nProvider } from "../src/i18n";
import { mockOverview } from "../src/mockData";
import { BUNDLED_PLUGINS } from "../src/formats/frontend/plugins.generated";
import { pluginDeclaration, validatePluginCapabilities } from "../src/formats/frontend/pluginCapabilities";
import { PLUGIN_MANIFEST_PARQUET_VERIFIER } from "../src/formats/frontend/manifests.generated";
import { BUNDLED_FORMAT_FRONTEND_MODULES, validateFormatFrontendRegistry } from "../src/formats/frontend";
import { parquetVerifierFrontendModule, PARQUET_VERIFIER_PROVIDER_ID } from "../src/formats/frontend/parquetVerifier";
import { parquetVerifierCapabilities } from "../src/formats/frontend/parquetVerifierCapabilities";
import { decodeQueryRunPayload, queryRunFromPayload } from "../src/api/tabularPayload";
import { RunSummaryPage } from "../src/components/run/RunAccountPages";
import { ArrowGrid } from "../src/components/table/ArrowGrid";
import { admitRunPublication, offeredRunPages } from "../src/workbench/runPages";
import { queryFrame } from "./tabularFixtures";

const full = BUNDLED_PLUGINS[0]!;
const declaration = pluginDeclaration(PLUGIN_MANIFEST_PARQUET_VERIFIER, true, true);
const verifier = defineTestPlugin(declaration, parquetVerifierFrontendModule,
  parquetVerifierCapabilities);
const targetBinding = { targetKind: "parquetFile" as const,
  sourceName: "demo.parquet", sourceRevision: "rev-verifier",
  sourceAccess: { kind: "local" as const } };
const sql = "SELECT 7 AS answer FROM data LIMIT 1";
const expectation = { runId: "job-verifier", sql, targetRevision: targetBinding.sourceRevision };
// The verifier's Worker encodes its Run with the same shared executor and
// frame as every plugin, so its result decodes through the shared decoder.
const frame = queryFrame({ ...expectation,
  table: tableFromArrays({ answer: BigInt64Array.from([7n]) }) });
const producer = { workerGroupId: PARQUET_VERIFIER_PROVIDER_ID,
  entryReference: "verifier-entry", epochReference: "verifier-entry:1" };
const markup = (node: ReactNode) => renderToStaticMarkup(<I18nProvider>{node}</I18nProvider>);

function verifierRun() {
  return queryRunFromPayload(decodeQueryRunPayload(frame, expectation), {
    runId: "run-verifier", durationMs: 7, sql, targetBinding,
    providerId: PARQUET_VERIFIER_PROVIDER_ID,
  });
}

describe("independent non-shipping Parquet verifier", () => {
  test("declares Open, Query and Generate while both Previews remain optional", () => {
    validatePluginCapabilities(declaration.capabilities, verifier.contributions, "parquet");
    validateFormatFrontendRegistry([...BUNDLED_FORMAT_FRONTEND_MODULES, verifier.frontend]);
    expect(declaration.capabilities).toContain("query");
    // Query contributes nothing: the Worker runtime executes it from the
    // verifier's table provider and the Workbench presents the Run.
    expect("query" in verifier.contributions).toBe(false);
    expect(verifier.contributions.metadataPreview).toBeUndefined();
    expect(verifier.contributions.dataPreview).toBeUndefined();
    expect(verifier.contributions.generate).toBeDefined();
    const queryOnly = defineTestPlugin(pluginDeclaration(PLUGIN_MANIFEST_PARQUET_VERIFIER, true, false),
      parquetVerifierFrontendModule, { open: verifier.contributions.open });
    validatePluginCapabilities(queryOnly.declaration.capabilities, queryOnly.contributions, "parquet");
    expect(queryOnly.declaration.capabilities).toEqual(["open", "query"]);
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

  test("its Query Run is the shared Run: one frame, one admission and the shared pages", () => {
    const run = verifierRun();
    expect(run.providerId).toBe(PARQUET_VERIFIER_PROVIDER_ID);
    expect(run.totalRows).toBe(1);
    expect(run.table.numRows).toBe(1);
    expect(admitRunPublication(producer, run, "parquetFile", [verifier])).toBe(true);
    // Another producer's Run, or a Run for a Query-less declaration, is refused.
    expect(admitRunPublication(producer, { ...run, providerId: full.declaration.providerId },
      "parquetFile", [verifier])).toBe(false);
    const openOnly = defineTestPlugin(pluginDeclaration(PLUGIN_MANIFEST_PARQUET_VERIFIER, false, false),
      parquetVerifierFrontendModule, { open: verifier.contributions.open });
    expect(admitRunPublication(producer, run, "parquetFile", [openOnly])).toBe(false);
    // The pages follow the Run's own evidence: plans retained, no batch summaries.
    const pages = offeredRunPages(run);
    expect(pages).toEqual(["summary", "plans"]);
    const summary = markup(<RunSummaryPage query={run} onNavigate={() => {}}
      canNavigate={(page) => pages.includes(page)} />);
    expect(summary).toContain("run-verifier");
    expect(summary).toContain("1 fully drained output rows");
    expect(summary).toMatch(/aria-label="Open [\d,]+ Plan artifacts"/);
    expect(summary).not.toMatch(/aria-label="Open [\d,]+ retained Arrow batches"/);
    const rows = markup(<ArrowGrid table={run.table} columns={run.columns}
      ariaLabel="Run result rows" cellCharacterLimit={run.coverage.cellCharacterLimit} />);
    expect(rows).toContain(">answer<");
    expect(rows).toContain(">7<");
    expect(() => decodeQueryRunPayload(frame, { ...expectation, targetRevision: "wrong" }))
      .toThrow("accepted Run binding");
  });
});
