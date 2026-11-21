import { describe, expect, test } from "bun:test";
import { renderToStaticMarkup } from "react-dom/server";
import { GenerationTabPage } from "../src/components/generator/GenerationTabPage";
import { preloadGenerationTabPage } from "../src/components/generator/DeferredGenerationTabPage";
import { GenerationPluginPage } from "../src/components/workbench/GenerationPluginPage";
import { FormatFrontendProvider, createCompleteFormatFrontendsForTest, createFixedFormatCapabilityStore } from "../src/formats/frontend";
import { I18nProvider } from "../src/i18n";
import type { GenerationSnapshot, GenerationTabBinding } from "../src/types";
import { generationJob, idleGeneratorController as controller } from "./generationFixtures";
import { overviewMetricCaptions } from "./overviewMetricQueries";

function tab(snapshot: GenerationSnapshot): GenerationTabBinding {
  return { tabId: "generation-tab-1", kind: "generation", jobId: snapshot.jobId, snapshot, hasError: snapshot.phase === "failed", closing: false };
}
function render(snapshot: GenerationSnapshot, live: GenerationSnapshot | null = snapshot) {
  return renderToStaticMarkup(<I18nProvider><GenerationTabPage tab={tab(snapshot)} controller={controller(live)} rootSelectionInFlight={false} /></I18nProvider>);
}

describe("generation Tab page", () => {
  test("every generation phase keeps meaningful text below all four metrics", () => {
    const phases = ["preparing", "generating", "finalizing", "canceling", "completed", "failed", "canceled"] as const;
    for (const phase of phases) {
      const captions = overviewMetricCaptions(render(generationJob(phase)));
      expect(captions.slice(0, 3)).toEqual([
        "tpchgen 2.0.2 logical rows",
        "region · nation",
        "2 outputs · one format per batch",
      ]);
      expect(captions).toHaveLength(4);
      expect(captions[3]).toBe(phase === "completed" ? "1.10 KiB published"
        : phase === "failed" || phase === "canceled" ? "nothing was published"
        : phase === "generating" ? "12 rows in the current output" : "0 rows in the current output");
    }
  });

  test("the accepted writer's page is the shared Generation page, which keeps Cancel", async () => {
    // The page loads after the first paint in the app; this server render
    // asserts the loaded page.
    await preloadGenerationTabPage();
    const snapshot = generationJob("generating", {
      plugin: { pluginId: "parquet", workerGroupId: "prisena.plugin.parquet.v1" },
    });
    const markup = renderToStaticMarkup(<I18nProvider>
      <FormatFrontendProvider store={createFixedFormatCapabilityStore(createCompleteFormatFrontendsForTest())}>
        <GenerationPluginPage tab={tab(snapshot)} controller={controller(snapshot)} rootSelectionInFlight={false} />
      </FormatFrontendProvider>
    </I18nProvider>);
    // The producer's Generate contribution renders the one Generation page;
    // no plugin draws its own loading content.
    expect(markup).toBe(render(snapshot));
    expect(markup).toContain("Cancel generation");
    expect(markup).not.toContain('role="progressbar"');
  });
  test("states the batch as an Account Grid page with the step rail in its identity band", () => {
    const markup = render(generationJob("generating"));
    expect(markup).toMatch(/<h1[^>]*>tpch-0\.01-20260904-1711<\/h1>/);
    expect(markup).toContain("TPC-H generation");
    expect(markup).toContain('aria-label="Generation steps"');
    expect(markup).toContain("Prepare · done");
    expect(markup).toContain('aria-current="step"');
    expect(markup).toContain("Generate · in progress");
    expect(markup.match(/ · not started</g)).toHaveLength(2);
    expect(markup).toContain("SF 0.01");
    expect(markup).toContain("region · nation");
    expect(markup).toContain("1 of 2");
    expect(markup).toContain("12 rows in the current output");
  });
  test("shows progress and the way to cancel while the walk is on, and no outputs", () => {
    const markup = render(generationJob("generating"));
    expect(markup).toContain("Progress");
    expect(markup).toContain("nation · Parquet");
    expect(markup).toContain("Cancel generation");
    expect(markup).toContain("Writer configuration");
    expect(markup).not.toContain("Published outputs");
    expect(markup).not.toContain("Reveal in Finder");
    expect(markup).not.toContain("New batch");
  });
  test("lists every published target with its own Open once the batch is complete", () => {
    const markup = render(generationJob("completed"));
    expect(markup.match(/ · done</g)).toHaveLength(4);
    expect(markup).toContain("Published outputs");
    expect(markup).toContain('aria-label="Open region · Parquet"');
    expect(markup).toContain('aria-label="Open nation · Parquet"');
    expect(markup).toContain("/Data/tpch-0.01-20260904-1711/parquet/nation.parquet");
    expect(markup).toContain("1.10 KiB published");
    expect(markup).toContain("Reveal in Finder");
    expect(markup).toContain("New batch");
    expect(markup).not.toContain("Cancel generation");
    expect(markup).not.toContain('disabled=""');
  });
  test("keeps an ended batch's record but hands its actions to the later generation", () => {
    const markup = render(generationJob("completed"), generationJob("preparing", { jobId: "job-2" }));
    expect(markup).toContain("Published outputs");
    expect(markup.match(/disabled=""[^>]*aria-label="Open [a-z]+ · Parquet"/g)).toHaveLength(2);
    expect(markup).toContain("A later generation replaced this batch in this window.");
    expect(markup).not.toContain("Reveal in Finder");
    expect(markup).not.toContain("New batch");
  });
  test("stops the rail where a failed walk was and names the failure in the boundary", () => {
    const markup = render(generationJob("failed"));
    expect(markup).toContain("Prepare · stopped");
    expect(markup).toContain("Generation failed");
    expect(markup).toContain("Prisena could not write the generated file. Check free space");
    expect(markup).toContain("No output batch was published.");
    expect(markup).toContain("writeFailed");
    expect(markup).toContain("<summary>Failure details</summary>");
    expect(markup).not.toContain("Published outputs");
    // The outcome is a reading of the same depth as the configuration and is
    // authored first; a wrapper that forgot to declare its body would sort it
    // to the foot of the page as a footnote.
    expect(markup.indexOf("Generation failed</span>")).toBeGreaterThan(0);
    expect(markup.indexOf("Generation failed</span>")).toBeLessThan(markup.indexOf("Writer configuration</span>"));
  });
  test("keeps the published outputs as the page's deepest account, after the configuration", () => {
    const markup = render(generationJob("completed"));
    expect(markup.indexOf("Writer configuration</span>")).toBeLessThan(markup.indexOf("Published outputs</span>"));
  });
  test("freezes the accepted writer settings with their full precision", () => {
    const completed = generationJob("completed");
    const snapshot = { ...completed, formatOptions: { ...completed.formatOptions, parquet: {
      ...completed.formatOptions.parquet, bloomColumns: "keys", bloomFpp: 0.00010001, pageRows: 10_000,
    } } };
    const markup = render(snapshot);
    expect(markup).toContain("0.00010001");
    expect(markup).toContain("TPC-H key columns");
    expect(markup).toContain("10,000");
    expect(markup).not.toContain("<input");
  });
});
