import { describe, expect, test } from "bun:test";
import { renderToStaticMarkup } from "react-dom/server";
import { GenerationTabPage } from "../src/components/generator/GenerationTabPage";
import { preloadGenerationTabPage } from "../src/components/generator/DeferredGenerationTabPage";
import { GenerationPluginPage } from "../src/components/workbench/GenerationPluginPage";
import { FormatFrontendProvider, createCompleteFormatFrontendsForTest, createFixedFormatCapabilityStore } from "../src/formats/frontend";
import { I18nProvider } from "../src/i18n";
import { createGenerationDraft } from "../src/generator/generationModel";
import type { GeneratorController } from "../src/generator/useGenerator";
import type { GenerationSnapshot, GenerationTabBinding } from "../src/types";
import { generationJob } from "./generationFixtures";

function controller(snapshot: GenerationSnapshot | null): GeneratorController {
  return { draft: createGenerationDraft(), snapshot, busy: null, failure: null,
    active: snapshot !== null && ["preparing", "generating", "finalizing", "canceling"].includes(snapshot.phase),
    edit() {}, async pickDirectory() {}, async start() {}, async cancel() {}, async useOutput() {}, async retryStatus() {}, newBatch() {}, show() {},
  };
}
function tab(snapshot: GenerationSnapshot): GenerationTabBinding {
  return { tabId: "generation-tab-1", kind: "generation", jobId: snapshot.jobId, snapshot, hasError: snapshot.phase === "failed", closing: false };
}
function render(snapshot: GenerationSnapshot, live: GenerationSnapshot | null = snapshot) {
  return renderToStaticMarkup(<I18nProvider><GenerationTabPage tab={tab(snapshot)} controller={controller(live)} rootSelectionInFlight={false} /></I18nProvider>);
}

describe("generation Tab page", () => {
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
    expect(markup).toContain('class="account-page generation-page is-generating"');
    expect(markup).toContain("nation · Parquet");
    expect(markup).toContain("1 of 2");
    expect(markup).toContain("Cancel generation");
    expect(markup).not.toContain("parquet-generation-loading");
    expect(markup).not.toContain('role="progressbar"');
  });
  test("states the batch as an Account Grid page with the step rail in its identity band", () => {
    const markup = render(generationJob("generating"));
    expect(markup).toContain('class="account-page generation-page is-generating"');
    expect(markup).toContain("TPC-H generation");
    expect(markup).toContain("tpch-0.01-20260904-1711");
    expect(markup).toContain('aria-label="Generation steps"');
    expect(markup).toContain('class="generation-flow__step is-done"');
    expect(markup).toContain('class="generation-flow__step is-current" aria-current="step"');
    expect(markup.match(/generation-flow__step is-pending/g)).toHaveLength(2);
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
    expect(markup).toContain('class="generation-flow is-complete"');
    expect(markup.match(/generation-flow__step is-done/g)).toHaveLength(4);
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
    expect(markup.match(/generation-outputs__open" disabled=""/g)).toHaveLength(2);
    expect(markup).toContain("A later generation replaced this batch in this window.");
    expect(markup).not.toContain("Reveal in Finder");
    expect(markup).not.toContain("New batch");
  });
  test("stops the rail where a failed walk was and names the failure in the boundary", () => {
    const markup = render(generationJob("failed"));
    expect(markup).toContain('class="generation-flow is-stopped"');
    expect(markup).toContain("generation-flow__step is-stopped");
    expect(markup).toContain("Generation failed");
    expect(markup).toContain("Native output failed.");
    expect(markup).toContain("No output batch was published.");
    expect(markup).toContain("writeFailed");
    expect(markup).toContain('<details class="evidence-warnings is-standalone" open="">');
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
