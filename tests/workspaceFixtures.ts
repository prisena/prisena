import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { projectActiveTabTools as projectActiveTabToolsWith } from "../src/components/workbench/activeTabTools";
import {
  FormatFrontendProvider,
  createCompleteFormatFrontendsForTest,
  createFixedFormatCapabilityStore,
} from "../src/formats/frontend";
import { I18nProvider } from "../src/i18n";
import type { InspectionTabBinding } from "../src/types";
import { useWorkspaceSources } from "../src/workbench/useWorkspaceSources";
import { reduceWorkspaceAction, type WorkspaceDispatch } from "../src/workbench/useWorkspaceReducer";
import type { InspectorWorkspaceState } from "../src/workbench/workspaceState";
import { fileTabBinding, runExecution } from "./sessionFixtures";

/** Workspace controller and Tab helpers shared by the Workbench state suites. */

/** The complete bundled format frontends, as every selected Function is declared. */
export const completeFormatFrontends = createCompleteFormatFrontendsForTest();

type WorkspaceSources = ReturnType<typeof useWorkspaceSources>;

/**
 * Drives the real Open controller over the real reducer.
 *
 * The hook's own callbacks are what own the Retry-to-Open handoff, and nothing
 * below them can see it: the reducer is handed the outcome, and the page is
 * rendered from state. `renderToStaticMarkup` runs the hook body — `useRef` and
 * `useCallback` are all this needs — and the callbacks stay valid afterwards
 * because they close over the ref rather than over a mounted instance. Effects
 * do not run, so the request poll never starts, which is what this wants.
 */
export function driveWorkspaceSources(
  initial: InspectorWorkspaceState,
  initializeSession: Parameters<typeof useWorkspaceSources>[0]["initializeSession"] = async () => {},
) {
  const workspaceRef = { current: initial };
  const dispatch: WorkspaceDispatch = (action) => {
    const result = reduceWorkspaceAction(workspaceRef.current, action);
    if (!result.accepted) return false;
    workspaceRef.current = result.state;
    return true;
  };
  const captured: { actions: WorkspaceSources | null } = { actions: null };
  function Probe() {
    captured.actions = useWorkspaceSources({ workspaceRef, dispatch, initializeSession });
    return null;
  }
  renderToStaticMarkup(createElement(I18nProvider, {
    children: createElement(FormatFrontendProvider, {
      store: createFixedFormatCapabilityStore(completeFormatFrontends),
      children: createElement(Probe),
    }),
  }));
  const actions = captured.actions;
  if (!actions) throw new Error("the probe never ran the hook");
  return { workspaceRef, dispatch, actions, state: () => workspaceRef.current };
}

/** Test-local default: production call sites read the live realm directory. */
export function projectActiveTabTools(
  binding: Parameters<typeof projectActiveTabToolsWith>[0],
  capabilities: Parameters<typeof projectActiveTabToolsWith>[1] = completeFormatFrontends,
) {
  return projectActiveTabToolsWith(binding, capabilities);
}

/** A Run Tab over the recorded Overview's Session, bound to `runId`. */
export function runTabBinding(
  runId: string,
  overrides: Partial<Extract<InspectionTabBinding, { kind: "run" }>> = {},
): Extract<InspectionTabBinding, { kind: "run" }> {
  return {
    ...fileTabBinding(),
    kind: "run",
    tabId: "run-tab",
    runId,
    displayOrdinal: 1,
    pinned: false,
    execution: runExecution({ runId }),
    route: { root: "run", view: "results", part: "rows" },
    producer: null,
    ...overrides,
  };
}
