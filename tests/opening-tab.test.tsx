import { describe, expect, test } from "bun:test";
import { renderToStaticMarkup } from "react-dom/server";
import { I18nProvider } from "../src/i18n";
import {
  FormatFrontendProvider,
  createCompleteFormatFrontendsForTest,
  createFixedFormatCapabilityStore,
} from "../src/formats/frontend";

const completeFormatFrontends = createCompleteFormatFrontendsForTest();
import { mockOverview, makeMockPaimonResourceVector } from "../src/mockData";
import { OpenAttemptProgress } from "../src/components/workbench/OpenAttemptProgress";
import { OpenPluginProgress } from "../src/components/workbench/OpenPluginProgress";
import { ParquetPreviewLoadingStatus } from "../src/components/parquet/ParquetPreviewLoadingStatus";
import { averageOpenDownloadSpeed } from "../src/workbench/openAttemptPresentation";
import { useWorkspaceSources } from "../src/workbench/useWorkspaceSources";
import { reduceWorkspaceAction, type WorkspaceDispatch } from "../src/workbench/useWorkspaceReducer";
import { createInspectorWorkspaceState, inspectorWorkspaceReducer as reduce } from "../src/workbench/workspaceReducer";
import { projectPaneState, sessionTabReferenceCount } from "../src/workbench/workspaceSelectors";
import { phaseUnitsAreMeaningful } from "../src/workbench/workspaceState";
import type { InspectorWorkspaceState } from "../src/workbench/workspaceState";
import type {
  OpenAttemptSnapshot,
  OpeningTabBinding,
  OpeningTarget,
  RemoteReadProgress,
} from "../src/types";

function opened(state: InspectorWorkspaceState, id: string) {
  return reduce(state, { type: "session/opened", openRequestId: state.openAttempts["read-1"] ? "read-1" : undefined, placement: "current", session: {
    overview: { ...mockOverview, sessionId: id }, openedAt: mockOverview.modifiedAt,
  } });
}
const target: OpeningTarget = {
  sourceName: "orders.parquet",
  sourcePath: "warehouse/orders.parquet",
  targetKind: "parquetFile",
  remote: false,
  replay: {
    kind: "workspaceEntry", rootId: "root-1", entryId: "entry-1",
    mode: "focusOrOpen", openToSide: false,
  },
};
function start(state: InspectorWorkspaceState) {
  return reduce(state, {
    type: "workspace/open-started", openRequestId: "read-1", target,
  });
}
const pendingId = "opening-read-1";
const snapshot: OpenAttemptSnapshot = {
  openRequestId: "read-1", status: "running", deadlineMillis: 60_000,
  progress: {
    phase: "capturingMetadata", completedUnits: 24, totalUnits: 60,
    cancelRequested: false, deadlineExceeded: false, sealed: false, elapsedMillis: 2000,
    metadataSourceReadBytes: 8192, retainedBytes: 9000000, reservedRetainedBytes: 0,
    workingBytes: 5000000, accountedHighWaterBytes: 15000000, witnessedSubjects: 1,
    providerPaths: 1, opaqueHandles: 0, paimonRetained: makeMockPaimonResourceVector(),
    paimonReserved: makeMockPaimonResourceVector(), paimonPhysicalWorkingBytes: 0,
    inFlightBlockingTasks: 0, openSubjects: 1, outstandingReservations: 0,
  },
};
function progress(state: InspectorWorkspaceState, over: Partial<OpenAttemptSnapshot> = {}) {
  return reduce(state, {
    type: "workspace/open-progress", openRequestId: "read-1",
    snapshot: { ...snapshot, ...over },
  });
}
function markup(tab: OpeningTabBinding) {
  return renderToStaticMarkup(
    <I18nProvider>
      <OpenAttemptProgress tab={tab} onCancel={() => {}} onClose={() => {}} onRetry={() => {}} />
    </I18nProvider>,
  );
}
function binding(state: InspectorWorkspaceState): OpeningTabBinding {
  const tab = projectPaneState(state, state.activePaneId)?.tabs.find(tab => tab.kind === "opening");
  if (tab?.kind !== "opening") throw new Error("Missing opening Tab");
  return tab;
}

test("a selected Parquet Open mounts its own loading content while the host keeps Cancel", () => {
  const state = progress(start(createInspectorWorkspaceState()));
  const tab = binding(state);
  const withProducer: OpeningTabBinding = { ...tab, attempt: {
    ...tab.attempt!, snapshot: { ...tab.attempt!.snapshot!,
      plugin: { pluginId: "parquet", workerGroupId: "prisena.plugin.parquet.v1" } },
  } };
  const html = renderToStaticMarkup(<I18nProvider>
    <FormatFrontendProvider store={createFixedFormatCapabilityStore(completeFormatFrontends)}>
      <OpenPluginProgress tab={withProducer} onCancel={() => {}} onClose={() => {}} onRetry={() => {}} />
    </FormatFrontendProvider>
  </I18nProvider>);
  expect(html).toContain("parquet-open-loading");
  expect(html).toContain("Reading this source’s structure");
  expect(html).toContain("Cancel Open");
  expect(html).not.toContain('role="progressbar"');
  const preview = renderToStaticMarkup(<I18nProvider>
    <ParquetPreviewLoadingStatus scope={{ kind: "rowGroup", rowGroup: 2 }} />
  </I18nProvider>);
  expect(preview).toContain('data-preview-scope="rowGroup"');
  expect(preview).toContain('role="status"');
  expect(preview).not.toContain('role="progressbar"');
});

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
function driveSources(initial: InspectorWorkspaceState) {
  const workspaceRef = { current: initial };
  const dispatch: WorkspaceDispatch = (action) => {
    const result = reduceWorkspaceAction(workspaceRef.current, action);
    if (!result.accepted) return false;
    workspaceRef.current = result.state;
    return true;
  };
  const captured: { actions: ReturnType<typeof useWorkspaceSources> | null } = { actions: null };
  function Probe() {
    captured.actions = useWorkspaceSources({
      workspaceRef,
      dispatch,
      initializeSession: async () => {},
    });
    return null;
  }
  renderToStaticMarkup(
    <I18nProvider>
      <FormatFrontendProvider store={createFixedFormatCapabilityStore(completeFormatFrontends)}>
        <Probe />
      </FormatFrontendProvider>
    </I18nProvider>,
  );
  const actions = captured.actions;
  if (!actions) throw new Error("the probe never ran the hook");
  return { actions, state: () => workspaceRef.current };
}

describe("source Open Tab ownership", () => {
  test("creates a named Tab before a Session exists, then replaces its exact slot", () => {
    const state = start(opened(createInspectorWorkspaceState(), "existing"));
    expect(state.panes["pane-1"].tabIds).toEqual(["existing", pendingId]);
    expect(state.panes["pane-1"].activeTabId).toBe(pendingId);
    expect(Object.keys(state.sessions)).toEqual(["existing"]);
    expect(projectPaneState(state, "pane-1")?.activeSession).toBeNull();
    expect(sessionTabReferenceCount(state, "existing")).toBe(1);
    const finished = opened(state, "new-session");
    expect(finished.panes["pane-1"].tabIds).toEqual(["existing", "new-session"]);
    expect(finished.tabs[pendingId]).toBeUndefined();
    expect(finished.openAttempts["read-1"]).toBeUndefined();
  });

  test("a moved Open completes where it was moved without stealing the user's active Pane", () => {
    let state = start(opened(createInspectorWorkspaceState(), "existing"));
    // Moving an Opening Tab is the promise ADR-0116 makes, so the move has to
    // be admitted *while* `opening` is true. The action layer in App.tsx must
    // stay ungated on `opening` for these four transitions or this passes while
    // the drag it models is silently dropped on release.
    expect(Object.keys(state.openAttempts)).toHaveLength(1);
    state = reduce(state, { type: "tab/split", tabId: pendingId, targetPaneId: "pane-1", direction: "right" });
    const destination = state.activePaneId;
    expect(destination).not.toBe("pane-1");
    state = reduce(state, { type: "tab/activate", paneId: "pane-1", tabId: "existing" });
    const finished = opened(state, "new-session");
    expect(finished.activePaneId).toBe("pane-1");
    expect(finished.panes["pane-1"].activeTabId).toBe("existing");
    expect(finished.panes[destination].tabIds).toEqual(["new-session"]);
  });

  test("cancellation waits for drain; removing the placeholder preserves the existing Session", () => {
    let state = progress(start(opened(createInspectorWorkspaceState(), "existing")));
    state = reduce(state, { type: "workspace/open-cancel-requested", openRequestId: "read-1" });
    state = reduce(state, { type: "workspace/open-cancel-result", openRequestId: "read-1", accepted: true });
    expect(state.tabs[pendingId]).toBeDefined();
    expect(reduce(state, { type: "tab/close", tabId: pendingId })).toBe(state);
    expect(markup(binding(state))).toContain("Canceling");
    state = reduce(state, { type: "workspace/open-cancelled", openRequestId: "read-1" });
    expect(state.panes["pane-1"].tabIds).toEqual(["existing"]);
    expect(state.sessions.existing).toBeDefined();
    expect(reduce(state, { type: "workspace/open-progress", openRequestId: "read-1", snapshot })).toBe(state);
  });

  test("an Open can be canceled before its first progress poll", () => {
    // The window this covers is seconds long for a remote Explorer activation,
    // and it is the whole life of an Open in the Browser Mock, which never
    // polls at all — so a snapshot precondition made both cancel affordances
    // permanently dead there.
    const started = start(createInspectorWorkspaceState());
    expect(started.openAttempts["read-1"]?.snapshot).toBeNull();
    expect(binding(started).cancellable).toBe(true);
    const requested = reduce(started, { type: "workspace/open-cancel-requested", openRequestId: "read-1" });
    expect(requested.openAttempts["read-1"]?.cancelRequest).toBe("requesting");
    expect(binding(requested).cancellable).toBe(false);
    expect(binding(requested).closing).toBe(true);
    // A terminal attempt still refuses.
    const terminal = progress(started, { status: "failed" });
    expect(binding(terminal).cancellable).toBe(false);
    expect(reduce(terminal, { type: "workspace/open-cancel-requested", openRequestId: "read-1" }))
      .toBe(terminal);
  });

  test("failed opens retain a closeable source-owned error without a Session", () => {
    let state = reduce(start(createInspectorWorkspaceState()), { type: "workspace/open-failed", openRequestId: "read-1", error: "The source changed." });
    expect(state.rootSelectionInFlight).toBe(false);
    expect(state.error).toBeNull();
    expect(markup(binding(state))).toContain("The source changed.");
    expect(markup(binding(state))).not.toContain("opening-page__activity");
    state = reduce(state, { type: "tab/close", tabId: pendingId });
    expect(Object.keys(state.tabs)).toHaveLength(0);
    expect(Object.keys(state.sessions)).toHaveLength(0);
  });

  test("publishing an already-held Session releases the placeholder instead of stranding it", () => {
    // The one terminal path that minted no Tab of its own. A Tab left here can
    // never be reached again: `tab/close` refuses a running Opening Tab, and
    // the next Open re-points the reducer's placeholder lookup at itself.
    const state = start(opened(createInspectorWorkspaceState(), "existing"));
    const republished = opened(state, "existing");
    expect(republished.rootSelectionInFlight).toBe(false);
    expect(republished.openAttempts["read-1"]).toBeUndefined();
    expect(republished.tabs[pendingId]).toBeUndefined();
    expect(republished.panes["pane-1"].tabIds).toEqual(["existing"]);
    expect(republished.sessions.existing).toBeDefined();
  });

  test("open-to-side creates its destination immediately and cancellation contracts it", () => {
    const initial = opened(createInspectorWorkspaceState(), "existing");
    const state = reduce(initial, { type: "workspace/open-started", openRequestId: "read-1", target,
      placement: { kind: "other-column", originPaneId: "pane-1" },
    });
    expect(Object.keys(state.panes)).toHaveLength(2);
    expect(state.activePaneId).not.toBe("pane-1");
    const canceled = reduce(state, { type: "workspace/open-cancelled", openRequestId: "read-1" });
    expect(canceled.layout).toEqual(initial.layout);
    expect(canceled.activePaneId).toBe("pane-1");
  });
});

describe("source Open readings", () => {
  test("local metadata allowance is not memory, completed bytes, or download speed", () => {
    const html = markup(binding(progress(start(createInspectorWorkspaceState()))));
    expect(html).toContain("Metadata requested");
    expect(html).toContain("8.00 KiB");
    expect(html).toContain("Includes reads still in flight");
    expect(html).toContain("24 / 60");
    expect(html).toContain("Row groups");
    expect(html).not.toContain("Average download");
    expect(html).not.toContain("9,000,000");
  });

  test("elapsed states the deadline it is running under, and only that one", () => {
    const html = markup(binding(progress(start(createInspectorWorkspaceState()))));
    // 60 s is the Open budget committed when this attempt started. The setting
    // is `nextOpen`, so a later edit must not restate this attempt's bound.
    expect(html).toContain("Of this open’s 60 s deadline");
    expect(html).toContain("2.0 s");
    // Not the shared hundredths formatter: this reading repaints at 4 Hz.
    expect(html).not.toContain("2.00 s");
    const noBudget = binding(reduce(createInspectorWorkspaceState(), {
      type: "workspace/open-started", openRequestId: "read-1", target,
    }));
    expect(markup(noBudget)).not.toContain("deadline");
  });

  test("a phase whose count is trivially satisfied is not a reading", () => {
    // Native checkpoints `1 / 1` for validation, admission and publishing, so
    // rendering every checkpoint spends a third of the band on "1 / 1" for the
    // last three phases of every Open — and a reader who just watched
    // `60 / 60` reads the change as a counter running backwards. The page
    // holds the last meaningful reading; this is the predicate it holds on.
    expect(phaseUnitsAreMeaningful(24, 60)).toBe(true);
    expect(phaseUnitsAreMeaningful(60, 60)).toBe(true);
    expect(phaseUnitsAreMeaningful(1, 1)).toBe(false);
    expect(phaseUnitsAreMeaningful(0, 1)).toBe(false);
    // An open-ended count says something as soon as it has counted anything.
    expect(phaseUnitsAreMeaningful(3, undefined)).toBe(true);
    expect(phaseUnitsAreMeaningful(0, undefined)).toBe(false);
  });

  test("the held reading outlives the page that draws it", () => {
    // The memory used to be a `useRef` inside the page, and the page mounts
    // only while its Tab is its Pane's active Tab — so the Tab switch and the
    // cross-Pane move that ADR-0116 stopped refusing both dropped it and
    // brought back the `1 / 1` the rule bans. It is now folded into the
    // request's own Tab record on the way in. Every `markup()` call here is a
    // fresh mount, which is exactly the case the ref could not survive.
    const running = snapshot.progress;
    if (!running) throw new Error("this fixture carries a live reading");
    let state = progress(start(createInspectorWorkspaceState()));
    // A local standalone Parquet capture's metadata phase counts Row Groups,
    // and the band names them, so which reading it was is held with it.
    expect(binding(state).heldPhaseUnits)
      .toEqual({ completedUnits: 24, totalUnits: 60, rowGroups: true });
    const captured = binding(state).heldPhaseUnits;
    expect(markup(binding(state))).toContain("Row groups");

    for (const phase of ["finalValidation", "admission", "publishing"] as const) {
      state = progress(state, {
        progress: { ...running, phase, completedUnits: 1, totalUnits: 1 },
      });
      expect(binding(state).heldPhaseUnits).toBe(captured);
      const html = markup(binding(state));
      expect(html).toContain("24 / 60");
      expect(html).not.toContain("1 / 1");
    }

    // A poll that repeats a reading keeps the same object, so saying nothing
    // new cannot invalidate this Pane's memoised binding.
    expect(binding(progress(state)).heldPhaseUnits).toBe(captured);
  });

  test("waiting for native selection invents neither a filename nor counters", () => {
    const state = reduce(createInspectorWorkspaceState(), { type: "workspace/open-started", openRequestId: "read-1" });
    const html = markup(binding(state));
    expect(html).toContain("Waiting for source access");
    expect(html).toContain("—");
    expect(html).not.toContain("0 B");
    expect(html).not.toContain("0 ms");
  });

  test("a table member says what it is rather than waiting on a picker that is not open", () => {
    const state = reduce(createInspectorWorkspaceState(), {
      type: "workspace/open-started", openRequestId: "read-1",
      target: {
        sourceName: null, sourcePath: null, targetKind: null, remote: false,
        replay: { kind: "tableMember", sessionId: "session-a", fileReference: "ref-1" },
      },
    });
    const html = markup(binding(state));
    expect(html).toContain("Table data file");
    expect(html).not.toContain("Waiting for source access");
    expect(html).toContain("Preparing to read");
  });

  test("a failed Open offers Retry only when its origin can be replayed", () => {
    const replayable = reduce(start(createInspectorWorkspaceState()), {
      type: "workspace/open-failed", openRequestId: "read-1", error: "The source changed.",
    });
    expect(markup(binding(replayable))).toContain('data-account-action="retry"');
    const picked = reduce(
      reduce(createInspectorWorkspaceState(), { type: "workspace/open-started", openRequestId: "read-1" }),
      { type: "workspace/open-failed", openRequestId: "read-1", error: "The picker failed." },
    );
    expect(markup(binding(picked))).not.toContain('data-account-action="retry"');
    // A picker's request is its dialog; a Retry would reopen a different one.
    expect(markup(binding(picked))).toContain("Close Tab");
  });

  test("the remote reading set follows the request, not the snapshot that reports it", () => {
    const remoteTarget: OpeningTarget = { ...target, remote: true };
    const remote: RemoteReadProgress = {
      policyVersion: 1, operation: "openTable" as RemoteReadProgress["operation"],
      logicalRequests: { completed: 37 }, httpAttempts: { completed: 39 },
      admittedSourceBytes: { completed: 4_200_000 },
      wireBodyBytes: { completed: 3_812_904 },
      objectsObserved: { completed: 18 }, listPages: { completed: 3 },
      listItems: { completed: 96 }, retries: 1, cacheHitRequests: 12,
      cacheHitBytes: 480_000, elapsedMillis: 6120, deadlineMillis: 60000,
    };
    const started = reduce(createInspectorWorkspaceState(), {
      type: "workspace/open-started", openRequestId: "read-1", target: remoteTarget,
    });
    // Before any snapshot the band is already the remote one, so the claims
    // cannot change count — or change what the leading claim measures — while
    // the pointer is over the page's one control. Unread values are `—`, the
    // same answer every other unread reading here gives.
    const pending = markup(binding(started));
    expect(pending).toContain("is-remote");
    expect(pending).toContain("Average download");
    expect(pending).toContain("Received");
    expect(pending).not.toContain("Metadata requested");
    expect((pending.match(/class="kpi /g) ?? []).length).toBe(4);
    const withRemote = progress(started, { remoteReadProgress: remote });
    const html = markup(binding(withRemote));
    expect((html.match(/class="kpi /g) ?? []).length).toBe(4);
    expect(html).toContain("3.64 MiB");
    expect(html).toContain("608 KiB/s");
  });

  test("download speed uses delivered bytes and their own elapsed time only", () => {
    const remote = { wireBodyBytes: { completed: 4096, limit: 1000000 }, elapsedMillis: 2000 } as RemoteReadProgress;
    expect(averageOpenDownloadSpeed(remote)).toBe(2048);
    expect(averageOpenDownloadSpeed({ ...remote, elapsedMillis: 0 })).toBeNull();
    expect(averageOpenDownloadSpeed({ ...remote, elapsedMillis: 249 })).toBeNull();
    expect(averageOpenDownloadSpeed(undefined)).toBeNull();
  });

  test("a queued Open shows its place and its reason, and no reading it has not taken", () => {
    // ADR-0117's whole visual addition is this band, and neither of its two
    // reasons had ever been rendered in a gate: the Browser Mock could not emit
    // `waitReason: "query"`, and no test rendered the queued page at all.
    const queued = (waitReason: "readers" | "query") => markup(binding(progress(
      start(createInspectorWorkspaceState()),
      {
        status: "queued", progress: null, deadlineMillis: undefined,
        queuePosition: 2, waitingMillis: 4_000, waitReason,
      },
    )));

    const readers = queued("readers");
    expect(readers).toContain("Queue position");
    expect(readers).toContain("Waiting to open");
    expect(readers).toContain("Waiting for a reader. Two sources load at once across all Windows.");
    // Queue time is not capture time: no readings, no speed, no deadline.
    expect(readers).not.toContain("Metadata requested");
    expect(readers).not.toContain("Average download");
    expect(readers).not.toContain("of 2:00");
    expect(readers).toContain("4.0 s");

    expect(queued("query")).toContain("Waiting for this Window’s query to finish.");
  });

  test("elapsed is stated against the deadline native froze for this attempt", () => {
    // The deadline arrives in the snapshot rather than from mutable settings,
    // and its branch was reachable only through a reducer unit test before.
    expect(markup(binding(progress(start(createInspectorWorkspaceState()))))).toContain("60 s");
    const undated = markup(binding(progress(
      start(createInspectorWorkspaceState()), { deadlineMillis: undefined },
    )));
    expect(undated).toContain("Elapsed");
    expect(undated).not.toContain("60 s");
  });

  test("a Retry its own origin declines does not hand the failed Tab to the next Open", async () => {
    // The Retry-to-Open handoff is one ref, armed by `retryFailedOpen` and
    // consumed by the Open it delegates to. A delegate that returns before
    // reaching that consumer left it armed in wall-clock time, and the next
    // Open of any origin took the failed Tab's slot and erased its reason.
    // The reachable case: the same entry already has a live request, so the
    // ordinary activation focuses that one instead of starting a second.
    const failed = reduce(
      reduce(createInspectorWorkspaceState(), {
        type: "workspace/open-started", openRequestId: "read-1", target,
      }),
      { type: "workspace/open-failed", openRequestId: "read-1", error: "changed" },
    );
    const alsoPending = reduce(failed, {
      type: "workspace/open-started", openRequestId: "read-2", target,
    });
    const { actions, state } = driveSources(alsoPending);

    await actions.retryFailedOpen(pendingId);
    // The activation focused the live request rather than starting another.
    expect(state().panes["pane-1"].activeTabId).toBe("opening-read-2");
    expect(Object.keys(state().openAttempts)).toEqual(["read-2"]);

    // `openFile` reaches its own `startTrackedOpen` synchronously, so the only
    // thing between this call and the assertion is the handoff under test.
    const rootSelectionInFlight = actions.openFile();
    const stranded = state().tabs[pendingId];
    expect(stranded?.kind === "opening" && stranded.failure).toBe("changed");
    expect(state().panes["pane-1"].tabIds).toHaveLength(3);
    await rootSelectionInFlight.catch(() => {});
  });
});
