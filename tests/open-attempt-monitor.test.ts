import { describe, expect, test } from "bun:test";
import type { OpenAttemptSnapshot } from "../src/types";
import {
  OPEN_ATTEMPT_POLL_INTERVAL_MS,
  monitorOpenRequests,
} from "../src/workbench/openAttemptMonitor";

describe("Open request monitor", () => {
  test("retries a failed batch read only after another bounded interval, detaching nothing", async () => {
    const waits: number[] = [];
    const published: string[] = [];
    let reads = 0;
    let current = true;

    await monitorOpenRequests({
      isCurrent: () => current,
      ids: () => ["open-a"],
      wait: async (milliseconds) => { waits.push(milliseconds); },
      read: async (ids) => {
        reads += 1;
        if (reads === 1) throw new Error("attempt not registered yet");
        return ids.map((id) => snapshot(id, "running"));
      },
      publish: (next) => { published.push(next.openRequestId); current = false; },
    });

    expect(OPEN_ATTEMPT_POLL_INTERVAL_MS).toBe(250);
    expect(reads).toBe(2);
    expect(waits).toEqual([250, 250]);
    expect(published).toEqual(["open-a"]);
  });

  test("reads nothing once its owner is stale, and publishes nothing a stale owner read", async () => {
    let reads = 0;
    await monitorOpenRequests({
      isCurrent: () => false,
      ids: () => ["open-a"],
      wait: async () => {},
      read: async (ids) => { reads += 1; return ids.map((id) => snapshot(id, "running")); },
      publish: () => { throw new Error("a stale owner publishes nothing"); },
    });
    expect(reads).toBe(0);

    let current = true;
    const published: string[] = [];
    await monitorOpenRequests({
      isCurrent: () => current,
      ids: () => ["open-a"],
      wait: async () => {},
      read: async (ids) => { current = false; return ids.map((id) => snapshot(id, "succeeded")); },
      publish: (next) => { published.push(next.openRequestId); },
    });
    expect(published).toEqual([]);
  });

  test("skips a read while no request is open", async () => {
    let waits = 0;
    let reads = 0;
    await monitorOpenRequests({
      isCurrent: () => waits < 3,
      ids: () => [],
      wait: async () => { waits += 1; },
      read: async () => { reads += 1; return []; },
      publish: () => {},
    });
    expect(waits).toBe(3);
    expect(reads).toBe(0);
  });
});

function snapshot(openRequestId: string, status: OpenAttemptSnapshot["status"]): OpenAttemptSnapshot {
  return { openRequestId, status, progress: null };
}
