import { defineDocumentPlugin } from "../src/formats/frontend/documentPlugin";
import { parquetGeneratorContribution } from "../plugins/formats/parquet/generator/parquet";
import type { CompiledPlugin } from "../src/formats/frontend/pluginCapabilities";
import { beforeAll, describe, expect, test } from "bun:test";
import { preloadDeferredPresentations } from "../src/components/workbench/deferredPresentations";
import { renderToStaticMarkup } from "react-dom/server";
import { GenerationPluginPage } from "../src/components/workbench/GenerationPluginPage";
import {
  BUNDLED_FORMAT_FRONTEND_MODULES,
  FormatFrontendProvider,
  createFormatCapabilities,
  createFixedFormatCapabilityStore,
} from "../src/formats/frontend";
import { BUNDLED_PLUGINS } from "../src/formats/frontend/plugins.generated";
import { I18nProvider } from "../src/i18n";
import type { GenerationTabBinding, WorkspacePaneBinding } from "../src/types";
import { generationJob, idleGeneratorController } from "./generationFixtures";
import { installWindowStub, renderWorkbench } from "./workbenchFixtures";

// Deferred views load after the first paint in the app; these server renders
// assert the loaded pages, so their modules are fetched first.
beforeAll(() => preloadDeferredPresentations());

installWindowStub({
  setTimeout: () => 0,
  clearTimeout() {},
  addEventListener() {},
  removeEventListener() {},
});

function generationTab(): GenerationTabBinding {
  const snapshot = generationJob("generating");
  return { tabId: "generation-tab-1", kind: "generation", jobId: snapshot.jobId, snapshot, hasError: false, closing: false };
}

/** A Pane whose active Tab is this generation. */
function generationPane(tab: GenerationTabBinding): WorkspacePaneBinding {
  return { id: "pane-1", tabs: [tab], activeTabId: tab.tabId, activeSession: null, activeGeneration: tab };
}

describe("generation Tab in the Workbench shell", () => {
  test("keeps the accepted plugin's page after the default changes", () => {
    const full = BUNDLED_PLUGINS[0]!;
    // Each synthetic plugin's Generate page names itself, so the test can see
    // which producer's page the Tab kept.
    const make = (pluginId: string, label: string): CompiledPlugin => {
      const plugin = defineDocumentPlugin({
        ...full.declaration,
        pluginId,
        providerId: `prisena.plugin.${pluginId}.v1`,
      }, {}, parquetGeneratorContribution);
      const generate = { ...plugin.contributions.generate!, render: () => <span>{label}</span> };
      return { ...plugin, contributions: { generate },
        frontend: { ...plugin.frontend, pluginContributions: { generate } } };
    };
    const a = make("parquet-a", "A writer page");
    const b = make("parquet-b", "B writer page");
    const capabilities = createFormatCapabilities({
      phase: "synced", admitted: null, fault: null, defaultPlugins: { parquet: "parquet-b" },
    }, [a.frontend, b.frontend,
      ...BUNDLED_FORMAT_FRONTEND_MODULES.filter(module => module.descriptor.targetKind !== "parquetFile")]);
    const original = generationTab();
    const tab = { ...original, snapshot: { ...original.snapshot,
      plugin: { pluginId: "parquet-a", workerGroupId: a.declaration.providerId } } };
    const markup = renderToStaticMarkup(
      <I18nProvider>
        <FormatFrontendProvider store={createFixedFormatCapabilityStore(capabilities)}>
          <GenerationPluginPage tab={tab} controller={idleGeneratorController()} rootSelectionInFlight={false} />
        </FormatFrontendProvider>
      </I18nProvider>,
    );
    expect(markup).toContain("A writer page");
    expect(markup).not.toContain("B writer page");
  });

  test("an Editor Window keeps the owning generation's live actions without creating another job", () => {
    const tab = generationTab();
    // The owner's live generation, mirrored by a controller that starts nothing.
    const markup = renderWorkbench([generationPane(tab)], undefined, {
      auxiliaryWindow: true,
      generatorController: idleGeneratorController(tab.snapshot),
      browserPreview: true,
    });
    expect(markup).toContain("Cancel generation");
    expect(markup).not.toContain("A later generation replaced this batch");
    expect(markup).not.toContain('aria-label="Activity Bar"');
  });
  test("draws the Tab by its folder name, hosts the page in a tabpanel and offers no Session actions", () => {
    const markup = renderWorkbench([generationPane(generationTab())], undefined, { browserPreview: true });
    expect(markup).toContain('data-workspace-tab-title="tpch-0.01-20260904-1711"');
    expect(markup).toContain('role="tab" id="inspection-tab-generation-tab-1" aria-controls="inspection-panel-generation-tab-1" aria-selected="true"');
    expect(markup).toContain('class="inspection-session-surface is-level-generation" id="inspection-panel-generation-tab-1" role="tabpanel"');
    expect(markup).toContain("workspace-column is-level-generation is-active");
    expect(markup).toContain("codicon-database");
    expect(markup).toContain("TPC-H generation");
    expect(markup).toContain('class="structural-breadcrumbs__item is-tone-generation" aria-current="page"');
    expect(markup).not.toContain('aria-label="Open Latest Revision"');
    // The generation page takes the Editor in place of the Welcome.
    expect(markup).not.toContain("Your data engineering workbench");
    expect(markup).toContain("A generation has no outline.");
  });
});
