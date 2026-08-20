import type { OpenAttemptSnapshot } from "../types";

export const OPEN_ATTEMPT_POLL_INTERVAL_MS = 250;

interface OpenAttemptMonitorPorts {
  isCurrent(): boolean;
  wait(milliseconds: number): Promise<void>;
  read(openRequestId: string): Promise<OpenAttemptSnapshot>;
  publish(snapshot: OpenAttemptSnapshot): void;
}

const TERMINAL_OPEN_ATTEMPT_STATUSES = new Set<OpenAttemptSnapshot["status"]>([
  "succeeded",
  "failed",
  "canceled",
]);

/**
 * Pulls one coalesced native Open state no faster than four times per second.
 * Picker time can precede native attempt registration, so an unavailable read
 * is retried only after the next interval. Ownership is checked both before
 * and after every asynchronous boundary so a late response cannot reach a
 * replacement task.
 */
export async function monitorOpenAttempt(
  openRequestId: string,
  ports: OpenAttemptMonitorPorts,
): Promise<void> {
  while (ports.isCurrent()) {
    await ports.wait(OPEN_ATTEMPT_POLL_INTERVAL_MS);
    if (!ports.isCurrent()) return;

    let snapshot: OpenAttemptSnapshot;
    try {
      snapshot = await ports.read(openRequestId);
    } catch {
      continue;
    }
    if (!ports.isCurrent()) return;

    ports.publish(snapshot);
    if (TERMINAL_OPEN_ATTEMPT_STATUSES.has(snapshot.status)) return;
  }
}

export function waitForOpenAttemptPoll(milliseconds: number): Promise<void> {
  return new Promise((resolve) => globalThis.setTimeout(resolve, milliseconds));
}
