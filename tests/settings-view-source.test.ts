import { expect, test } from "bun:test";
import { DEFAULT_SETTINGS_VIEW, decodeApplicationSettingsView, type ApplicationSettingsView } from "../src/applicationSettings";
import { editableCopy } from "../src/shared/editable";
import { createSettingsViewSource } from "../src/components/settings/settingsViewSource";

function gate<T>() {
  let resolve!: (value: T) => void;
  const promise = new Promise<T>((done) => { resolve = done; });
  return { promise, resolve };
}

function reading(sequence: number, epoch = "epoch-1", producer = "worker-parquet", revision = 0): ApplicationSettingsView {
  const view = editableCopy(DEFAULT_SETTINGS_VIEW);
  view.documentRevision = revision;
  view.workerJobs.application.appliedDocumentRevision = revision;
  view.workerJobs.queryResources = [{
    worker: { workerGroupId: producer, entryReference: `entry-${epoch}`, epochReference: epoch },
    readDocumentRevision: revision,
    status: { cohortId: "query-cohort-0", targetRevision: `settings-${revision}`, effectiveRevision: `settings-${revision}`,
      targetMemoryMib: null, effectiveMemoryMib: null, targetExecutionUnits: null, effectiveExecutionUnits: null,
      drainingQueries: 0, executionUnitsInUse: 0, memoryReservedBytes: sequence, memoryPeakBytes: sequence,
      overcommitted: false, accountingFault: false, readingSequence: sequence },
  }];
  return decodeApplicationSettingsView(view);
}

function harness() {
  let view: ApplicationSettingsView | null = null;
  const listeners: ((view: ApplicationSettingsView) => void)[] = [];
  const reads: ReturnType<typeof gate<ApplicationSettingsView>>[] = [];
  const mutations: ReturnType<typeof gate<ApplicationSettingsView>>[] = [];
  const source = createSettingsViewSource((next) => { view = next; }, {
    read: () => { const next = gate<ApplicationSettingsView>(); reads.push(next); return next.promise; },
    mutate: () => { const next = gate<ApplicationSettingsView>(); mutations.push(next); return next.promise; },
    connect: async (listener) => { listeners.push(listener); return () => {}; },
  });
  source.start();
  return { source, reads, mutations, event: (next: ApplicationSettingsView) => listeners.at(-1)!(next),
    eventAt: (index: number, next: ApplicationSettingsView) => listeners[index]!(next), view: () => view! };
}

test("a late mutation reply cannot replace the same-revision latest high refresh policy check", async () => {
  const h = harness();
  await h.source.connect();
  const mutation = h.source.mutate(0, { kind: "setHighRefreshRate", value: true });
  const refresh = h.source.read();
  const applied = editableCopy(reading(1, "epoch-1", "worker-parquet", 1));
  applied.appearance.highRefreshRate = { value: true, default: false, modified: true };
  applied.appearance.highRefreshRateApplication = "applied";
  applied.appearance.highRefreshRateApplicationSequence = 3;
  h.reads[0]!.resolve(applied); await refresh;
  const pending = editableCopy(applied);
  pending.appearance.highRefreshRateApplication = "pending";
  pending.appearance.highRefreshRateApplicationSequence = 1;
  h.mutations[0]!.resolve(pending); await mutation;
  expect(h.view().appearance.highRefreshRateApplication).toBe("applied");
  expect(h.view().appearance.highRefreshRate.value).toBe(true);
  pending.appearance.highRefreshRateApplicationSequence = 2;
  h.event(pending);
  expect(h.view().appearance.highRefreshRateApplication).toBe("applied");
  expect(h.view().appearance.highRefreshRateApplicationSequence).toBe(3);
  h.event(reading(1));
  expect(h.view().appearance.highRefreshRate.value).toBe(true);
});

test("native policy sequence orders same-revision reads and events independently of request tickets", async () => {
  const h = harness();
  await h.source.connect();
  const oldRequest = h.source.read();
  const pending = editableCopy(reading(1));
  pending.appearance.highRefreshRateApplication = "pending";
  pending.appearance.highRefreshRateApplicationSequence = 2;
  h.event(pending);
  const applied = editableCopy(pending);
  applied.appearance.highRefreshRateApplication = "applied";
  applied.appearance.highRefreshRateApplicationSequence = 3;
  h.reads[0]!.resolve(applied); await oldRequest;
  expect(h.view().appearance.highRefreshRateApplication).toBe("applied");
  h.event(pending);
  expect(h.view().appearance.highRefreshRateApplication).toBe("applied");
  const conflict = editableCopy(pending);
  conflict.appearance.highRefreshRateApplicationSequence = 3;
  h.event(conflict);
  expect(h.view().appearance.highRefreshRateApplication).toBe("applied");
  const newer = editableCopy(reading(2));
  newer.appearance.highRefreshRateApplication = "failed";
  newer.appearance.highRefreshRateApplicationSequence = 4;
  h.event(newer);
  expect(h.view().appearance.highRefreshRateApplication).toBe("failed");
  expect(h.view().appearance.highRefreshRateApplicationSequence).toBe(4);
});

test("SettingsWindow source keeps refreshed reading against delayed initial, event and mutation replies", async () => {
  const h = harness();
  await h.source.connect();
  const initial = h.source.read();
  const mutation = h.source.mutate(0, { kind: "setExecutorThreads", value: 1 });
  const refresh = h.source.read();
  h.reads[1]!.resolve(reading(12));
  await refresh;
  h.reads[0]!.resolve(reading(10));
  await initial;
  expect(h.view().workerJobs.queryResources[0]!.status!.readingSequence).toBe(12);
  h.event(reading(9));
  expect(h.view().workerJobs.queryResources[0]!.status!.readingSequence).toBe(12);
  h.mutations[0]!.resolve(reading(11));
  await mutation;
  expect(h.view().workerJobs.queryResources[0]!.status!.readingSequence).toBe(12);
  h.event(reading(13));
  expect(h.view().workerJobs.queryResources[0]!.status!.readingSequence).toBe(13);
});

test("stale recovery and Refresh cannot roll back the whole document revision", async () => {
  const h = harness();
  await h.source.connect();
  const staleRecovery = h.source.read();
  const refresh = h.source.read();
  h.reads[1]!.resolve(reading(8, "epoch-1", "worker-parquet", 2));
  await refresh;
  h.reads[0]!.resolve(reading(7, "epoch-1", "worker-parquet", 1));
  await staleRecovery;
  h.event(reading(9, "epoch-1", "worker-parquet", 1));
  expect(h.view().documentRevision).toBe(2);
  expect(h.view().workerJobs.queryResources[0]!.status!.readingSequence).toBe(8);
});

test("stop/restart does not compare epoch sequences or revive an unavailable reading", async () => {
  const h = harness();
  await h.source.connect();
  h.event(reading(50));
  const delayedOldEpoch = h.source.read();
  const stopped = editableCopy(reading(50));
  stopped.workerJobs.queryResources[0]!.status = null;
  stopped.workerJobs.queryResources[0]!.readDocumentRevision = null;
  h.event(decodeApplicationSettingsView(stopped));
  h.event(reading(50));
  expect(h.view().workerJobs.queryResources[0]!.status).toBeNull();
  h.event(reading(51));
  expect(h.view().workerJobs.queryResources[0]!.status).toBeNull();
  const restarted = h.source.read();
  h.reads[1]!.resolve(reading(1, "epoch-2"));
  await restarted;
  expect(h.view().workerJobs.queryResources[0]!.worker.epochReference).toBe("epoch-2");
  expect(h.view().workerJobs.queryResources[0]!.status!.readingSequence).toBe(1);
  h.reads[0]!.resolve(reading(99));
  await delayedOldEpoch;
  expect(h.view().workerJobs.queryResources[0]!.status!.readingSequence).toBe(1);
  h.event(reading(100)); // An event cannot order two opaque epochs.
  expect(h.view().workerJobs.queryResources[0]!.worker.epochReference).toBe("epoch-2");
  expect(h.view().workerJobs.queryResources[0]!.status).toBeNull();
  const afterConflict = h.source.read();
  h.reads[2]!.resolve(reading(2, "epoch-2"));
  await afterConflict;
  expect(h.view().workerJobs.queryResources[0]!.status!.readingSequence).toBe(2);
});

test("a read issued before an unavailable event cannot restore known usage, even with a higher sequence", async () => {
  const h = harness();
  await h.source.connect();
  h.event(reading(5));
  const old = h.source.read();
  const unavailable = editableCopy(reading(5));
  unavailable.workerJobs.queryResources[0]!.status = null;
  unavailable.workerJobs.queryResources[0]!.readDocumentRevision = null;
  h.event(decodeApplicationSettingsView(unavailable));
  h.reads[0]!.resolve(reading(6));
  await old;
  expect(h.view().workerJobs.queryResources[0]!.status).toBeNull();
  const fresh = h.source.read();
  h.reads[1]!.resolve(reading(6));
  await fresh;
  expect(h.view().workerJobs.queryResources[0]!.status!.readingSequence).toBe(6);
});

test("two producers independently retain their newest exact-epoch readings", async () => {
  const h = harness();
  await h.source.connect();
  const pair = (a: number, b: number) => decodeApplicationSettingsView({
    ...reading(a), workerJobs: { ...reading(a).workerJobs,
      queryResources: [...reading(a).workerJobs.queryResources, ...reading(b, "epoch-1", "worker-csv").workerJobs.queryResources] },
  });
  h.event(pair(10, 3));
  h.event(pair(9, 4));
  expect(h.view().workerJobs.queryResources.map((r) => r.status!.readingSequence)).toEqual([10, 4]);
  h.event(pair(11, 2));
  expect(h.view().workerJobs.queryResources.map((r) => r.status!.readingSequence)).toEqual([11, 4]);
});

test("disposing a SettingsWindow lifetime ignores its pending reads and events", async () => {
  const h = harness();
  await h.source.connect();
  const old = h.source.read();
  h.source.stop();
  h.source.start();
  await h.source.connect();
  const next = h.source.read();
  h.reads[1]!.resolve(reading(3));
  await next;
  h.reads[0]!.resolve(reading(10));
  await old;
  h.eventAt(0, reading(100));
  expect(h.view().workerJobs.queryResources[0]!.status!.readingSequence).toBe(3);
});

test("an entry replacement within the same epoch is a different producer binding", async () => {
  const h = harness();
  await h.source.connect();
  h.event(reading(50));
  const replaced = editableCopy(reading(1));
  replaced.workerJobs.queryResources[0]!.worker.entryReference = "entry-replacement";
  const refresh = h.source.read();
  h.reads[0]!.resolve(decodeApplicationSettingsView(replaced));
  await refresh;
  expect(h.view().workerJobs.queryResources[0]!.status!.readingSequence).toBe(1);
  h.event(reading(99));
  expect(h.view().workerJobs.queryResources[0]!.worker.entryReference).toBe("entry-replacement");
  expect(h.view().workerJobs.queryResources[0]!.status).toBeNull();
});
