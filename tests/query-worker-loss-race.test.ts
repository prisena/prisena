import { expect, spyOn, test } from "bun:test";
import { inspectorApi } from "../src/api";
import { FormatJobFailure } from "../src/api/formatOperation";
import {
  createCompleteFormatFrontendsForTest,
  TEST_WORKER_ENTRY_REFERENCE,
  TEST_WORKER_EPOCH_REFERENCE,
} from "../src/formats/frontend";
import type { QueryFailure } from "../src/types";
import { executeSessionQuery } from "../src/workbench/queryExecution";
import {
  createInspectorWorkspaceState,
  inspectorWorkspaceReducer,
  type InspectorWorkspaceAction,
  WORKER_LOST_FAILURE,
} from "../src/workbench/workspaceReducer";
import { queryFailureFromError } from "../src/workbench/queryFailure";
import { mockOverview } from "./documentFixtures";
import { PARQUET_PROVIDER_ID } from "./pluginRunFixtures";
import { runTabOf } from "./runFixtures";

const SESSION = "worker-loss-session";
const JOB = "worker-loss-job";
const WORKER = {
  workerGroupId: PARQUET_PROVIDER_ID,
  entryReference: TEST_WORKER_ENTRY_REFERENCE,
  epochReference: TEST_WORKER_EPOCH_REFERENCE,
};
const DIAGNOSTIC: NonNullable<QueryFailure["diagnostic"]> = {
  message: "The Worker process stopped during the held Query.",
  stage: "execution",
  truncated: true,
};
const LOST_DIRECTORY: InspectorWorkspaceAction = {
  type: "workers/directory-applied",
  directoryRevision: "2",
  workers: [{ entryReference: WORKER.entryReference, epochReference: null, status: "failed" }],
};

async function workerLoss(order: "jobFirst" | "directoryFirst") {
  const workspaceRef = { current: inspectorWorkspaceReducer(createInspectorWorkspaceState(), {
    type: "session/opened", placement: "current", session: {
      overview: { ...mockOverview, sessionId: SESSION, worker: WORKER },
      openedAt: mockOverview.modifiedAt,
      queryDraft: "/* prisena-test:hold */ SELECT 1",
    },
  }) };
  const dispatch = (action: InspectorWorkspaceAction) => {
    const next = inspectorWorkspaceReducer(workspaceRef.current, action);
    const changed = next !== workspaceRef.current;
    workspaceRef.current = next;
    return changed;
  };
  let rejectJob!: (failure: FormatJobFailure) => void;
  const terminal = new Promise<never>((_resolve, reject) => { rejectJob = reject; });
  const run = spyOn(inspectorApi, "runQuery").mockImplementation(async (_sessionId, _input, observer) => {
    observer?.onAccepted?.(JOB);
    observer?.onProgress({ state: "running", phase: "hold", completed: "0", total: null });
    return terminal;
  });
  try {
    const execution = executeSessionQuery(workspaceRef, dispatch, SESSION, SESSION,
      "/* prisena-test:hold */ SELECT 1", createCompleteFormatFrontendsForTest());
    expect(runTabOf(workspaceRef.current, JOB)?.execution.state).toBe("running");
    if (order === "directoryFirst") dispatch(LOST_DIRECTORY);
    rejectJob(new FormatJobFailure(JOB, "failed", "workerEpochFailed", "worker-epoch", DIAGNOSTIC));
    expect(await execution).toBe("failed");
    if (order === "jobFirst") dispatch(LOST_DIRECTORY);
    return workspaceRef.current;
  } finally {
    run.mockRestore();
  }
}

test("a Job terminal epoch failure is workerLost and retains native details before the directory arrives", async () => {
  const state = await workerLoss("jobFirst");
  expect(state.sessions[SESSION]?.presentation.state).toBe("lost");
  expect(runTabOf(state, JOB)?.execution).toMatchObject({
    state: "failed",
    failure: {
      message: "The Worker Job failed: workerEpochFailed (worker-epoch)",
      code: "workerLost",
      subject: "worker-epoch",
      diagnostic: DIAGNOSTIC,
      detailOmitted: false,
    },
  });
  expect(state.sessions[SESSION]?.currentRun).toMatchObject({ runId: JOB, state: "failed" });
  expect(state.runningSessionIds).toEqual([]);
});

test("directory-first Worker loss keeps its canonical terminal snapshot and ignores the late Job failure", async () => {
  const state = await workerLoss("directoryFirst");
  expect(state.sessions[SESSION]?.presentation.state).toBe("lost");
  expect(runTabOf(state, JOB)?.execution.state).toBe("failed");
  expect(runTabOf(state, JOB)?.execution.failure).toBe(WORKER_LOST_FAILURE);
  expect(state.sessions[SESSION]?.currentRun).toMatchObject({ runId: JOB, state: "failed" });
  expect(state.runningSessionIds).toEqual([]);
});

test("epoch failure classification preserves omitted-detail metadata and does not parse other failures", () => {
  const omitted = new FormatJobFailure(JOB, "failed", "workerEpochFailed", "worker-epoch", undefined, true);
  expect(queryFailureFromError(omitted)).toEqual({
    message: omitted.summary, code: "workerLost", subject: "worker-epoch", diagnostic: undefined, detailOmitted: true,
  });
  for (const code of ["queryPlanningFailed", "workerFailure", "workerLost", "futureWorkerCode"]) {
    const failure = new FormatJobFailure(JOB, "failed", code, "sql", DIAGNOSTIC);
    expect(queryFailureFromError(failure)).toEqual({
      message: failure.summary, code, subject: "sql", diagnostic: DIAGNOSTIC, detailOmitted: false,
    });
  }
  const message = "The Worker Job failed: workerEpochFailed (worker-epoch)";
  expect(queryFailureFromError(new Error(message))).toEqual({
    message, code: null, subject: null, detailOmitted: false,
  });
});
