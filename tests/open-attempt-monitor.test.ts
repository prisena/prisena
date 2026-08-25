import { describe, expect, test } from "bun:test";
import { makeMockPaimonResourceVector } from "../src/mockData";
import type { OpenAttemptSnapshot } from "../src/types";
import {
  OPEN_ATTEMPT_POLL_INTERVAL_MS,
  monitorOpenAttempt,
} from "../src/workbench/openAttemptMonitor";

describe("Open Attempt monitor", () => {
  test("polls at no more than four hertz and stops at a terminal snapshot", async () => {
    const waits: number[] = [];
    const published: OpenAttemptSnapshot[] = [];
    const snapshots = [snapshot("running"), snapshot("succeeded")];

    await monitorOpenAttempt("open-current", {
      isCurrent: () => true,
      wait: async (milliseconds) => { waits.push(milliseconds); },
      read: async () => snapshots.shift() ?? snapshot("succeeded"),
      publish: (next) => { published.push(next); },
    });

    expect(OPEN_ATTEMPT_POLL_INTERVAL_MS).toBe(250);
    expect(waits).toEqual([250, 250]);
    expect(published.map(({ status }) => status)).toEqual([
      "running",
      "succeeded",
    ]);
  });

  test("retries an unavailable snapshot only after another bounded interval", async () => {
    const waits: number[] = [];
    let reads = 0;

    await monitorOpenAttempt("open-picker", {
      isCurrent: () => true,
      wait: async (milliseconds) => { waits.push(milliseconds); },
      read: async () => {
        reads += 1;
        if (reads === 1) throw new Error("attempt not registered yet");
        return snapshot("canceled");
      },
      publish: () => {},
    });

    expect(reads).toBe(2);
    expect(waits).toEqual([250, 250]);
  });

  test("performs no read after the owning task becomes stale", async () => {
    let current = true;
    let reads = 0;

    await monitorOpenAttempt("open-stale", {
      isCurrent: () => current,
      wait: async () => { current = false; },
      read: async () => {
        reads += 1;
        return snapshot("running");
      },
      publish: () => {},
    });

    expect(reads).toBe(0);
  });
});

function snapshot(status: OpenAttemptSnapshot["status"]): OpenAttemptSnapshot {
  return {
    openRequestId: "open-current",
    status,
    progress: {
      phase: status === "canceled" ? "canceling" : "capturingMetadata",
      completedUnits: 2,
      totalUnits: 7,
      cancelRequested: status === "canceled",
      deadlineExceeded: false,
      sealed: status === "succeeded",
      elapsedMillis: 250,
      retainedBytes: 1024,
      reservedRetainedBytes: 2048,
      workingBytes: 512,
      accountedHighWaterBytes: 4096,
      metadataSourceReadBytes: 768,
      witnessedSubjects: 1,
      providerPaths: 1,
      opaqueHandles: 0,
      paimonRetained: makeMockPaimonResourceVector(),
      paimonReserved: makeMockPaimonResourceVector(),
      paimonPhysicalWorkingBytes: 0,
      inFlightBlockingTasks: 1,
      openSubjects: 1,
      outstandingReservations: 1,
    },
  };
}
