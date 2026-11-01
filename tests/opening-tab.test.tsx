import { describe, expect, spyOn, test } from "bun:test";
import { renderToStaticMarkup } from "react-dom/server";
import { I18nProvider } from "../src/i18n";
import {
  FormatFrontendProvider,
  createFixedFormatCapabilityStore,
} from "../src/formats/frontend";
import { mockOverview } from "./documentFixtures";
import { buttonsNamed } from "./markupQueries";
import { overviewMetricCaptions } from "./overviewMetricQueries";
import { completeFormatFrontends, driveWorkspaceSources } from "./workspaceFixtures";
import { OpenAttemptProgress } from "../src/components/workbench/OpenAttemptProgress";
import { OpenPluginProgress } from "../src/components/workbench/OpenPluginProgress";
import { WorkbenchPaneProjectionProvider, WorkbenchProjectionProvider } from "../src/components/workbench/WorkbenchProjectionContext";
import { noopWorkspaceActions } from "./sessionFixtures";
import { averageOpenDownloadSpeed } from "../src/workbench/openAttemptPresentation";
import { createInspectorWorkspaceState, inspectorWorkspaceReducer as reduce } from "../src/workbench/workspaceReducer";
import { projectPaneState, sessionTabReferenceCount } from "../src/workbench/workspaceSelectors";
import { phaseUnitsAreMeaningful } from "../src/workbench/workspaceState";
import { inspectorApi } from "../src/api";
import { FormatJobFailure } from "../src/api/formatOperation";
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
function start(state: InspectorWorkspaceState, openTarget = target, openRequestId = "read-1") {
  return reduce(state, {
    type: "workspace/open-started", openRequestId, target: openTarget,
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
    providerPaths: 1, opaqueHandles: 0,
    inFlightBlockingTasks: 0, openSubjects: 1, outstandingReservations: 0,
  },
};
function progress(state: InspectorWorkspaceState, over: Partial<OpenAttemptSnapshot> = {}) {
  return reduce(state, {
    type: "workspace/open-progress", openRequestId: "read-1",
    snapshot: { ...snapshot, ...over },
  });
}
function markup(tab: OpeningTabBinding, Page: typeof OpenAttemptProgress = OpenAttemptProgress) {
  return renderToStaticMarkup(
    <I18nProvider>
      <FormatFrontendProvider store={createFixedFormatCapabilityStore(completeFormatFrontends)}>
        <WorkbenchProjectionProvider
          panes={[{ id: "pane-1", tabs: [tab], activeTabId: tab.tabId, activeSession: null, activeGeneration: null }]}
          activePaneId="pane-1"
          rootSelectionInFlight={false}
          runningSessionIds={[]}
          scrollMemory={{ read: () => 0, write() {} }}
          actions={noopWorkspaceActions()}
        >
          <WorkbenchPaneProjectionProvider paneId="pane-1">
            <Page tab={tab} onCancel={() => {}} onClose={() => {}} onRetry={() => {}} />
          </WorkbenchPaneProjectionProvider>
        </WorkbenchProjectionProvider>
      </FormatFrontendProvider>
    </I18nProvider>,
  );
}
function binding(state: InspectorWorkspaceState): OpeningTabBinding {
  const tab = projectPaneState(state, state.activePaneId)?.tabs.find(tab => tab.kind === "opening");
  if (tab?.kind !== "opening") throw new Error("Missing opening Tab");
  return tab;
}

test("a selected producer's Open keeps the one Opening page, its readings and Cancel", () => {
  const state = progress(start(createInspectorWorkspaceState()));
  const tab = binding(state);
  const withProducer: OpeningTabBinding = { ...tab, attempt: {
    ...tab.attempt!, snapshot: { ...tab.attempt!.snapshot!,
      plugin: { pluginId: "parquet", workerGroupId: "prisena.plugin.parquet.v1" } },
  } };
  const html = markup(withProducer, OpenPluginProgress);
  // No plugin draws its own Opening page: the readings are the Workbench's.
  expect(html).toContain('aria-label="Source loading status"');
  expect(html).toContain("24 / 60");
  expect(buttonsNamed(html, "Cancel Open")).toHaveLength(1);
  expect(html).not.toContain('role="progressbar"');
  // A producer whose compiled frontend disagrees with the Open fails loudly.
  const mismatched: OpeningTabBinding = { ...withProducer, attempt: { ...withProducer.attempt!,
    snapshot: { ...withProducer.attempt!.snapshot!, plugin: { pluginId: "csv", workerGroupId: "prisena.plugin.parquet.v1" } } } };
  expect(() => markup(mismatched, OpenPluginProgress)).toThrow("does not match its compiled frontend");
});

describe("the Open Copy Tab (ADR-0242 item 9)", () => {
  const copyTarget: OpeningTarget = { ...target, sourcePath: null, replay: null, copyServer: "sftp.example.test:22" };

  test("shows formatted transfer bytes, holds cancellation and then says Opening copy", () => {
    let state = progress(start(createInspectorWorkspaceState(), copyTarget), {
      progress: null, sourceCopyProgress: { state: "copyingSource", completed: "1024", total: "4096" },
    });
    let html = markup(binding(state));
    expect(html).toContain("Copying from sftp.example.test:22… 1.00 KiB of 4.00 KiB");
    expect(html).toContain('role="status"');
    expect(html).not.toContain("24 / 60");
    expect(html).not.toContain(">Row groups<");
    expect(html).not.toContain("Average download");
    expect(binding(state).heldPhaseUnits).toBeNull();
    expect(binding(state).cancellable).toBe(true);
    expect(buttonsNamed(html, "Cancel Open")).toHaveLength(1);
    const completedCopy = progress(state, { progress: null, sourceCopyProgress: { state: "copyingSource", completed: "4096", total: "4096" } });
    expect(markup(binding(completedCopy))).toContain("Opening copy…");
    const workerOpen = markup(binding(progress(completedCopy, { sourceCopyProgress: { state: "running", completed: "4096", total: "4096" } })));
    expect(workerOpen).toContain("Opening copy…");
    expect(workerOpen).toContain("4.00 KiB");
    expect(workerOpen).not.toContain("24 / 60");
    state = reduce(state, { type: "workspace/open-cancel-requested", openRequestId: "read-1" });
    state = reduce(state, { type: "workspace/open-cancel-result", openRequestId: "read-1", accepted: true });
    html = markup(binding(state));
    expect(html).toContain("Canceling");
    expect(html).not.toContain("Copying from");
    expect(state.tabs[pendingId]).toBeDefined();
    state = reduce(state, { type: "workspace/open-cancelled", openRequestId: "read-1" });
    expect(state.tabs[pendingId]).toBeUndefined();
  });

  test("unknown counters stay unknown, and an absent server hint invents no path", () => {
    const state = progress(start(createInspectorWorkspaceState(), { ...copyTarget, copyServer: "" }), {
      progress: null, sourceCopyProgress: { state: "copyingSource" },
    });
    const html = markup(binding(state));
    expect(html).toContain("Copying from the server… — of —");
    expect(html).not.toContain("0 B");
    expect(html).not.toContain("/private/");
  });

  test("Opening copy retains its last byte reading when later snapshots omit copy counters", () => {
    const copied = progress(start(createInspectorWorkspaceState(), copyTarget), {
      progress: null, sourceCopyProgress: { state: "copyingSource", completed: "4096", total: "4096" },
    });
    for (const sourceCopyProgress of [undefined, { state: "running" as const }]) {
      const opening = progress(copied, { sourceCopyProgress });
      const tab = binding(opening);
      const html = markup(tab);
      expect(html).toContain("Opening copy…");
      expect(html).not.toContain("Copying from");
      expect(html).toContain("4.00 KiB");
      expect(tab.attempt?.snapshot?.sourceCopyProgress).toMatchObject({ completed: "4096", total: "4096" });
    }
    const pending = markup(binding(start(createInspectorWorkspaceState(), copyTarget)));
    expect(pending).toContain("—");
  });

  test("Opening copy can use the last reported total when no completed count was supplied", () => {
    const copied = progress(start(createInspectorWorkspaceState(), copyTarget), {
      progress: null, sourceCopyProgress: { state: "copyingSource", total: "4096" },
    });
    const html = markup(binding(progress(copied, { sourceCopyProgress: { state: "running" } })));
    expect(html).toContain("Opening copy…");
    expect(html).toContain("4.00 KiB");
  });

  test("the source action forwards consent and displays a typed Job refusal in the failed Tab", async () => {
    const open = spyOn(inspectorApi, "activateBrowserSelection").mockRejectedValue(new FormatJobFailure("copy-job", "failed", "sourceChangedDuringCapture"));
    try {
      const { actions, state } = driveWorkspaceSources(createInspectorWorkspaceState());
      const selection = { kind: "currentNameBinding", view: { lease: "lease", epoch: 1 }, displayId: "file" } as const;
      await actions.activateBrowserSelection(selection, { copy: { limitBytes: 4096 }, copyServer: "sftp.example.test:22", sourceName: "orders.parquet", targetKind: "parquetFile" });
      expect(open.mock.calls[0]?.[0]).toEqual(selection);
      expect(open.mock.calls[0]?.[2]).toEqual({ limitBytes: 4096 });
      const tab = binding(state());
      expect(tab.target.copyServer).toBe("sftp.example.test:22");
      expect(tab.failure).toBe("The server file changed during copying. Refresh the folder and try Open Copy again.");
      expect(tab.failure).not.toContain("sourceChangedDuringCapture");
    } finally { open.mockRestore(); }
  });
});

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
    expect(markup(binding(state))).not.toContain('aria-busy="true"');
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
  test("every Open metric has a caption before, during, and while waiting for a read", () => {
    const started = start(createInspectorWorkspaceState());
    expect(overviewMetricCaptions(markup(binding(started)))).toEqual([
      "Includes reads still in flight",
      "Items in the current phase",
      "Since this source open began",
    ]);
    expect(overviewMetricCaptions(markup(binding(progress(started))))).toEqual([
      "Includes reads still in flight",
      "Structure captured from this file",
      "Of this open’s 60 s deadline",
    ]);
    const remote = start(createInspectorWorkspaceState(), { ...target, remote: true });
    expect(overviewMetricCaptions(markup(binding(remote)))).toEqual([
      "Bytes received during this open",
      "Received wire bytes over elapsed read time",
      "Items in the current phase",
      "Since this source open began",
    ]);
    expect(overviewMetricCaptions(markup(binding(progress(started, {
      status: "queued", progress: null, queuePosition: 2, waitingMillis: 4_000, waitReason: "readers",
    }))))).toEqual([
      "Among eligible waiting sources",
      "Read time starts when loading begins",
    ]);
  });

  test("local metadata allowance is not memory, completed bytes, or download speed", () => {
    const html = markup(binding(progress(start(createInspectorWorkspaceState()))));
    expect(html).toContain("Metadata requested");
    expect(html).toContain("8.00 KiB");
    expect(html).toContain("Includes reads still in flight");
    expect(html).toContain("24 / 60");
    // The units are the producer's own count, named by the unit its plugin
    // declares for its Open rather than by a word the Workbench holds.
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
    const noBudget = binding(start(createInspectorWorkspaceState()));
    expect(markup(noBudget)).not.toContain("deadline");
    // The deadline arrives in the snapshot rather than from mutable settings,
    // and its branch was reachable only through a reducer unit test before.
    expect(html).toContain("60 s");
    const undated = markup(binding(progress(
      start(createInspectorWorkspaceState()), { deadlineMillis: undefined },
    )));
    expect(undated).toContain("Elapsed");
    expect(undated).not.toContain("60 s");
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
    expect(binding(state).heldPhaseUnits)
      .toEqual({ completedUnits: 24, totalUnits: 60, metadataCapture: true });
    const captured = binding(state).heldPhaseUnits;
    expect(markup(binding(state))).toContain("24 / 60");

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

  test("a local capture's count reads in the unit its plugin declares, and keeps it once held", () => {
    // Parquet declares that its metadata capture counts Row Groups.
    let state = progress(start(createInspectorWorkspaceState()));
    let html = markup(binding(state));
    expect(html).toContain(">Row groups<");
    expect(html).toContain("Structure captured from this file");
    expect(html).not.toContain(">Processed<");
    // A later phase's `1 / 1` is not held, so the Row Groups reading stays.
    const running = snapshot.progress!;
    state = progress(state, { progress: { ...running, phase: "admission", completedUnits: 1, totalUnits: 1 } });
    html = markup(binding(state));
    expect(html).toContain(">Row groups<");
    expect(html).toContain("24 / 60");
    // Any other phase's meaningful count is the phase's processed items.
    state = progress(state, { progress: { ...running, phase: "capturingChildren", completedUnits: 3, totalUnits: 9 } });
    html = markup(binding(state));
    expect(binding(state).heldPhaseUnits).toEqual({ completedUnits: 3, totalUnits: 9, metadataCapture: false });
    expect(html).toContain(">Processed<");
    expect(html).not.toContain(">Row groups<");
  });

  test("waiting for native selection invents neither a filename nor counters", () => {
    const state = reduce(createInspectorWorkspaceState(), { type: "workspace/open-started", openRequestId: "read-1" });
    const html = markup(binding(state));
    expect(html).toContain("Waiting for source access");
    expect(html).toContain("—");
    expect(html).not.toContain("0 B");
    expect(html).not.toContain("0 ms");
  });

  test("a failed Open offers Retry only when its origin can be replayed", () => {
    const replayable = reduce(start(createInspectorWorkspaceState()), {
      type: "workspace/open-failed", openRequestId: "read-1", error: "The source changed.",
    });
    expect(buttonsNamed(markup(binding(replayable)), "Retry")).toHaveLength(1);
    const picked = reduce(
      reduce(createInspectorWorkspaceState(), { type: "workspace/open-started", openRequestId: "read-1" }),
      { type: "workspace/open-failed", openRequestId: "read-1", error: "The picker failed." },
    );
    expect(buttonsNamed(markup(binding(picked)), "Retry")).toHaveLength(0);
    // A picker's request is its dialog; a Retry would reopen a different one.
    expect(buttonsNamed(markup(binding(picked)), "Close Tab")).toHaveLength(1);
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
    const started = start(createInspectorWorkspaceState(), remoteTarget);
    // Before any snapshot the band is already the remote one, so the claims
    // cannot change count — or change what the leading claim measures — while
    // the pointer is over the page's one control. Unread values are `—`, the
    // same answer every other unread reading here gives.
    const pending = markup(binding(started));
    expect(pending).toContain("Average download");
    expect(pending).toContain("Received");
    expect(pending).not.toContain("Metadata requested");
    expect((pending.match(/role="listitem"/g) ?? []).length).toBe(4);
    const withRemote = progress(started, { remoteReadProgress: remote });
    const html = markup(binding(withRemote));
    expect((html.match(/role="listitem"/g) ?? []).length).toBe(4);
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

  test("a Retry its own origin declines does not hand the failed Tab to the next Open", async () => {
    // The Retry-to-Open handoff is one ref, armed by `retryFailedOpen` and
    // consumed by the Open it delegates to. A delegate that returns before
    // reaching that consumer left it armed in wall-clock time, and the next
    // Open of any origin took the failed Tab's slot and erased its reason.
    // The reachable case: the same entry already has a live request, so the
    // ordinary activation focuses that one instead of starting a second.
    const bound = reduce(createInspectorWorkspaceState(), {
      type: "workspace-root/added",
      root: { kind: "localDirectory", rootId: "root-1", displayName: "warehouse", displayPath: "/warehouse" },
    });
    const listed = reduce(
      reduce(bound, { type: "workspace-entry/load-started", rootId: "root-1", requestId: "list-1" }),
      { type: "workspace-entry/load-succeeded", rootId: "root-1", requestId: "list-1", page: {
        rootId: "root-1", generation: 1, truncated: false,
        items: [{ entryId: "entry-1", structuralKind: "file", name: "orders.parquet", relativeDisplayPath: "orders.parquet",
          recognition: { status: "candidate", targetKind: "parquet" } }],
      } },
    );
    const failed = reduce(
      start(listed),
      { type: "workspace/open-failed", openRequestId: "read-1", error: "changed" },
    );
    const alsoPending = start(failed, target, "read-2");
    const { actions, state } = driveWorkspaceSources(alsoPending);

    await actions.retryFailedOpen(pendingId);
    // The activation focused the live request rather than starting another.
    expect(state().panes["pane-1"].activeTabId).toBe("opening-read-2");
    expect(Object.keys(state().openAttempts)).toEqual(["read-2"]);
    expect(state().tabs[pendingId]).toBe(failed.tabs[pendingId]);

    // `openFile` reaches its own `startTrackedOpen` synchronously, so the only
    // thing between this call and the assertion is the handoff under test.
    const rootSelectionInFlight = actions.openFile();
    const stranded = state().tabs[pendingId];
    expect(stranded?.kind === "opening" && stranded.failure).toBe("changed");
    expect(state().panes["pane-1"].tabIds).toHaveLength(3);
    await rootSelectionInFlight.catch(() => {});
  });
});
