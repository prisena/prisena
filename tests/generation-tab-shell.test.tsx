import { defineDocumentPlugin } from "../src/formats/frontend/documentPlugin";
import { parquetGeneratorContribution } from "../src/formats/generator/parquet";
import type { CompiledPlugin } from "../src/formats/frontend/pluginCapabilities";
import { beforeAll, describe, expect, test } from "bun:test";
import { preloadDeferredPresentations } from "../src/components/workbench/deferredPresentations";
import { renderToStaticMarkup } from "react-dom/server";
import { InspectorWorkbench } from "../src/components/workbench/InspectorWorkbench";
import { GenerationPluginPage } from "../src/components/workbench/GenerationPluginPage";
import {
  BUNDLED_FORMAT_FRONTEND_MODULES,
  FormatFrontendProvider,
  createCompleteFormatFrontendsForTest,
  createFormatCapabilities,
  createFixedFormatCapabilityStore,
} from "../src/formats/frontend";
import { BUNDLED_PLUGINS } from "../src/formats/frontend/plugins.generated";
import {} from "../src/formats/frontend/pluginCapabilities";

const completeFormatFrontends = createCompleteFormatFrontendsForTest();
import { I18nProvider } from "../src/i18n";
import { ThemeProvider } from "../src/theme";
import type { GenerationTabBinding, InspectorWorkspaceActions, WorkspacePaneBinding } from "../src/types";
import { generationJob, idleGeneratorController } from "./generationFixtures";
import { createGenerationDraft } from "../src/generator/generationModel";
import type { GeneratorController } from "../src/generator/useGenerator";

// Deferred views load after the first paint in the app; these server renders
// assert the loaded pages, so their modules are fetched first.
beforeAll(() => preloadDeferredPresentations());

Object.defineProperty(globalThis, "window", {
  configurable: true,
  value: {
    matchMedia: () => ({ matches: true, addEventListener() {}, removeEventListener() {} }),
    setTimeout: () => 0,
    clearTimeout() {},
    addEventListener() {},
    removeEventListener() {},
  },
});

const workspaceActions = {
  async openFormat() {},
  activateTab() {}, activatePane() {}, async closeTab() {}, moveTab() {}, splitTab() {}, movePaneGroup() {}, splitPaneGroup() {},
  navigate() {}, dismissError() {}, setSplitRatio() {}, openGenerationTab() {},
  async openFile() {}, async openGeneratedTarget() {}, async pickWorkspaceRoot() {}, async loadWorkspaceEntries() {},
  async activateWorkspaceEntry() {}, async removeWorkspaceRoot() { return true; }, async openMountedRoot() {}, async cancelOpenAttempt() {}, async retryFailedOpen() {}, async reopenLostSession() {},
  async openLatestRevision() {},
} satisfies InspectorWorkspaceActions;

function generationTab(): GenerationTabBinding {
  const snapshot = generationJob("generating");
  return { tabId: "generation-tab-1", kind: "generation", jobId: snapshot.jobId, snapshot, hasError: false, closing: false };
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
    const controller: GeneratorController = {
      draft: createGenerationDraft(), snapshot: tab.snapshot, busy: null, failure: null, active: true,
      edit() {}, async pickDirectory() {}, async start() {}, async cancel() {},
      async useOutput() {}, async retryStatus() {}, newBatch() {}, show() {},
    };
    const markup = renderToStaticMarkup(
      <I18nProvider>
        <FormatFrontendProvider store={createFixedFormatCapabilityStore(completeFormatFrontends)}>
          <ThemeProvider>
            <InspectorWorkbench auxiliaryWindow generatorController={controller}
              workspaceRoot={null}
              panes={[{ id: "pane-1", tabs: [tab], activeTabId: tab.tabId, activeSession: null, activeGeneration: tab }]}
              layout={{ kind: "pane", paneId: "pane-1" }} activePaneId="pane-1"
              rootSelectionInFlight={false} runningSessionIds={[]} error={null} errorCategory={null}
              browserPreview workspaceActions={workspaceActions} />
          </ThemeProvider>
        </FormatFrontendProvider>
      </I18nProvider>,
    );
    expect(markup).toContain("Cancel generation");
    expect(markup).not.toContain("A later generation replaced this batch");
    expect(markup).not.toContain('aria-label="Activity Bar"');
  });
  test("draws the Tab by its folder name, hosts the page in a tabpanel and offers no Session actions", () => {
    const tab = generationTab();
    const pane: WorkspacePaneBinding = { id: "pane-1", tabs: [tab], activeTabId: tab.tabId, activeSession: null, activeGeneration: tab };
    const markup = renderToStaticMarkup(
      <I18nProvider locale="en">
        <FormatFrontendProvider store={createFixedFormatCapabilityStore(completeFormatFrontends)}>
          <ThemeProvider>
            <InspectorWorkbench
              generatorController={idleGeneratorController()}
              workspaceRoot={null}
              panes={[pane]}
              layout={{ kind: "pane", paneId: "pane-1" }}
              activePaneId="pane-1"
              rootSelectionInFlight={false}
              runningSessionIds={[]}
              error={null}
              errorCategory={null}
              browserPreview
              workspaceActions={workspaceActions}
            />
          </ThemeProvider>
        </FormatFrontendProvider>
      </I18nProvider>,
    );
    expect(markup).toContain('data-workspace-tab-title="tpch-0.01-20260904-1711"');
    expect(markup).toContain('role="tab" id="inspection-tab-generation-tab-1" aria-controls="inspection-panel-generation-tab-1" aria-selected="true"');
    expect(markup).toContain('class="inspection-session-surface is-level-generation" id="inspection-panel-generation-tab-1" role="tabpanel"');
    expect(markup).toContain("workspace-column is-level-generation is-active");
    expect(markup).toContain("codicon-database");
    expect(markup).toContain("TPC-H generation");
    expect(markup).toContain('class="structural-breadcrumbs__item is-tone-generation" aria-current="page"');
    expect(markup).not.toContain('aria-label="Open Latest Revision"');
    expect(markup).not.toContain("workspace-welcome");
    expect(markup).toContain("A generation has no outline.");
  });
});
