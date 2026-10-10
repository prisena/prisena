import { expect, test } from "bun:test";
import { DEFAULT_SETTINGS_VIEW } from "../src/applicationSettings";
import { RefreshPolicyChanges } from "../src/refreshPolicy";
import { FrameMonitor } from "../src/diagnostics/frameStats";

const view = (documentRevision: number, value: boolean) => ({ ...DEFAULT_SETTINGS_VIEW, documentRevision,
  appearance: { ...DEFAULT_SETTINGS_VIEW.appearance, highRefreshRate: { value, default: false, modified: value } } });

test("only initial policy observation notifies when saved preferences change for next launch", () => {
  const changes = new RefreshPolicyChanges();
  let notifications = 0;
  const stop = changes.subscribe(() => { notifications += 1; });
  changes.observe(view(4, true));
  expect(notifications).toBe(1);
  changes.observe(view(4, true));
  changes.observe(view(3, false));
  changes.observe(view(4, false)); // One committed document cannot carry two preferences.
  changes.observe(view(5, true));
  expect(notifications).toBe(1);
  changes.observe(view(6, false));
  expect(notifications).toBe(1);
  stop(); changes.observe(view(7, true));
  expect(notifications).toBe(1);
});

test("saving and undoing a restart-required change do not imply a live cadence change", () => {
  const changes = new RefreshPolicyChanges();
  let notifications = 0;
  const stop = changes.subscribe(() => { notifications += 1; });
  const observe = (revision: number, value: boolean, application: "applied" | "restartRequired") => {
    const next = view(revision, value);
    changes.observe({ ...next, appearance: { ...next.appearance,
      highRefreshRateApplication: application, highRefreshRateApplicationSequence: revision + 1,
    } });
  };
  observe(0, false, "applied");
  expect(notifications).toBe(1);
  observe(1, true, "restartRequired");
  observe(2, false, "applied");
  expect(notifications).toBe(1);
  stop();
});

test("a successful retry invalidates an unchanged preference only on a newer policy observation", () => {
  const changes = new RefreshPolicyChanges();
  let notifications = 0;
  const stop = changes.subscribe(() => { notifications += 1; });
  const observe = (sequence: number, application: "failed" | "applied") => {
    const next = view(4, true);
    changes.observe({ ...next, appearance: { ...next.appearance,
      highRefreshRateApplication: application, highRefreshRateApplicationSequence: sequence,
    } });
  };
  observe(1, "failed"); expect(notifications).toBe(1);
  observe(3, "applied"); expect(notifications).toBe(2);
  observe(2, "failed"); observe(3, "failed"); observe(4, "applied");
  expect(notifications).toBe(2);
  observe(5, "failed"); observe(6, "applied");
  expect(notifications).toBe(3);
  stop();
});

test("the initial native observation relearns the watched reference but subsequent saved edits do not", () => {
  const changes = new RefreshPolicyChanges();
  let callback: FrameRequestCallback | undefined;
  let handles = 0;
  let canceled = 0;
  const monitor = new FrameMonitor({
    requestFrame: next => { callback = next; return ++handles; },
    cancelFrame: () => { callback = undefined; canceled += 1; },
    visible: () => true, watchEnvironment: listener => changes.subscribe(listener),
  });
  const tick = (at: number) => { const next = callback; callback = undefined; next?.(at); };
  const stop = monitor.subscribe(() => {});
  for (let at = 0; at <= 1000; at += 4) tick(at);
  expect(monitor.getSnapshot()).toMatchObject({ callbacks: 250, referenceMs: 4 });
  changes.observe(view(1, true));
  expect(monitor.getSnapshot()).toMatchObject({ callbacks: 250, referenceMs: null });
  expect(canceled).toBe(0);
  for (let at = 1008; at <= 2000; at += 8) tick(at);
  expect(monitor.getSnapshot()).toMatchObject({ callbacks: 125, referenceMs: 8 });
  changes.observe(view(2, false));
  expect(monitor.getSnapshot()).toMatchObject({ callbacks: 125, referenceMs: 8 });
  stop(); const requests = handles;
  changes.observe(view(3, true));
  expect(handles).toBe(requests);
  expect(monitor.running).toBe(false);
});
