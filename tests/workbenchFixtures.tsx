import { renderToStaticMarkup } from "react-dom/server";
import { InspectorWorkbench } from "../src/components/workbench/InspectorWorkbench";
import {
  FormatFrontendProvider,
  createCompleteFormatFrontendsForTest,
  createFixedFormatCapabilityStore,
  type FormatCapabilities,
} from "../src/formats/frontend";
import type { GeneratorController } from "../src/generator/useGenerator";
import { I18nProvider } from "../src/i18n";
import { ThemeProvider } from "../src/theme";
import type {
  InspectionSessionBinding,
  WorkspacePaneBinding,
  WorkspaceRootBinding,
  WorkspaceSplitNode,
} from "../src/types";
import { idleGeneratorController } from "./generationFixtures";
import { noopWorkspaceActions } from "./sessionFixtures";

/**
 * The whole Workbench Shell for server and DOM tests: one I18n, capability
 * and theme provider around `InspectorWorkbench`.
 */

/** The window the theme reads the system appearance from while the Shell renders on the server. */
export function installWindowStub(extra: Record<string, unknown> = {}): void {
  Object.defineProperty(globalThis, "window", {
    configurable: true,
    value: {
      matchMedia: () => ({ matches: true, addEventListener() {}, removeEventListener() {} }),
      ...extra,
    },
  });
}

export interface ShellOptions {
  readonly activePaneId?: string;
  readonly runningSessionId?: string | null;
  readonly workspaceRoot?: WorkspaceRootBinding | null;
  readonly browserPreview?: boolean;
  readonly rootSelectionInFlight?: boolean;
  readonly formats?: FormatCapabilities;
  readonly auxiliaryWindow?: boolean;
  readonly generatorController?: GeneratorController;
}

const completeFormatFrontends = createCompleteFormatFrontendsForTest();

/** The Shell over these Panes; one Pane is its own layout unless a split is given. */
export function renderWorkbench(
  panes: readonly WorkspacePaneBinding[],
  layout: WorkspaceSplitNode = { kind: "pane", paneId: panes[0]?.id ?? "pane-1" },
  options: ShellOptions = {},
): string {
  return renderToStaticMarkup(workbenchElement(panes, layout, options));
}

/** The same Shell tree for DOM tests that need Tool portals and layout effects. */
export function workbenchElement(
  panes: readonly WorkspacePaneBinding[],
  layout: WorkspaceSplitNode = { kind: "pane", paneId: panes[0]?.id ?? "pane-1" },
  options: ShellOptions = {},
) {
  return (
    <I18nProvider locale="en">
      <FormatFrontendProvider store={createFixedFormatCapabilityStore(options.formats ?? completeFormatFrontends)}>
        <ThemeProvider>
          <InspectorWorkbench
            auxiliaryWindow={options.auxiliaryWindow}
            generatorController={options.generatorController ?? idleGeneratorController()}
            workspaceRoot={options.workspaceRoot ?? null}
            panes={[...panes]}
            layout={layout}
            activePaneId={options.activePaneId ?? panes[0]?.id ?? "pane-1"}
            rootSelectionInFlight={options.rootSelectionInFlight ?? false}
            runningSessionIds={options.runningSessionId ? [options.runningSessionId] : []}
            error={null}
            errorCategory={null}
            browserPreview={options.browserPreview ?? false}
            workspaceActions={noopWorkspaceActions()}
          />
        </ThemeProvider>
      </FormatFrontendProvider>
    </I18nProvider>
  );
}

/** A Pane holding one active Session's Tab. */
export function paneOf(current: InspectionSessionBinding, id = "pane-1"): WorkspacePaneBinding {
  return { id, tabs: [current.tab], activeTabId: current.tab.tabId, activeSession: current, activeGeneration: null };
}

/** A Pane with no Tab at all. */
export function emptyPane(id = "pane-1"): WorkspacePaneBinding {
  return { id, tabs: [], activeTabId: null, activeSession: null, activeGeneration: null };
}

/** Two side-by-side workspace columns. */
export function twoColumns(first = "pane-1", second = "pane-2", id = "split-1"): WorkspaceSplitNode {
  return {
    kind: "split", id, orientation: "vertical", ratio: 50,
    first: { kind: "pane", paneId: first },
    second: { kind: "pane", paneId: second },
  };
}
