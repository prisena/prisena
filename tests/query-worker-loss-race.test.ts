import { expect, spyOn, test } from "bun:test";
import { inspectorApi } from "../src/api";
import { FormatJobFailure } from "../src/api/formatOperation";
import {
  createCompleteFormatFrontendsForTest,
  TEST_WORKER_ENTRY_REFERENCE,
  TEST_WORKER_EPOCH_REFERENCE,
} from "../src/formats/frontend";
import { QueryFailedWithEvidence, QueryReleasedError } from "../src/api/queryOperation";
import type { WorkbenchFailure, RunEvidence } from "../src/types";
import { executeSessionQuery } from "../src/workbench/queryExecution";
import {
  createInspectorWorkspaceState,
  inspectorWorkspaceReducer,
  type InspectorWorkspaceAction,
  WORKER_LOST_FAILURE,
} from "../src/workbench/workspaceReducer";
import { operationFailureFromError } from "../src/api/operationFailure";
import { mockOverview } from "./documentFixtures";
import { PARQUET_PROVIDER_ID } from "./pluginRunFixtures";
import { acceptRun, runTabOf, submitRun } from "./runFixtures";
import { mockPlanEvidence, runEvidenceFor } from "./planEvidenceFixtures";
import { mockQueryRun } from "./tabularFixtures";
import type { InspectorWorkspaceState } from "../src/workbench/workspaceState";

const SESSION = "worker-loss-session";
const JOB = "worker-loss-job";
const WORKER = {
  workerGroupId: PARQUET_PROVIDER_ID,
  entryReference: TEST_WORKER_ENTRY_REFERENCE,
  epochReference: TEST_WORKER_EPOCH_REFERENCE,
};
const DIAGNOSTIC: NonNullable<WorkbenchFailure["diagnostic"]> = {
  message: "The Worker process stopped during the held Query.",
  stage: "execution",
  truncated: true,
};
const LOST_DIRECTORY: InspectorWorkspaceAction = {
  type: "workers/directory-applied",
  directoryRevision: "2",
  workers: [{ entryReference: WORKER.entryReference, epochReference: null, status: "failed" }],
};

async function workerLoss(order: "jobFirst" | "directoryFirst", memoryEpoch?: string) {
  const directory = memoryEpoch === undefined ? LOST_DIRECTORY : {
    ...LOST_DIRECTORY,
    workers: [{
      entryReference: WORKER.entryReference,
      epochReference: null,
      status: "failed",
      lastMemoryLimit: { epochReference: memoryEpoch, source: "rustRequests" } as const,
    }],
  };
  const loss = memoryEpoch === WORKER.epochReference
    ? new FormatJobFailure(JOB, "failed", "workerMemoryLimit", "rust-requests", undefined, false, false, { worker: WORKER })
    : new FormatJobFailure(JOB, "failed", "workerEpochFailed", "worker-epoch", DIAGNOSTIC);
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
    if (order === "directoryFirst") dispatch(directory);
    rejectJob(loss);
    expect(await execution).toBe("failed");
    if (order === "jobFirst") dispatch(directory);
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
      originalCode: "workerEpochFailed",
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
  expect(runTabOf(state, JOB)?.execution.failure).toMatchObject({ ...WORKER_LOST_FAILURE, jobId: JOB, worker: WORKER });
  expect(state.sessions[SESSION]?.currentRun).toMatchObject({ runId: JOB, state: "failed" });
  expect(state.runningSessionIds).toEqual([]);
});

test("memory retirement keeps the exact failure and Worker Log binding in either event order", async () => {
  for (const order of ["jobFirst", "directoryFirst"] as const) {
    const state = await workerLoss(order, WORKER.epochReference);
    expect(state.sessions[SESSION]?.presentation.state).toBe("lost");
    expect(runTabOf(state, JOB)?.execution).toMatchObject({
      state: "failed",
      failure: { code: "workerMemoryLimit", subject: "rust-requests", jobId: JOB, worker: WORKER },
    });
  }
  const stale = await workerLoss("directoryFirst", "older-epoch");
  expect(runTabOf(stale, JOB)?.execution.failure?.code).toBe("workerLost");
});

test("epoch failure classification preserves omitted-detail metadata and does not parse other failures", () => {
  const omitted = new FormatJobFailure(JOB, "failed", "workerEpochFailed", "worker-epoch", undefined, true);
  expect(operationFailureFromError(omitted)).toMatchObject({ jobId: JOB,
    message: omitted.summary, code: "workerLost", subject: "worker-epoch", diagnostic: undefined, detailOmitted: true,
  });
  for (const code of ["queryPlanningFailed", "workerFailure", "workerLost", "futureWorkerCode"]) {
    const failure = new FormatJobFailure(JOB, "failed", code, "sql", DIAGNOSTIC);
    expect(operationFailureFromError(failure)).toMatchObject({ jobId: JOB,
      message: failure.summary, code, subject: "sql", diagnostic: DIAGNOSTIC, detailOmitted: false,
    });
  }
  const message = "The Worker Job failed: workerEpochFailed (worker-epoch)";
  expect(operationFailureFromError(new Error(message))).toMatchObject({
    message, code: null, subject: null, detailOmitted: false,
  });
});

/**
 * A Worker lost while the Run's claim delivers (ADR-0181 decision 5, #654 Q5,
 * #656 scenario 33): the Run already ended, so the claim settles it as its
 * Worker reported it, with what was delivered, and the reducer leaves it be.
 */
async function lossWhileDelivering(settle: "succeeded" | "failed") {
  const workspaceRef = { current: inspectorWorkspaceReducer(createInspectorWorkspaceState(), {
    type: "session/opened", placement: "current", session: {
      overview: { ...mockOverview, sessionId: SESSION, worker: WORKER },
      openedAt: mockOverview.modifiedAt,
      queryDraft: "SELECT 1",
    },
  }) };
  const seen: InspectorWorkspaceState[] = [];
  const dispatch = (action: InspectorWorkspaceAction) => {
    const next = inspectorWorkspaceReducer(workspaceRef.current, action);
    const changed = next !== workspaceRef.current;
    workspaceRef.current = next;
    return changed;
  };
  // What the claim kept once the Worker stopped under it: the Results, the
  // plan phases that arrived whole, and no metrics.
  const interrupted: RunEvidence = { ...runEvidenceFor({ ...mockPlanEvidence, origin: "native",
    artifacts: mockPlanEvidence.artifacts.slice(0, 3) }, null,
  { outcome: "notKept", reason: "deliveryInterrupted" }), interruption: "workerStopped" };
  const run = spyOn(inspectorApi, "runQuery").mockImplementation(async (_sessionId, _input, observer) => {
    observer?.onAccepted?.(JOB);
    observer?.onProgress({ state: "running", phase: "execute", completed: "1", total: null });
    observer?.onDelivering?.();
    // The directory reports the Worker gone while the segment is fetched.
    dispatch(LOST_DIRECTORY);
    seen.push(workspaceRef.current);
    if (settle === "failed") {
      throw new QueryFailedWithEvidence(new FormatJobFailure(JOB, "failed", "queryExecutionFailed", "sql"), interrupted);
    }
    return { ...mockQueryRun, runId: JOB, providerId: PARQUET_PROVIDER_ID, evidence: interrupted };
  });
  try {
    const outcome = await executeSessionQuery(workspaceRef, dispatch, SESSION, SESSION, "SELECT 1",
      createCompleteFormatFrontendsForTest());
    return { outcome, during: seen[0]!, state: workspaceRef.current, interrupted };
  } finally {
    run.mockRestore();
  }
}

test("a Worker lost after the Results decoded leaves the Run delivering, and its claim installs it", async () => {
  const { outcome, during, state, interrupted } = await lossWhileDelivering("succeeded");
  // While delivering, the lost Session kept its Run running and its Query unfinished.
  expect(during.sessions[SESSION]?.presentation.state).toBe("lost");
  expect(during.sessions[SESSION]?.inFlight).toMatchObject({ runId: JOB, delivering: true });
  expect(runTabOf(during, JOB)?.execution.state).toBe("running");
  expect(outcome).toBe("succeeded");
  const tab = runTabOf(state, JOB);
  expect(tab?.execution).toMatchObject({ state: "succeeded", failure: null });
  expect(tab?.evidence).toBe(interrupted);
  expect(tab?.run?.evidence).toBe(interrupted);
  expect(state.runningSessionIds).toEqual([]);
});

test("a failed Run whose Worker was lost during delivery keeps its own failure and what it left", async () => {
  const { outcome, state, interrupted } = await lossWhileDelivering("failed");
  expect(outcome).toBe("failed");
  const tab = runTabOf(state, JOB);
  expect(tab?.execution.state).toBe("failed");
  expect(tab?.execution.failure?.code).toBe("queryExecutionFailed");
  expect(tab?.evidence).toBe(interrupted);
  expect(tab?.run).toBeNull();
});

test("only the accepted Run of the exact attempt delivers", () => {
  let state = inspectorWorkspaceReducer(createInspectorWorkspaceState(), {
    type: "session/opened", placement: "current", session: {
      overview: { ...mockOverview, sessionId: SESSION, worker: WORKER }, openedAt: mockOverview.modifiedAt,
    },
  });
  state = submitRun(state, SESSION, { attemptId: "attempt-1", sql: "SELECT 1" });
  // A submission is not a Run yet: it has nothing to deliver.
  expect(inspectorWorkspaceReducer(state, { type: "run/delivering", sessionId: SESSION, attemptId: "attempt-1" })).toBe(state);
  state = acceptRun(state, SESSION, { attemptId: "attempt-1", runId: JOB });
  expect(inspectorWorkspaceReducer(state, { type: "run/delivering", sessionId: SESSION, attemptId: "another" })).toBe(state);
  const delivering = inspectorWorkspaceReducer(state, { type: "run/delivering", sessionId: SESSION, attemptId: "attempt-1" });
  expect(delivering.sessions[SESSION]?.inFlight?.delivering).toBe(true);
  expect(inspectorWorkspaceReducer(delivering, { type: "run/delivering", sessionId: SESSION, attemptId: "attempt-1" })).toBe(delivering);
  // The Session still refuses a second Run while the first delivers.
  expect(submitRun(delivering, SESSION, { attemptId: "attempt-2", sql: "SELECT 2" })).toBe(delivering);
});

/** One Session's Query, its runQuery answered by `answer` once accepted and running. */
async function settledBy(answer: (observer: Parameters<typeof inspectorApi.runQuery>[2]) => Promise<never>) {
  const workspaceRef = { current: inspectorWorkspaceReducer(createInspectorWorkspaceState(), {
    type: "session/opened", placement: "current", session: {
      overview: { ...mockOverview, sessionId: SESSION, worker: WORKER },
      openedAt: mockOverview.modifiedAt,
      queryDraft: "SELECT 1",
    },
  }) };
  const dispatch = (action: InspectorWorkspaceAction) => {
    const next = inspectorWorkspaceReducer(workspaceRef.current, action);
    const changed = next !== workspaceRef.current;
    workspaceRef.current = next;
    return changed;
  };
  const run = spyOn(inspectorApi, "runQuery").mockImplementation(async (_sessionId, _input, observer) => {
    observer?.onAccepted?.(JOB);
    observer?.onProgress({ state: "running", phase: "execute", completed: "1", total: null });
    return answer(observer);
  });
  try {
    const outcome = await executeSessionQuery(workspaceRef, dispatch, SESSION, SESSION, "SELECT 1",
      createCompleteFormatFrontendsForTest());
    return { outcome, state: workspaceRef.current, dispatch, workspaceRef };
  } finally {
    run.mockRestore();
  }
}

test("a Run whose Tab closed while its result was claimed ends Succeeded, a record only (#656 scenario 32)", async () => {
  const { outcome, state } = await settledBy(async (observer) => {
    observer?.onDelivering?.();
    throw new QueryReleasedError(JOB, 12);
  });
  expect(outcome).toBe("closed");
  // The Session's last Tab stays open until its Session closes: it shows the
  // Worker's state with nothing published — no rows, no evidence, no cancel.
  const tab = runTabOf(state, JOB);
  expect(tab?.execution).toMatchObject({ state: "succeeded", durationMs: 12, failure: null });
  expect(tab?.run).toBeNull();
  expect(tab?.evidence).toBeNull();
  expect(state.sessions[SESSION]?.currentRun).toMatchObject({ runId: JOB, state: "succeeded" });
  expect(state.sessions[SESSION]?.inFlight).toBeNull();
  expect(state.runningSessionIds).toEqual([]);
});

test("a Results fetch the Host refuses as workerEpochFailed fails the Run as workerLost before the directory says so", async () => {
  const refusal = '{"code":"workerEpochFailed","subject":"worker-epoch"}';
  const { outcome, state, dispatch, workspaceRef } = await settledBy(async () => {
    throw new Error("workerEpochFailed (worker-epoch)", { cause: refusal });
  });
  expect(outcome).toBe("failed");
  expect(runTabOf(state, JOB)?.execution).toMatchObject({
    state: "failed", failure: { code: "workerLost", subject: "worker-epoch" },
  });
  // The directory's later report changes the Session, not the ended Run.
  dispatch(LOST_DIRECTORY);
  expect(workspaceRef.current.sessions[SESSION]?.presentation.state).toBe("lost");
  expect(runTabOf(workspaceRef.current, JOB)?.execution).toBe(runTabOf(state, JOB)?.execution);
});

test("a memory refusal during Results fetch retains the captured epoch for Worker Log", async () => {
  const { outcome, state } = await settledBy(async () => {
    throw new Error("workerMemoryLimit (physical-footprint)", {
      cause: '{"code":"workerMemoryLimit","subject":"physical-footprint"}',
    });
  });
  expect(outcome).toBe("failed");
  expect(runTabOf(state, JOB)?.execution).toMatchObject({
    state: "failed",
    failure: { code: "workerMemoryLimit", subject: "physical-footprint", worker: WORKER },
  });
});

test("only a Host refusal naming the Worker's epoch reads as workerLost", () => {
  expect(operationFailureFromError("workerEpochFailed")).toMatchObject({ code: "workerLost", subject: null });
  expect(operationFailureFromError(new Error("workerEpochFailed (worker-epoch)",
    { cause: '{"code":"workerEpochFailed","subject":"worker-epoch"}' })))
    .toMatchObject({ message: "workerEpochFailed (worker-epoch)", code: "workerLost", subject: "worker-epoch" });
  expect(operationFailureFromError(new Error("permissionDenied (connection-revoked)",
    { cause: '{"code":"permissionDenied","subject":"connection-revoked"}' })))
    .toMatchObject({ code: "permissionDenied", subject: "connection-revoked" });
});
