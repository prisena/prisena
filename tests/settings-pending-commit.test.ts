import { describe, expect, test } from "bun:test";
import {
  PendingCommit,
  type CommitTimer,
} from "../src/components/settings/pendingCommit";

function fakeTimer() {
  const scheduled = new Map<number, () => void>();
  let next = 1;
  const timer: CommitTimer = {
    set(run) {
      const handle = next++;
      scheduled.set(handle, run);
      return handle;
    },
    clear(handle) {
      scheduled.delete(handle);
    },
  };
  return {
    timer,
    get armed() {
      return scheduled.size;
    },
    fire() {
      const runs = [...scheduled.values()];
      scheduled.clear();
      for (const run of runs) run();
    },
  };
}

describe("Pending settings commit", () => {
  test("commits a typed value on its own once the pause elapses", () => {
    const committed: string[] = [];
    const clock = fakeTimer();
    const pending = new PendingCommit<string>((v) => committed.push(v), 1000, clock.timer);

    pending.schedule("2048");
    expect(committed).toEqual([]);
    expect(pending.pending).toBe(true);

    clock.fire();
    expect(committed).toEqual(["2048"]);
    expect(pending.pending).toBe(false);
  });

  test("flush commits a value the user never blurred away from", () => {
    // The defect this guards: closing the surface used to drop the draft.
    const committed: string[] = [];
    const clock = fakeTimer();
    const pending = new PendingCommit<string>((v) => committed.push(v), 1000, clock.timer);

    pending.schedule("2048");
    pending.flush();

    expect(committed).toEqual(["2048"]);
    expect(clock.armed).toBe(0);
  });

  test("only the latest keystroke commits", () => {
    const committed: string[] = [];
    const clock = fakeTimer();
    const pending = new PendingCommit<string>((v) => committed.push(v), 1000, clock.timer);

    pending.schedule("2");
    pending.schedule("20");
    pending.schedule("2048");
    clock.fire();

    expect(committed).toEqual(["2048"]);
  });

  test("a flush after the timer already fired commits nothing twice", () => {
    // A double commit would advance the document revision twice and could
    // strand the surface on a stale revision.
    const committed: string[] = [];
    const clock = fakeTimer();
    const pending = new PendingCommit<string>((v) => committed.push(v), 1000, clock.timer);

    pending.schedule("2048");
    clock.fire();
    pending.flush();
    pending.flush();

    expect(committed).toEqual(["2048"]);
  });

  test("flushing with nothing pending is a no-op", () => {
    const committed: string[] = [];
    const clock = fakeTimer();
    const pending = new PendingCommit<string>((v) => committed.push(v), 1000, clock.timer);

    pending.flush();
    expect(committed).toEqual([]);
    expect(pending.pending).toBe(false);
  });

  test("cancel drops the draft without committing it", () => {
    const committed: string[] = [];
    const clock = fakeTimer();
    const pending = new PendingCommit<string>((v) => committed.push(v), 1000, clock.timer);

    pending.schedule("2048");
    pending.cancel();
    clock.fire();
    pending.flush();

    expect(committed).toEqual([]);
    expect(clock.armed).toBe(0);
  });
});
