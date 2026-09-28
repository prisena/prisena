import type { OpenAttemptSnapshot } from "../types";

/** Open state is pulled no faster than four times per second. */
export const OPEN_ATTEMPT_POLL_INTERVAL_MS = 250;

export function waitForOpenAttemptPoll(milliseconds: number): Promise<void> {
  return new Promise((resolve) => globalThis.setTimeout(resolve, milliseconds));
}

/**
 * One polling loop per Window, independent of active Tab and request count.
 * Ownership is checked before and after every asynchronous boundary so a late
 * response cannot reach a replacement task, and a transient read failure is
 * retried at the next interval without detaching any request.
 */
export async function monitorOpenRequests(ports: {
  isCurrent(): boolean;
  ids(): string[];
  wait(milliseconds: number): Promise<void>;
  read(ids: string[]): Promise<OpenAttemptSnapshot[]>;
  publish(snapshot: OpenAttemptSnapshot): void;
}): Promise<void> {
  while (ports.isCurrent()) {
    await ports.wait(OPEN_ATTEMPT_POLL_INTERVAL_MS);
    if (!ports.isCurrent()) return;
    const ids = ports.ids();
    if (ids.length === 0) continue;
    try {
      const snapshots = await ports.read(ids);
      if (!ports.isCurrent()) return;
      const current = new Set(ports.ids());
      for (const snapshot of snapshots) if (current.has(snapshot.openRequestId)) ports.publish(snapshot);
    } catch {
      // A transient IPC error must not cancel or detach any request.
    }
  }
}
