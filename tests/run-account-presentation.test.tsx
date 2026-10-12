import { describe, expect, test } from "bun:test";
import type { ReactNode } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { ArrowAccountPage, RunResultsPage, RunSummaryPage } from "../src/components/run/RunAccountPages";
import { RunResultContextRail } from "../src/components/run/RunResultContextRail";
import { ArrowGrid } from "../src/components/table/ArrowGrid";
import { I18nProvider } from "../src/i18n";
import type { QueryRun, RunRoutePage } from "../src/types";
import { offeredRunPages } from "../src/workbench/runPages";
import { parquetPluginRun } from "./pluginRunFixtures";
import { mockQueryRun, recordedQueryRun } from "./tabularFixtures";
import { overviewMetricCaptions } from "./overviewMetricQueries";

/** Another producer of the same target, under a synthetic identity. */
const SECOND_PROVIDER_ID = "prisena.plugin.parquet-second.v1";

function renderSummary(query: QueryRun | null, canNavigate?: (page: RunRoutePage) => boolean) {
  return renderToStaticMarkup(
    <I18nProvider>
      <RunSummaryPage query={query} onNavigate={() => {}} canNavigate={canNavigate} />
    </I18nProvider>,
  );
}

describe("Run pages under the Account Grid", () => {
  test("every Run summary metric states its own retained evidence in the bottom caption", () => {
    const complete = { ...mockQueryRun, totalBatches: mockQueryRun.batches.length };
    expect(overviewMetricCaptions(renderSummary(complete))).toEqual([
      `${complete.coverage.retainedRows.toLocaleString("en")} rows retained`,
      `${complete.batches.length} of ${complete.totalBatches} batches retained`,
      "Engine-native plans retained",
    ]);

    const partial = { ...mockQueryRun, totalRows: 6_000, totalBatches: 12,
      coverage: { ...mockQueryRun.coverage, totalRows: 6_000, retainedRows: 500 } };
    expect(overviewMetricCaptions(renderSummary(partial))).toEqual([
      "500 rows retained",
      `${partial.batches.length} of 12 batches retained`,
      "Engine-native plans retained",
    ]);

    expect(overviewMetricCaptions(renderSummary(partial, () => false))).toEqual([
      "500 rows retained",
      `${partial.batches.length} of 12 batches retained; this Run offers no Arrow page`,
      `${partial.planEvidence.artifacts.length} engine-native artifacts retained; this Run offers no Plans page`,
    ]);
  });

  test("shows frozen resource limits as application evidence and keeps live usage separate", () => {
    const markup = renderSummary({ ...mockQueryRun, resources: { cohortId: "query-cohort-7", policyRevision: "settings-12", queryMemoryMib: 256, queryExecutionUnits: 4, executionWeight: 2 } });
    expect(markup).toContain("query-cohort-7");
    expect(markup).toContain("settings-12");
    expect(markup).toContain("Frozen Query resource policy");
    expect(markup).not.toContain("Memory reserved now");
  });

  test("shows only the Run's recorded frozen settings", () => {
    expect(renderSummary(mockQueryRun)).not.toContain("Frozen execution settings");
    const run = { ...mockQueryRun, settings: {
      schema: { profileId: "settings.datafusion.parquet.v2", sha256: "a".repeat(64) },
      values: [{ valueKind: "integer", key: "queryEngine.executorThreads", value: 2 }],
    } } as const;
    const old = renderSummary(run);
    expect(old).toContain("Frozen execution settings");
    expect(old).toContain("queryEngine.executorThreads");
    expect(old).toContain(">2<");
    const next = renderSummary({ ...run, settings: { ...run.settings,
      values: [{ valueKind: "integer", key: "queryEngine.executorThreads", value: 4 }] } });
    expect(next).toContain(">4<");
    expect(renderSummary(run)).toBe(old);
  });

  test("missing per-Run Plan and Arrow evidence keeps claims but removes empty-page actions", () => {
    const limited = { ...mockQueryRun,
      planEvidence: { ...mockQueryRun.planEvidence, artifacts: [] },
      batches: [], totalBatches: 0 };
    const markup = renderSummary(limited, () => false);
    expect(markup).toContain("Plan artifacts");
    expect(markup).not.toContain("Open 0 Plan artifacts");
    expect(markup).not.toContain("Open 0 retained Arrow batches");
  });

  test("composes the Run summary as one Account Grid page", () => {
    const markup = renderSummary(mockQueryRun);

    expect(markup).toContain("account-page run-summary-page");
    // A Run's subject is the Run, not a file, so the band names it directly.
    expect(markup).toContain("account-subject");
    expect(markup).toContain("run · 01JQ4Q7B");

    // Rows, Arrow batches and Plan artifacts: the wholes the Run's pages list.
    expect(markup).toContain("account-page__claims");
    expect(markup.match(/role="listitem"/g)?.length).toBe(3);

    // The statement is the source text the engine was given, not a rendering
    // of something derived from it.
    expect(markup).toContain("Statement");
    expect(markup).toContain("source artifact");
    expect(markup).toContain("account-card is-data is-body-raw is-wide");

    // The run overview was the only page in the app using this Panel variant.
    expect(markup).not.toContain("editorSection");
    expect(markup).not.toContain("run-overview-page");
  });

  test("offers the way to make a Run rather than reporting an empty one", () => {
    const markup = renderSummary(null);

    expect(markup).toContain("not applicable");
    expect(markup).toContain("account-chip--coverage is-declared");
    // No Run yet is a state of the Tab, so nothing here may read as a failure.
    expect(markup).not.toContain("is-warning");
    expect(markup).not.toContain("is-danger");
  });
});

describe("one Run presentation for every plugin", () => {
  const markup = (node: ReactNode) => renderToStaticMarkup(<I18nProvider>{node}</I18nProvider>);
  const pages = (run: QueryRun) => [
    markup(<RunSummaryPage query={run} onNavigate={() => {}}
      canNavigate={(page) => offeredRunPages(run).includes(page)} />),
    markup(<ArrowAccountPage query={run} />),
    markup(<RunResultsPage query={run} />),
    markup(<RunResultContextRail query={run} />),
    markup(<ArrowGrid table={run.table} columns={run.columns} ariaLabel="Run result rows"
      cellCharacterLimit={run.coverage.cellCharacterLimit} />),
  ];

  test("the same Run renders the same pages whichever plugin produced it", () => {
    const fromParquet = parquetPluginRun(mockQueryRun);
    const fromSecond = parquetPluginRun(mockQueryRun, SECOND_PROVIDER_ID);
    expect(fromParquet.providerId).not.toBe(fromSecond.providerId);
    expect(offeredRunPages(fromParquet)).toEqual(offeredRunPages(fromSecond));
    expect(pages(fromSecond)).toEqual(pages(fromParquet));
    // Nothing on the pages names or depends on the producer.
    for (const page of pages(fromSecond)) {
      expect(page).not.toContain(SECOND_PROVIDER_ID);
    }
  });

  test("the recorded Run's rows, batches and statement come from its frame", () => {
    const run = recordedQueryRun;
    const [summary, arrow, results, rail, grid] = pages(run);
    // A caption reports retained evidence without claiming execution details.
    expect(summary).not.toContain("fully drained");
    expect(arrow).toContain("run-arrow-page");
    // The Run's figures are the Summary's; the Arrow page does not repeat them.
    expect(arrow).not.toContain("account-page__claims");
    expect(results).toContain("This Run&#x27;s rows are shown in the Run Result Tool View.");
    expect(rail).toContain(`${run.coverage.retainedRows} captured of ${run.totalRows} rows`);
    expect(grid).toContain(`aria-rowcount="${run.table.numRows + 1}"`);
    expect(run.coverage.retainedRows).toBe(run.table.numRows);
    // An unbounded capture states no bound it did not hit.
    expect(rail).not.toContain("Row bound reached");
    expect(rail).not.toContain("Payload bound reached");
    expect(rail).not.toContain("cells shown to their first");
    // The rows came from the file's own table.
    expect(run.tables).toEqual(["data"]);
    expect(rail).toContain("Tables read");
  });

  test("the Result rail names the Session tables the Run read, and none it did not", () => {
    const metadata = markup(<RunResultContextRail query={{ ...mockQueryRun, tables: ["data", "row_groups"] }} />);
    expect(metadata).toContain("Tables read");
    expect(metadata).toContain("data, row_groups");
    const none = markup(<RunResultContextRail query={{ ...mockQueryRun, tables: [] }} />);
    expect(none).not.toContain("Tables read");
  });

  test("the Result rail names each bound that held the capture back", () => {
    const bounded: QueryRun = { ...mockQueryRun, totalRows: 9_000,
      coverage: { ...mockQueryRun.coverage, totalRows: 9_000, rowLimited: true, byteLimited: true,
        truncatedCells: 3, cellCharacterLimit: 4_096, rowLimit: 500,
        payloadLimitBytes: 8 * 1024 * 1024 } };
    const rail = markup(<RunResultContextRail query={bounded} />);
    expect(rail).toContain("Row bound reached · 500 rows");
    expect(rail).toContain("Payload bound reached · 8");
    expect(rail).toContain("3 cells shown to their first 4,096 characters");
    expect(rail).toContain(`${bounded.coverage.retainedRows} captured of 9,000 rows`);
  });
});
