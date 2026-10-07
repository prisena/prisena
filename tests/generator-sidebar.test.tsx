import { FormatFrontendProvider, createFixedFormatCapabilityStore, createFormatCapabilities } from "../src/formats/frontend";
import { BUNDLED_PLUGINS } from "../src/formats/frontend/plugins.generated";
import { defineDocumentPlugin } from "../src/formats/frontend/documentPlugin";
import { parquetGeneratorContribution } from "../plugins/formats/parquet/generator/parquet";
import { completeNativeCapabilities } from "./nativeHostFake";
import { describe, expect, test } from "bun:test";
import { renderToStaticMarkup } from "react-dom/server";
import { act, useState } from "react";
import { GeneratorSidebar } from "../src/components/generator/GeneratorSidebar";
import { ActivityBar } from "../src/components/workbench/ActivityBar";
import { I18nProvider } from "../src/i18n";
import type { GeneratorController } from "../src/generator/useGenerator";
import { useGenerator } from "../src/generator/useGenerator";
import type { GeneratorApi } from "../src/api/generatorApi";
import { generationJob, idleGeneratorController as controller } from "./generationFixtures";
import { createGenerationDraft, transitionGenerationDraft } from "../src/generator/generationModel";
import { mountReactDom } from "./reactDomFixture";

function render(state: GeneratorController, capabilities = completeNativeCapabilities()) {
  return renderToStaticMarkup(<I18nProvider><FormatFrontendProvider store={createFixedFormatCapabilityStore(capabilities)}><GeneratorSidebar controller={state} root={null} visible browserPreview /></FormatFrontendProvider></I18nProvider>);
}

describe("Generator Activity", () => {
  test("Continue hands keyboard focus to the newly opened step, with every step reachable", async () => {
    const dom = await mountReactDom(<I18nProvider><FormatFrontendProvider store={createFixedFormatCapabilityStore(completeNativeCapabilities())}>
      <GeneratorSidebar controller={controller()} root={null} visible />
    </FormatFrontendProvider></I18nProvider>);
    try {
      for (const [from, to] of [["dataset", "tables"], ["tables", "format"], ["format", "destination"]] as const) {
        const next = dom.container.querySelector<HTMLButtonElement>(`#generator-step-${from} .generator-step__next button`)!;
        await act(async () => { next.focus(); });
        await dom.click(next);
        const header = dom.container.querySelector<HTMLButtonElement>(`[aria-controls="generator-step-${to}"]`)!;
        expect(header.getAttribute("aria-expanded")).toBe("true");
        expect(document.activeElement).toBe(header);
      }
      const name = dom.container.querySelector<HTMLInputElement>("#generator-directory-name")!;
      await act(async () => { name.focus(); });
      expect(document.activeElement).toBe(name);
      expect(dom.container.querySelectorAll(".generator-step__header")).toHaveLength(4);
    } finally { await dom.dispose(); }
  });
  for (const phase of ["generating", "completed"] as const) test(`${phase} batches keep their accepted name and New batch restores automatic naming only after completion`, async () => {
    const frozen = generationJob(phase);
    const api: GeneratorApi = {
      async getGenerationState() { return frozen; }, async pickGenerationDirectory() { return null; },
      async startGeneration() { throw new Error("Unexpected generation"); }, async cancelGeneration() { throw new Error("Unexpected cancellation"); },
      async openGeneratedTarget() { throw new Error("Unexpected open"); }, async revealGenerationDirectory() {},
    };
    let current!: GeneratorController;
    function Sidebar() {
      current = useGenerator({ root: null, openTarget: async () => {}, refreshRoot: async () => {}, showJob() {}, api });
      return <I18nProvider><FormatFrontendProvider store={createFixedFormatCapabilityStore(completeNativeCapabilities())}>
        <GeneratorSidebar controller={current} root={null} visible />
      </FormatFrontendProvider></I18nProvider>;
    }
    const dom = await mountReactDom(<I18nProvider><Sidebar /></I18nProvider>);
    try {
      await act(async () => { current.edit(draft => transitionGenerationDraft(draft, { type: "directoryName", directoryName: "my-batch" })); });
      expect(current.snapshot?.directoryName).toBe(frozen.directoryName);
      expect(dom.container.textContent).toContain(frozen.directoryName);
      await act(async () => { current.newBatch(); });
      if (phase === "generating") {
        expect(current.snapshot).toBe(frozen);
      } else {
        expect(current.snapshot).toBeNull();
        expect(current.draft.directoryNameMode).toBe("automatic");
        expect(current.draft.directoryName).toStartWith("tpch-0.01-");
        const stamp = current.draft.directoryName.slice("tpch-0.01-".length);
        await dom.select(dom.container.querySelector<HTMLSelectElement>("#generator-scale")!, "0.001");
        expect(current.draft.directoryName).toBe(`tpch-0.001-${stamp}`);
      }
      expect(frozen.directoryName).toBe("tpch-0.01-20260904-1711");
    } finally { await dom.dispose(); }
  });
  test("scale follows the automatic folder name and preserves a name edited in the sidebar", async () => {
    function DraftSidebar() {
      const [draft, edit] = useState(() => createGenerationDraft(new Date("2026-10-07T01:02:03Z")));
      return <I18nProvider><FormatFrontendProvider store={createFixedFormatCapabilityStore(completeNativeCapabilities())}>
        <GeneratorSidebar controller={{ ...controller(), draft, edit }} root={null} visible />
      </FormatFrontendProvider></I18nProvider>;
    }
    const dom = await mountReactDom(<DraftSidebar />);
    try {
      const scale = dom.container.querySelector<HTMLSelectElement>("#generator-scale")!;
      await dom.select(scale, "0.001");
      const name = dom.container.querySelector<HTMLInputElement>("#generator-directory-name")!;
      expect(name.value).toBe("tpch-0.001-20261007-010203");
      await dom.click(dom.container.querySelector<HTMLButtonElement>('[aria-controls="generator-step-destination"]')!);
      await dom.input(name, "my-batch");
      expect(name.value).toBe("my-batch");
      await dom.select(scale, "1");
      expect(name.value).toBe("my-batch");
    } finally { await dom.dispose(); }
  });
  test("renders a disabled explanation while the default plugin selection is loading", () => {
    // Two compiled plugins present the target, so new work waits for the default.
    const full = BUNDLED_PLUGINS[0]!;
    const second = defineDocumentPlugin({ ...full.declaration, pluginId: "parquet-second",
      providerId: "prisena.plugin.parquet-second.v1" }, {}, parquetGeneratorContribution);
    const unresolved = createFormatCapabilities({
      phase: "syncing", admitted: null, fault: null, defaultPlugins: { parquet: null },
    }, [full.frontend, second.frontend]);
    const markup = render(controller(), unresolved);
    expect(markup).toContain("Reading the default plugin selection");
    expect(markup).toContain('type="submit" disabled=""');
  });

  test("adds an accessible third Activity with one roving selected tab", () => {
    const markup = renderToStaticMarkup(<I18nProvider><ActivityBar activeActivity="generator" explorerVisible primarySidebarVisible onSelectActivity={() => {}} onToggleExplorer={() => {}} onTogglePrimarySidebar={() => {}} onOpenSettings={() => {}} /></I18nProvider>);
    expect(markup).toContain('id="activity-generator" type="button" role="tab" aria-selected="true" tabindex="0"');
    expect(markup.match(/role="tab"/g)).toHaveLength(3);
    expect(markup.match(/aria-selected="true"/g)).toHaveLength(1);
  });
  test("lays the draft out as four summarized steps with only the first open", () => {
    const markup = render(controller());
    expect(markup.match(/aria-controls="generator-step-/g)).toHaveLength(4);
    expect(markup.match(/aria-expanded="true"/g)).toHaveLength(1);
    expect(markup.match(/aria-expanded="false"/g)).toHaveLength(3);
    expect(markup).toContain("TPC-H · SF 0.01");
    expect(markup).toContain("8 of 8 tables");
    expect(markup).toContain("Parquet · default settings");
    expect(markup).toContain("Choose where the folder goes");
    expect(markup).toMatch(/id="generator-step-destination"[^>]*hidden=""/);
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
    expect(markup).toMatch(/aria-controls="generator-step-tables"(?:(?!<\/button>)[\s\S])*· Needs attention/);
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
    expect(markup).not.toContain('aria-labelledby="generator-flow-title"');
    expect(markup).not.toContain("Reveal in Finder");
    expect(markup).not.toContain('role="progressbar"');
  });
  test("keeps cancellation pending until native drain and reopens the form after a failure", () => {
    const canceling = render(controller(generationJob("canceling")));
    expect(canceling).toContain("Canceling");
    expect(canceling).toContain('disabled="">Cancel generation');
    const failed = render(controller(generationJob("failed")));
    expect(failed.indexOf("Native output failed."))
      .toBeLessThan(failed.indexOf('id="generator-flow-title"'));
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
