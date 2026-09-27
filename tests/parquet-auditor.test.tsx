import { defineTestPlugin } from "./completePluginTestAdapter";
import { describe, expect, test } from "bun:test";
import type { ReactNode } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { tableFromArrays } from "apache-arrow";
import { I18nProvider } from "../src/i18n";
import { mockOverview } from "../src/mockData";
import { BUNDLED_PLUGINS } from "../src/formats/frontend/plugins.generated";
import { pluginDeclaration, validatePluginCapabilities } from "../src/formats/frontend/pluginCapabilities";
import { PLUGIN_MANIFEST_PARQUET_AUDITOR } from "../src/formats/frontend/manifests.generated";
import { BUNDLED_FORMAT_FRONTEND_MODULES, validateFormatFrontendRegistry } from "../src/formats/frontend";
import { parquetAuditorFrontendModule, PARQUET_AUDITOR_PROVIDER_ID } from "../src/formats/frontend/parquetAuditor";
import { parquetAuditorCapabilities } from "../src/formats/frontend/parquetAuditorCapabilities";
import { decodeQueryRunPayload, queryRunFromPayload } from "../src/api/tabularPayload";
import { admitRunPublication, offeredRunPages } from "../src/workbench/runPages";
import type { InspectionPreviewState, ParquetInspectorActions } from "../src/types";
import { queryFrame, recordedPayloads, recordedPreview } from "./tabularFixtures";

const full = BUNDLED_PLUGINS[0]!;
const declaration = pluginDeclaration(PLUGIN_MANIFEST_PARQUET_AUDITOR, true, true);
const auditor = defineTestPlugin(declaration, parquetAuditorFrontendModule,
  parquetAuditorCapabilities);
const targetBinding = {
  targetKind: "parquetFile" as const,
  sourceName: "demo.parquet", sourceRevision: "rev-auditor",
  sourceAccess: { kind: "local" as const }
};
const sql = "SELECT 7 AS answer FROM data LIMIT 1";
const expectation = { runId: "job-auditor", sql, targetRevision: targetBinding.sourceRevision };
const markup = (node: ReactNode) => renderToStaticMarkup(<I18nProvider>{node}</I18nProvider>);

describe("independent non-shipping Parquet auditor", () => {
  test("owns both Previews and validates all five declared capabilities", () => {
    validatePluginCapabilities(declaration.capabilities, auditor.contributions, "parquet");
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

  test("its Query Run decodes and is admitted like every plugin's Run", () => {
    expect("query" in auditor.contributions).toBe(false);
    const frame = queryFrame({ ...expectation,
      table: tableFromArrays({ answer: BigInt64Array.from([7n]) }) });
    const run = queryRunFromPayload(decodeQueryRunPayload(frame, expectation), {
      runId: "run-auditor", durationMs: 7, sql, targetBinding,
      providerId: PARQUET_AUDITOR_PROVIDER_ID,
    });
    const producer = { workerGroupId: PARQUET_AUDITOR_PROVIDER_ID,
      entryReference: "auditor-entry", epochReference: "auditor-entry:1" };
    expect(admitRunPublication(producer, run, "parquetFile", [auditor])).toBe(true);
    expect(admitRunPublication(null, run, "parquetFile", [auditor])).toBe(false);
    expect(offeredRunPages(run)).toEqual(["summary", "plans"]);
    expect(run.table.getChildAt(0)?.get(0)).toBe(7n);
  });

  test("its own Preview frame renders the recorded Arrow window through the shared grid", () => {
    const Preview = auditor.contributions.dataPreview!.render;
    const data = recordedPreview({ kind: "file" }, 0, 3);
    if (data.kind !== "rows") throw new Error("Recorded Preview has no rows");
    const state: InspectionPreviewState = { requestId: "preview-auditor", scope: { kind: "file" },
      scopeKey: "file", offset: 0, limit: 3, navigationOffsets: [0], data, loading: false, error: null };
    const actions = {} as ParquetInspectorActions;
    const html = markup(<Preview state={state} actions={actions} />);
    expect(html).toContain('aria-label="Auditor Preview rows"');
    expect(html).toContain(`>${data.table.schema.fields[0]!.name}<`);
    expect(html.match(/role="row"/g)?.length).toBeGreaterThan(1);
    const loading = markup(<Preview state={{ ...state, data: null, loading: true }} actions={actions} />);
    expect(loading).toContain('role="status"');
    // The recorded Worker frame for a Page that holds no data rows.
    expect(recordedPayloads.pageUnavailable.kind).toBe("unavailable");
    const unavailable = markup(<Preview state={{ ...state, data: recordedPayloads.pageUnavailable }}
      actions={actions} />);
    expect(unavailable).toContain("Preview unavailable");
    expect(unavailable).not.toContain("Auditor Preview rows");
  });
});
