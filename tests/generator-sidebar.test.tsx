import { FormatFrontendProvider, createFixedFormatCapabilityStore, createFormatCapabilities } from "../src/formats/frontend";
import { BUNDLED_PLUGINS } from "../src/formats/frontend/plugins.generated";
import { defineDocumentPlugin } from "../src/formats/frontend/documentPlugin";
import { parquetGeneratorContribution } from "../src/formats/generator/parquet";
import { completeNativeCapabilities } from "./nativeHostFake";
import { describe, expect, test } from "bun:test";
import { renderToStaticMarkup } from "react-dom/server";
import { GeneratorSidebar } from "../src/components/generator/GeneratorSidebar";
import { ActivityBar } from "../src/components/workbench/ActivityBar";
import { I18nProvider } from "../src/i18n";
import { createGenerationDraft } from "../src/generator/generationModel";
import type { GeneratorController } from "../src/generator/useGenerator";
import type { GenerationSnapshot } from "../src/types";
import { generationJob } from "./generationFixtures";

function controller(snapshot: GenerationSnapshot | null = null): GeneratorController {
  return { draft: createGenerationDraft(), snapshot, busy: null, failure: null,
    active: snapshot !== null && ["preparing", "generating", "finalizing", "canceling"].includes(snapshot.phase),
    edit() {}, async pickDirectory() {}, async start() {}, async cancel() {}, async useOutput() {}, async retryStatus() {}, newBatch() {}, show() {},
  };
}
function render(state: GeneratorController) {
  return renderToStaticMarkup(<I18nProvider><FormatFrontendProvider store={createFixedFormatCapabilityStore(completeNativeCapabilities())}><GeneratorSidebar controller={state} root={null} visible browserPreview /></FormatFrontendProvider></I18nProvider>);
}

describe("Generator Activity", () => {
  test("renders a disabled explanation while the default plugin selection is loading", () => {
    // Two compiled plugins present the target, so new work waits for the default.
    const full = BUNDLED_PLUGINS[0]!;
    const second = defineDocumentPlugin({ ...full.declaration, pluginId: "parquet-second",
      providerId: "prisena.plugin.parquet-second.v1" }, {}, parquetGeneratorContribution);
    const unresolved = createFormatCapabilities({
      phase: "syncing", admitted: null, fault: null, defaultPlugins: { parquet: null },
    }, [full.frontend, second.frontend]);
    const markup = renderToStaticMarkup(
      <I18nProvider><FormatFrontendProvider store={createFixedFormatCapabilityStore(unresolved)}>
        <GeneratorSidebar controller={controller()} root={null} visible browserPreview />
      </FormatFrontendProvider></I18nProvider>,
    );
    expect(markup).toContain("Reading the default plugin selection");
    expect(markup).toMatch(/class="generator-sidebar__primary"[^>]*disabled=""/);
  });

  test("adds an accessible third Activity with one roving selected tab", () => {
    const markup = renderToStaticMarkup(<I18nProvider><ActivityBar activeActivity="generator" explorerVisible primarySidebarVisible onSelectActivity={() => {}} onToggleExplorer={() => {}} onTogglePrimarySidebar={() => {}} onOpenSettings={() => {}} /></I18nProvider>);
    expect(markup).toContain('id="activity-generator" type="button" role="tab" aria-selected="true" tabindex="0"');
    expect(markup.match(/role="tab"/g)).toHaveLength(3);
    expect(markup.match(/aria-selected="true"/g)).toHaveLength(1);
  });
  test("lays the draft out as four summarized steps with only the first open", () => {
    const markup = render(controller());
    expect(markup.match(/class="generator-step /g)).toHaveLength(4);
    expect(markup.match(/aria-expanded="true"/g)).toHaveLength(1);
    expect(markup.match(/aria-expanded="false"/g)).toHaveLength(3);
    expect(markup).toContain("TPC-H · SF 0.01");
    expect(markup).toContain("8 of 8 tables");
    expect(markup).toContain("Parquet · default settings");
    expect(markup).toContain("Choose where the folder goes");
    expect(markup).toContain('id="generator-step-destination" class="generator-step__body" hidden=""');
    expect(markup).toContain("Continue");
    expect(markup).not.toContain('role="dialog"');
  });
  test("keeps every step's controls mounted and defaults to the fixed TPC-H choices", () => {
    const markup = render(controller());
    expect(markup).toContain('value="0.01" selected=""');
    // Parquet is the one selected Generator format in this build.
    expect(markup.match(/type="radio"/g)).toHaveLength(1);
    expect(markup.match(/<input(?=[^>]*name="generator-format")(?=[^>]*checked="")[^>]*>/g)).toHaveLength(1);
    expect(markup.match(/type="checkbox"/g)).toHaveLength(10);
    expect(markup).toContain('id="generator-format-options"');
    expect(markup).toContain("Parquet generation settings");
    expect(markup).toContain("No local Workspace folder is open");
    expect(markup).toContain("8 tables → Parquet → 8 outputs");
    expect(markup).toContain("Generate 8 outputs");
    expect(markup).toContain('type="submit" disabled=""');
    expect(markup).toContain("no files are written");
  });
  test("marks a step that needs attention on its header", () => {
    const state = controller();
    state.draft.tables = [];
    const markup = render(state);
    expect(markup).toContain("No tables selected");
    expect(markup).toContain("generator-step is-attention");
    expect(markup).toContain("Select at least one table.");
  });
  test("points a running generation at its tab and hides the form", () => {
    const markup = render(controller(generationJob("generating")));
    expect(markup).toContain("Current generation");
    expect(markup).toContain("Generating");
    expect(markup).toContain("tpch-0.01-20260904-1711");
    expect(markup).toContain("nation · Parquet");
    expect(markup).toContain("Show generation");
    expect(markup).toContain("Cancel generation");
    expect(markup).not.toContain("generator-flow");
    expect(markup).not.toContain("Reveal in Finder");
    expect(markup).not.toContain('role="progressbar"');
  });
  test("keeps cancellation pending until native drain and reopens the form after a failure", () => {
    const canceling = render(controller(generationJob("canceling")));
    expect(canceling).toContain("Canceling");
    expect(canceling).toContain('disabled="">Cancel generation');
    const failed = render(controller(generationJob("failed")));
    expect(failed.indexOf("Native output failed.")).toBeLessThan(failed.indexOf("generator-flow"));
    expect(failed).toContain("New batch");
    expect(failed).toContain("Show generation");
  });
  test("leaves the published outputs to the tab and offers only the way there and the next batch", () => {
    const markup = render(controller(generationJob("completed")));
    expect(markup).toContain("Completed");
    expect(markup).toContain("2 of 2");
    expect(markup).toContain("1.10 KiB");
    expect(markup).toContain("Show generation");
    expect(markup).toContain("New batch");
    expect(markup).not.toContain("Reveal in Finder");
    expect(markup).not.toContain("Open region");
    expect(markup).not.toContain('type="submit"');
  });
});
