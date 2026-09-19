import { describe, expect, test } from "bun:test";
import {
  createFormatCapabilityStore,
  safeNativeCode,
  type FormatCapabilityRealmState,
  type FormatCapabilityStore,
} from "../src/formats/frontend";
import {
  ENTRY,
  directoryWire,
  failedWorkerWire,
  workerWire,
  type WireRecord,
} from "./formatCapabilityFixtures";

interface Harness {
  readonly store: FormatCapabilityStore;
  readonly log: string[];
  emit(payload: unknown): void;
  setDirectory(wire: WireRecord | (() => WireRecord)): void;
  failReads(error: unknown): void;
  release(): void;
  states(): FormatCapabilityRealmState[];
  visible(): void;
  unlistened(): number;
  listenCalls(): number;
}

function harness(initial: WireRecord = directoryWire(), options: {
  holdReads?: boolean;
  failListen?: boolean;
  maxConsecutiveRereads?: number;
} = {}): Harness {
  const log: string[] = [];
  let directory: () => WireRecord = () => initial;
  let readFailure: unknown = null;
  let handler: ((payload: unknown) => void) | null = null;
  let onVisible: (() => void) | null = null;
  const pending: Array<() => void> = [];
  let unlistened = 0;
  let listenCalls = 0;
  const states: FormatCapabilityRealmState[] = [];
  const store = createFormatCapabilityStore({
    async listen(next) {
      listenCalls += 1;
      log.push("listen");
      if (options.failListen) throw new Error("listenFailed");
      handler = next;
      return () => {
        unlistened += 1;
        handler = null;
      };
    },
    read() {
      log.push("read");
      return new Promise((resolve, reject) => {
        const settle = () => {
          if (readFailure !== null) reject(readFailure);
          else resolve(directory());
        };
        if (options.holdReads) pending.push(settle);
        else settle();
      });
    },
    async retry(request) {
      log.push(`retry:${request.entryReference}:${request.stateRevision}`);
      if (readFailure !== null) throw readFailure;
      return directory();
    },
    onVisible(run) {
      onVisible = run;
      return () => {
        onVisible = null;
      };
    },
    maxConsecutiveRereads: options.maxConsecutiveRereads,
  });
  store.subscribe(() => states.push(store.getSnapshot()));
  return {
    store,
    log,
    emit: (payload) => handler?.(payload),
    setDirectory: (wire) => {
      directory = typeof wire === "function" ? wire : () => wire;
    },
    failReads: (error) => {
      readFailure = error;
    },
    release: () => {
      const settle = pending.shift();
      settle?.();
    },
    states: () => states,
    visible: () => onVisible?.(),
    unlistened: () => unlistened,
    listenCalls: () => listenCalls,
  };
}

async function settled(): Promise<void> {
  for (let index = 0; index < 8; index += 1) await Promise.resolve();
}

describe("format capability store", () => {
  test("subscribes before its first authoritative read and mounts syncing", async () => {
    const h = harness();
    expect(h.store.getSnapshot().phase).toBe("syncing");
    expect(h.store.getSnapshot().capabilities.capability("parquet.open").callability).toEqual({ state: "syncing" });
    await h.store.start();
    expect(h.log).toEqual(["listen", "read"]);
    const state = h.store.getSnapshot();
    expect(state.phase).toBe("synced");
    expect(state.admitted?.directory.revision).toBe("1");
    expect(state.capabilities.capability("parquet.open").callability).toMatchObject({
      state: "requestable",
      workerStatus: "ready",
      entryReference: ENTRY,
    });
    expect(Object.isFrozen(state)).toBe(true);
  });

  test("applies only newer revisions from the current stream and ignores duplicate or older hints", async () => {
    const h = harness();
    await h.store.start();
    const before = h.log.length;
    h.emit({ streamId: "availability-test", revision: "1" });
    h.emit({ streamId: "availability-test", revision: "0" });
    await settled();
    expect(h.log.length).toBe(before);

    h.setDirectory(directoryWire({ revision: "3" }, [failedWorkerWire()]));
    h.emit({ streamId: "availability-test", revision: "3" });
    await settled();
    expect(h.log.slice(before)).toEqual(["read"]);
    expect(h.store.getSnapshot().admitted?.directory.revision).toBe("3");
    expect(h.store.getSnapshot().capabilities.capability("parquet.open").callability).toMatchObject({
      state: "unavailable",
      reason: "workerFailed",
      code: "workerProtocolFailure",
    });

    // An older response cannot roll the realm back.
    h.setDirectory(directoryWire({ revision: "2" }));
    h.emit({ streamId: "availability-test", revision: "2" });
    await settled();
    expect(h.store.getSnapshot().admitted?.directory.revision).toBe("3");
  });

  test("coalesces concurrent hints into one in-flight read and rereads until the highest signalled revision", async () => {
    const h = harness(directoryWire(), { holdReads: true });
    const started = h.store.start();
    await settled();
    expect(h.log).toEqual(["listen", "read"]);
    h.release();
    await started;
    expect(h.store.getSnapshot().phase).toBe("synced");

    h.emit({ streamId: "availability-test", revision: "5" });
    await settled();
    expect(h.log.filter((entry) => entry === "read")).toHaveLength(2);
    // Three more hints while that read is in flight: one reread at most.
    h.emit({ streamId: "availability-test", revision: "6" });
    h.emit({ streamId: "availability-test", revision: "7" });
    h.emit({ streamId: "availability-test", revision: "7" });
    // The first read still answers an old revision; the loop keeps chasing.
    h.setDirectory(directoryWire({ revision: "4" }));
    h.release();
    await settled();
    expect(h.log.filter((entry) => entry === "read")).toHaveLength(3);
    h.setDirectory(directoryWire({ revision: "7" }));
    h.release();
    await settled();
    expect(h.store.getSnapshot().admitted?.directory.revision).toBe("7");
    expect(h.store.getSnapshot().phase).toBe("synced");
    expect(h.log.filter((entry) => entry === "read")).toHaveLength(3);
  });

  test("bounds the chase and overlays a synchronization fault instead of polling forever", async () => {
    const h = harness(directoryWire(), { maxConsecutiveRereads: 2 });
    await h.store.start();
    h.emit({ streamId: "availability-test", revision: "9" });
    await settled();
    const state = h.store.getSnapshot();
    expect(state.phase).toBe("faulted");
    expect(state.fault).toEqual({ code: "revisionUnreachable", detail: null });
    expect(state.admitted?.directory.revision).toBe("1");
    expect(state.capabilities.capability("parquet.open").callability).toEqual({
      state: "unavailable",
      reason: "syncFault",
      entryReference: null,
      code: "revisionUnreachable",
    });
    expect(h.log.filter((entry) => entry === "read")).toHaveLength(4);
    // A later valid snapshot clears the fault.
    h.setDirectory(directoryWire({ revision: "9" }));
    h.emit({ streamId: "availability-test", revision: "9" });
    await settled();
    expect(h.store.getSnapshot().phase).toBe("synced");
    expect(h.store.getSnapshot().fault).toBeNull();
  });

  test("treats malformed hints, gaps and unexpected streams as bounded resync triggers", async () => {
    const h = harness();
    await h.store.start();
    const reads = () => h.log.filter((entry) => entry === "read").length;
    h.emit({ streamId: "availability-test" });
    await settled();
    expect(reads()).toBe(2);
    h.setDirectory(directoryWire({ revision: "12" }));
    h.emit({ streamId: "availability-test", revision: "12" });
    await settled();
    expect(h.store.getSnapshot().admitted?.directory.revision).toBe("12");
    h.setDirectory(directoryWire({ streamId: "availability-restarted", revision: "2" }));
    h.emit({ streamId: "availability-restarted", revision: "2" });
    await settled();
    expect(h.store.getSnapshot().admitted?.directory.streamId).toBe("availability-restarted");
    expect(h.store.getSnapshot().phase).toBe("synced");
  });

  test("keeps the last valid declarations under a read or decode fault and recovers on the next valid snapshot", async () => {
    const h = harness();
    await h.store.start();
    h.failReads("formatCapabilityDirectoryUnavailable");
    h.emit({ streamId: "availability-test", revision: "2" });
    await settled();
    let state = h.store.getSnapshot();
    expect(state.phase).toBe("faulted");
    expect(state.fault).toEqual({ code: "readFailed", detail: "formatCapabilityDirectoryUnavailable" });
    expect(state.admitted?.workers[0]?.entry.displayName).toBe("Prisena Default Format Worker");
    expect(state.capabilities.capability("orc.open").callability.state).toBe("unavailable");

    h.failReads(null);
    h.setDirectory({ schemaVersion: "prisena-format-capability-directory-v1", secret: "/tmp/x" });
    await h.store.refresh();
    state = h.store.getSnapshot();
    expect(state.fault?.code).toBe("decodeFailed");
    expect(JSON.stringify(state)).not.toContain("/tmp/x");

    h.setDirectory(directoryWire({ revision: "2" }));
    await h.store.refresh();
    expect(h.store.getSnapshot().phase).toBe("synced");
    expect(h.store.getSnapshot().fault).toBeNull();
    expect(h.store.getSnapshot().admitted?.directory.revision).toBe("2");
  });

  test("retries one failed entry at its exact state revision, applies the returned projection and rereads after rejection", async () => {
    const h = harness(directoryWire({ revision: "2" }, [failedWorkerWire()]));
    await h.store.start();
    expect(h.store.getSnapshot().capabilities.capability("parquet.open").callability.state).toBe("unavailable");
    h.setDirectory(directoryWire({ revision: "3" }, [workerWire({ status: "checking", stateRevision: "4", verifiedFormatIds: [], verifiedFunctionIds: [], epochReference: undefined })].map((worker) => {
      delete worker.epochReference;
      return worker;
    })));
    const outcome = await h.store.retryWorker(ENTRY, "3");
    expect(outcome).toEqual({ kind: "applied" });
    expect(h.log).toContain(`retry:${ENTRY}:3`);
    expect(h.store.getSnapshot().retryingEntryReference).toBeNull();
    expect(h.store.getSnapshot().capabilities.capability("parquet.open").callability).toMatchObject({
      state: "requestable",
      workerStatus: "checking",
      epochReference: null,
    });

    h.failReads("formatCapabilityStateRevisionStale");
    const stale = await h.store.retryWorker(ENTRY, "1");
    expect(stale).toEqual({ kind: "rejected", code: "formatCapabilityStateRevisionStale" });
    await settled();
    expect(h.log.filter((entry) => entry === "read").length).toBeGreaterThanOrEqual(2);
  });

  test("reports a second retry as busy while one is in flight", async () => {
    const h = harness(directoryWire({ revision: "2" }, [failedWorkerWire()]), { holdReads: true });
    const started = h.store.start();
    await settled();
    h.release();
    await started;
    let resolveRetry: (value: unknown) => void = () => {};
    const slow = createFormatCapabilityStore({
      listen: async () => () => {},
      read: async () => directoryWire({ revision: "2" }, [failedWorkerWire()]),
      retry: () => new Promise((resolve) => { resolveRetry = resolve; }),
    });
    await slow.start();
    const first = slow.retryWorker(ENTRY, "3");
    expect(slow.getSnapshot().retryingEntryReference).toBe(ENTRY);
    expect(await slow.retryWorker(ENTRY, "3")).toEqual({ kind: "busy" });
    resolveRetry(directoryWire({ revision: "4" }));
    expect(await first).toEqual({ kind: "applied" });
  });

  test("stop tears the listener down and ignores every in-flight result; a new realm joins late with a full read", async () => {
    const h = harness(directoryWire(), { holdReads: true });
    const started = h.store.start();
    await settled();
    h.store.stop();
    h.release();
    await started;
    expect(h.store.getSnapshot().phase).toBe("syncing");
    expect(h.unlistened()).toBe(1);
    h.emit({ streamId: "availability-test", revision: "2" });
    await settled();
    expect(h.log.filter((entry) => entry === "read")).toHaveLength(1);

    const late = harness(directoryWire({ revision: "40" }));
    await late.store.start();
    expect(late.store.getSnapshot().admitted?.directory.revision).toBe("40");
    expect(late.listenCalls()).toBe(1);
    late.store.stop();
    expect(late.unlistened()).toBe(1);
  });

  test("returning focus performs one coalesced reread and a failed listener faults until refresh installs it", async () => {
    const h = harness();
    await h.store.start();
    h.setDirectory(directoryWire({ revision: "2" }));
    // Three focus returns while one read is in flight: one read plus one
    // coalesced reread, never one read per event.
    h.visible();
    h.visible();
    h.visible();
    await settled();
    expect(h.store.getSnapshot().admitted?.directory.revision).toBe("2");
    expect(h.log.filter((entry) => entry === "read")).toHaveLength(3);

    const deaf = harness(directoryWire(), { failListen: true });
    await deaf.store.start();
    expect(deaf.store.getSnapshot().fault).toEqual({ code: "listenFailed", detail: null });
    expect(deaf.store.getSnapshot().capabilities.capability("csv.open").callability.state).toBe("unavailable");
  });

  test("keeps only fixed safe native codes out of rejections", () => {
    expect(safeNativeCode("formatCapabilityRetryNotAllowed")).toBe("formatCapabilityRetryNotAllowed");
    expect(safeNativeCode(new Error("formatPluginStartupBlocked"))).toBe("formatPluginStartupBlocked");
    expect(safeNativeCode("credential=/secret/token")).toBeNull();
    expect(safeNativeCode(new Error("/Users/someone/private"))).toBeNull();
    expect(safeNativeCode({})).toBeNull();
  });
});
