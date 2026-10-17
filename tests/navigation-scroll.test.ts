import { describe, expect, test } from "bun:test";
import type { NavigationLocation, OpeningTabBinding, WorkspaceTabBinding } from "../src/types";
import { navigationLocationKey } from "../src/workbench/navigationHistory";
import { createNavigationScrollMemory, navigationScrollKey, navigationScrollRestoration } from "../src/workbench/navigationScroll";
import { generationJob } from "./generationFixtures";
import { fileTabBinding, runExecution } from "./sessionFixtures";

const location = (tabId: string): NavigationLocation => ({ kind: "file", tabId, sessionId: `session-${tabId}`, route: { root: "query" } });

describe("Workspace navigation scroll memory", () => {
  test("repeated visits and different window consumers share the page's most recent offset", () => {
    const a = location("a");
    const b = location("b");
    const entries = [a, b, { ...a }];
    const memory = createNavigationScrollMemory(() => entries, () => 3);
    const ownerKey = navigationLocationKey(a);
    const childKey = navigationLocationKey({ ...a });
    memory.write(ownerKey, 120);
    expect(memory.read(childKey)).toBe(120);
    memory.write(childKey, 370.5);
    expect(memory.read(ownerKey)).toBe(370.5);
    expect(memory.read(navigationLocationKey(b))).toBe(0);
  });

  test("the last history reference owns retention and a late write cannot restore it", () => {
    const a = location("a");
    const b = location("b");
    let entries = [a, b, a];
    const memory = createNavigationScrollMemory(() => entries, () => 0);
    const key = navigationLocationKey(a);
    memory.write(key, 240);
    entries = [a, b];
    expect(memory.read(key)).toBe(240);
    entries = [b];
    memory.write(key, 400);
    expect(memory.read(key)).toBe(0);
    entries = [a, b];
    expect(memory.read(key)).toBe(0);
  });

  test("branch removal, closed Tabs and an empty Workspace discard their offsets", () => {
    const a = location("a");
    const b = location("b");
    let entries = [a, b];
    let intent = 0;
    const memory = createNavigationScrollMemory(() => entries, () => intent);
    const aKey = navigationLocationKey(a);
    const bKey = navigationLocationKey(b);
    memory.write(aKey, 11);
    memory.write(bKey, 22);
    entries = [a];
    intent = 4;
    expect(memory.intentVersion()).toBe(4);
    expect(memory.read(aKey)).toBe(11);
    expect(memory.read(bKey)).toBe(0);
    entries = [];
    expect(memory.read(aKey)).toBe(0);
    memory.write(aKey, 99);
    entries = [a];
    expect(memory.read(aKey)).toBe(0);
  });

  test("never retains more than 50 unique positions even if a caller supplies excess history", () => {
    const entries = Array.from({ length: 51 }, (_, index) => location(String(index)));
    const memory = createNavigationScrollMemory(() => entries, () => 0);
    for (const [index, entry] of entries.entries()) memory.write(navigationLocationKey(entry), index + 1);
    expect(memory.read(navigationLocationKey(entries[0]))).toBe(0);
    expect(entries.filter((entry) => memory.read(navigationLocationKey(entry)) > 0)).toHaveLength(50);
  });

  test("ignores nonfinite, negative and unreferenced offsets without losing a valid value", () => {
    const a = location("a");
    const memory = createNavigationScrollMemory(() => [a], () => 0);
    const key = navigationLocationKey(a);
    memory.write(key, 27.25);
    for (const top of [NaN, Infinity, -Infinity, -1]) memory.write(key, top);
    expect(memory.read(key)).toBe(27.25);
    memory.write("foreign-location", 70);
    expect(memory.read("foreign-location")).toBe(0);
    memory.write(key, 0);
    expect(memory.read(key)).toBe(0);
  });
});

describe("scroll location identity", () => {
  test("File routes and different Sessions never share offsets despite equal source paths", () => {
    const tab = fileTabBinding(undefined, { tabId: "a", sessionId: "session-a" });
    const key = navigationScrollKey(tab);
    expect(key).toBe(navigationLocationKey({ kind: "file", tabId: tab.tabId, sessionId: tab.sessionId, route: tab.route }));
    expect(navigationScrollKey({ ...tab, sessionId: "session-b" })).not.toBe(key);
    expect(navigationScrollKey({ ...tab, route: { root: "query" } })).not.toBe(key);
  });

  test("Run and Generation identities retain the exact snapshot while Opening Retry keeps its Tab", () => {
    const run = { ...fileTabBinding(), kind: "run", runId: "run-1", displayOrdinal: 1, pinned: false,
      execution: runExecution({ runId: "run-1" }), route: { root: "run", view: "results", part: "rows" } } satisfies WorkspaceTabBinding;
    expect(navigationScrollKey(run)).toBe(navigationLocationKey({ kind: "run", tabId: run.tabId, sessionId: run.sessionId, runId: run.runId, route: run.route }));
    expect(navigationScrollKey({ ...run, runId: "run-2" })).not.toBe(navigationScrollKey(run));
    const generation: WorkspaceTabBinding = { kind: "generation", tabId: "generation", jobId: "job-1", hasError: false, closing: false, snapshot: generationJob("completed") };
    expect(navigationScrollKey(generation)).toBe(navigationLocationKey({ kind: "generation", tabId: "generation", jobId: "job-1" }));
    const opening: OpeningTabBinding = {
      kind: "opening", tabId: "opening", openRequestId: "request-1", target: {
        sourceName: null, sourcePath: null, targetKind: null, remote: false, replay: null,
      }, attempt: null, deadlineSeconds: null, heldPhaseUnits: null,
      cancellable: false, failure: null, hasError: false, closing: false,
    };
    expect(navigationScrollKey(opening)).toBe(navigationLocationKey({ kind: "opening", tabId: "opening" }));
    expect(navigationScrollKey({ ...opening, openRequestId: "retry-request" })).toBe(navigationScrollKey(opening));
  });
});

describe("main page scroll restoration", () => {
  test("temporary loading height clips only this attempt, preserving the later destination", () => {
    const saved = 600;
    expect(navigationScrollRestoration(saved, 450, 400)).toEqual({ top: 50, reached: false });
    expect(navigationScrollRestoration(saved, 1300, 400)).toEqual({ top: 600, reached: true });
  });

  test("short or empty content stays in range and a new page starts at the top", () => {
    expect(navigationScrollRestoration(90, 100, 400)).toEqual({ top: 0, reached: false });
    expect(navigationScrollRestoration(0, 100, 400)).toEqual({ top: 0, reached: true });
    expect(navigationScrollRestoration(50.25, 150.25, 100)).toEqual({ top: 50.25, reached: true });
  });
});
