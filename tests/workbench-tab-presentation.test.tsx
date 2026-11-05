import { describe, expect, test } from "bun:test";
import { workbenchTabContexts, workbenchTabSourcePath, workbenchTabTitle } from "../src/components/workbench/workbenchTabPresentation";
import { interpolate, type MessageKey } from "../src/i18n";
import { messages as en } from "../src/i18n";
import type { OpeningTabBinding, RunState, WorkspaceTabBinding } from "../src/types";
import { generationJob } from "./generationFixtures";
import { elementWith, openingTag, textOf } from "./markupQueries";
import { fileTabBinding, runExecution, sessionBinding } from "./sessionFixtures";
import { stylesheet } from "./stylesheet";
import { installWindowStub, paneOf, renderWorkbench, twoColumns } from "./workbenchFixtures";

const t = (key: MessageKey, params?: Record<string, string | number>) => interpolate(en[key], params);
const file = (tabId: string, sourcePath: string, sourceName = "orders.parquet") => fileTabBinding(undefined, {
  tabId, sessionId: tabId, sourceName, sourcePath,
});
const contexts = (tabs: readonly WorkspaceTabBinding[]) => Object.fromEntries(workbenchTabContexts(tabs, t));

function opening(tabId: string, sourcePath: string | null): OpeningTabBinding {
  return {
    kind: "opening", tabId, openRequestId: tabId,
    target: {
      sourceName: "orders.parquet", sourcePath, targetKind: "parquetFile", remote: false,
      replay: { kind: "browserSelection", selection: { kind: "currentNameBinding", view: { lease: "lease-1", epoch: 1 }, displayId: tabId }, options: {} },
    },
    attempt: null, deadlineSeconds: null, heldPhaseUnits: null,
    cancellable: true, failure: null, hasError: false, closing: false,
  };
}

describe("Pane-local Tab source labels", () => {
  test("adds a parent only when the visible title is shared by different paths", () => {
    const first = file("a", "/warehouse/orders.parquet");
    expect(contexts([first, file("b", "/archive/other.parquet", "other.parquet")])).toEqual({});
    expect(contexts([first, file("b", "/archive/orders.parquet")])).toEqual({ a: "warehouse", b: "archive" });
  });

  test("extends repeated parent suffixes only as far as they distinguish the locations", () => {
    expect(contexts([
      file("a", "/projects/live/warehouse/orders.parquet"),
      file("b", "/projects/archive/warehouse/orders.parquet"),
      file("c", "/projects/incoming/orders.parquet"),
    ])).toEqual({ a: "live/warehouse", b: "archive/warehouse", c: "incoming" });
  });

  test("keeps an absolute root when one parent is a suffix of the other", () => {
    expect(contexts([file("a", "/warehouse/orders.parquet"), file("b", "/projects/warehouse/orders.parquet")]))
      .toEqual({ a: "/warehouse", b: "projects/warehouse" });
    expect(contexts([file("a", "/orders.parquet"), file("b", "/projects/orders.parquet")]))
      .toEqual({ a: "/", b: "projects" });
  });

  test("retains raw S3 bucket, prefix, percent escapes and Unicode in distinguishing suffixes", () => {
    expect(contexts([
      file("a", "s3://live/年度%2F原始/orders.parquet"),
      file("b", "s3://archive/年度%2F原始/orders.parquet"),
    ])).toEqual({ a: "live/年度%2F原始", b: "archive/年度%2F原始" });
    expect(contexts([file("a", "s3://bucket/orders.parquet"), file("b", "/bucket/orders.parquet")]))
      .toEqual({ a: "s3://bucket", b: "/bucket" });
  });

  test("same source across Sessions or Revisions gains no path label or new ordinal", () => {
    const first = file("a", "/warehouse/orders.parquet");
    const repeated = { ...first, tabId: "b", sessionId: "b", duplicateOrdinal: 2 };
    const revised = { ...first, tabId: "c", sessionId: "c", sourceRevision: "revision-new" };
    expect(contexts([first, repeated, revised])).toEqual({});
    expect(repeated.duplicateOrdinal).toBe(2);
    expect(contexts([first, repeated, revised, file("d", "/archive/orders.parquet")]))
      .toEqual({ a: "warehouse", b: "warehouse", c: "warehouse", d: "archive" });
  });

  test("groups by the visible name across target kinds and across File and Opening Tabs", () => {
    expect(contexts([
      file("a", "/warehouse/orders.parquet"),
      { ...file("b", "/archive/orders.parquet"), targetKind: "csvFile" },
      opening("c", "/incoming/orders.parquet"),
      opening("unknown", null),
    ])).toEqual({ a: "warehouse", b: "archive", c: "incoming" });
  });

  test("retains source contexts for matching ordinal/SQL Run display names", () => {
    const runTab = (tabId: string, path: string, name: string, runId: string, ordinal: number, sql: string): WorkspaceTabBinding => ({
      ...file(tabId, path, name), kind: "run", runId, displayOrdinal: ordinal, pinned: false,
      execution: runExecution({ runId, displayOrdinal: ordinal, input: { sql, captureProfile: { runtimeMetrics: "collect" } } }),
      route: { root: "run", view: "results", part: "rows" },
    });
    const first = runTab("a", "/warehouse/orders.parquet", "orders.parquet", "opaque-a", 3, "SELECT COUNT(*) FROM data");
    const second = runTab("b", "/warehouse/customers.parquet", "customers.parquet", "opaque-b", 3, "SELECT\nCOUNT(*) FROM data");
    expect(workbenchTabTitle(first, t)).toBe("Run 3 · SELECT COUNT(*) FROM data");
    expect(workbenchTabTitle(first, t)).toBe(workbenchTabTitle(second, t));
    expect(contexts([first, second])).toEqual({ a: "orders.parquet", b: "customers.parquet" });
    expect(contexts([first, runTab("b", "/warehouse/customers.parquet", "customers.parquet", "opaque-b", 4, "SELECT 1")])).toEqual({});
  });

  test("shows the filename when distinct sources have the same display name and parent", () => {
    expect(contexts([file("a", "/warehouse/a.parquet", "orders"), file("b", "/warehouse/b.parquet", "orders")]))
      .toEqual({ a: "a.parquet", b: "b.parquet" });
  });

  test("uses generation destinations while preserving their chosen directory titles", () => {
    const generated = (tabId: string, parent: string): WorkspaceTabBinding => ({
      kind: "generation", tabId, jobId: tabId, hasError: false, closing: false,
      snapshot: generationJob("completed", { directoryName: "tpch", destinationDisplayPath: `${parent}/tpch` }),
    });
    const first = generated("a", "/warehouse");
    expect(workbenchTabTitle(first, t)).toBe("tpch");
    expect(contexts([first, generated("b", "/archive")])).toEqual({ a: "warehouse", b: "archive" });
    expect(workbenchTabSourcePath(first)).toBe("/warehouse/tpch");
  });

  test("removes context when the other same-name source leaves the Pane", () => {
    const first = file("a", "/warehouse/orders.parquet");
    const second = file("b", "/archive/orders.parquet");
    expect(contexts([first, second])).toEqual({ a: "warehouse", b: "archive" });
    expect(contexts([first])).toEqual({});
    expect(contexts([second])).toEqual({});
  });
});

installWindowStub();

describe("Tab label presentation", () => {
  test("an inactive pinned Run stays compact, keeps the whole SQL in its tooltip and offers Unpin", () => {
    const source = file("source", "/warehouse/orders.parquet");
    const sql = "SELECT 'a  long SQL string kept exactly'\nFROM data";
    const run: WorkspaceTabBinding = {
      ...source, tabId: "run-tab", kind: "run", runId: "opaque-run", displayOrdinal: 3, pinned: true,
      execution: runExecution({ runId: "opaque-run", displayOrdinal: 3, input: { sql, captureProfile: { runtimeMetrics: "collect" } } }),
      route: { root: "run", view: "results", part: "rows" },
    };
    const pane = paneOf(sessionBinding({ tab: source }));
    pane.tabs = [source, run];
    const rendered = elementWith(renderWorkbench([pane]), "data-workspace-tab", "run-tab");
    expect(textOf(elementWith(rendered, "class", "workbench-tab__name"))).toBe("Run 3");
    expect(openingTag(rendered, "role", "tab")).toContain("a  long SQL string kept exactly");
    expect(openingTag(rendered, "role", "tab")).toContain("FROM data");
    expect(rendered).toContain('aria-label="Unpin Run 3"');
    expect(rendered).toContain("codicon-pinned");
    expect(rendered).not.toContain('aria-label="Close Run');
  });

  test("an inactive Run Tab names only its grouped Run number; the active one keeps its SQL excerpt", () => {
    const source = file("source", "/warehouse/orders.parquet");
    const sql = "SELECT count(*) FROM data";
    const run = (ordinal: number, state: RunState): Extract<WorkspaceTabBinding, { kind: "run" }> => ({
      ...source, tabId: `run-${ordinal}`, kind: "run", runId: `opaque-${ordinal}`, displayOrdinal: ordinal, pinned: false,
      hasError: state === "failed",
      execution: runExecution({
        runId: `opaque-${ordinal}`, displayOrdinal: ordinal, state, input: { sql, captureProfile: { runtimeMetrics: "collect" } },
      }),
      route: { root: "run", view: "results", part: "rows" },
    });
    const runs = [run(9, "succeeded"), run(12, "failed"), run(88, "failed"), run(123, "canceled"), run(1234, "failed")];
    const pane = paneOf(sessionBinding({ tab: source }));
    pane.tabs = [source, ...runs];
    const html = renderWorkbench([pane]);
    const strip = (tabId: string) => elementWith(html, "data-workspace-tab", tabId);
    expect(runs.map((tab) => textOf(elementWith(strip(tab.tabId), "class", "workbench-tab__name"))))
      .toEqual(["Run 9", "Run 12", "Run 88", "Run 123", "Run 1,234"]);
    // A failed one also carries its error badge and stays compact: no SQL on the strip.
    expect(strip("run-1234")).toContain('class="workbench-tab__error"');
    expect(textOf(elementWith(strip("run-1234"), "role", "tab"))).toBe("Run 1,234");
    expect(openingTag(strip("run-1234"), "role", "tab")).toContain(sql);

    const active = runs[4];
    const route = { root: "run", view: "results", part: "rows" } as const;
    const activePane = paneOf({ ...sessionBinding({ tab: source }), route, runExecution: active.execution, tab: active });
    activePane.tabs = [source, ...runs];
    const activeTab = elementWith(renderWorkbench([activePane]), "data-workspace-tab", active.tabId);
    expect(activeTab).toContain("is-active");
    expect(textOf(elementWith(activeTab, "class", "workbench-tab__name"))).toBe(`Run 1,234 · ${sql}`);
  });

  test("renders distinct names, retained Session ordinals and complete tooltips in one strip", () => {
    const first = file("a", "/warehouse/orders.parquet");
    const second = { ...file("b", "/archive/orders.parquet"), duplicateOrdinal: 2 };
    const pane = paneOf(sessionBinding({ tab: first }));
    pane.tabs = [first, second];
    const html = renderWorkbench([pane]);
    const firstTab = elementWith(html, "data-workspace-tab", "a");
    const secondTab = elementWith(html, "data-workspace-tab", "b");
    expect(textOf(elementWith(firstTab, "role", "tab"))).toBe("orders.parquet warehouse");
    expect(textOf(elementWith(secondTab, "role", "tab"))).toBe("orders.parquet archive #2");
    expect(openingTag(firstTab, "role", "tab")).toContain("/warehouse/orders.parquet");
    expect(openingTag(firstTab, "role", "tab")).toContain(first.sourceRevision);
    expect(openingTag(firstTab, "role", "tab")).toContain('tabindex="0"');
    expect(openingTag(secondTab, "role", "tab")).toContain('tabindex="-1"');
  });

  test("does not let another Pane add context to a lone Tab", () => {
    const first = paneOf(sessionBinding({ tab: file("a", "/warehouse/orders.parquet") }), "left");
    const second = paneOf(sessionBinding({ tab: file("b", "/archive/orders.parquet") }), "right");
    const html = renderWorkbench([first, second], twoColumns("left", "right"));
    expect(textOf(elementWith(elementWith(html, "data-workspace-tab", "a"), "role", "tab"))).toBe("orders.parquet");
    expect(textOf(elementWith(elementWith(html, "data-workspace-tab", "b"), "role", "tab"))).toBe("orders.parquet");
  });

  test("Opening Tab tooltips include the original complete path even before a Session exists", () => {
    const tab = opening("pending", "s3://bucket/warehouse/orders.parquet");
    const html = renderWorkbench([{
      id: "pane-1", tabs: [tab], activeTabId: tab.tabId, activeSession: null, activeGeneration: null,
    }]);
    const rendered = elementWith(html, "data-workspace-tab", tab.tabId);
    expect(openingTag(rendered, "role", "tab")).toContain("s3://bucket/warehouse/orders.parquet");
    expect(openingTag(rendered, "role", "tab")).toContain('aria-busy="true"');
  });
});

/** Every rule of the sheet in source order, comments dropped, with its selector list. */
const cssRules = [...stylesheet.replace(/\/\*[\s\S]*?\*\//g, "").matchAll(/([^{}]*)\{([^{}]*)\}/g)]
  .map((match, order) => ({ order, selectors: match[1].trim().split(/\s*,\s*/u), declarations: match[2] }));

/** The value a rule's declarations give `property`, if any. */
function declared(declarations: string, property: string): string | undefined {
  return new RegExp(`(?:^|;)\\s*${property}\\s*:\\s*([^;]+)`, "u").exec(declarations)?.[1]?.trim();
}

function ruleFor(selector: string) {
  const found = cssRules.find((rule) => rule.selectors.includes(selector));
  if (!found) throw new Error(`No rule for ${selector}`);
  return found;
}

/** A selector's specificity — ids, classes, types — enough for the Tab strip's own selectors. */
function specificity(selector: string): readonly [number, number, number] {
  let ids = 0;
  let classes = 0;
  let types = 0;
  const rest = selector.replace(/:(?:not|is|has)\(([^()]*)\)/gu, (_whole, inner: string) => {
    const [a, b, c] = specificity(inner);
    ids += a; classes += b; types += c;
    return " ";
  }).replace(/:where\([^()]*\)/gu, " ");
  ids += rest.match(/#[\w-]+/gu)?.length ?? 0;
  classes += (rest.match(/\.[\w-]+/gu)?.length ?? 0) + (rest.match(/\[[^\]]*\]/gu)?.length ?? 0)
    + (rest.match(/(?<!:):(?!:)[\w-]+/gu)?.length ?? 0);
  types += (rest.match(/::[\w-]+/gu)?.length ?? 0) + (rest.match(/(?:^|[\s>+~])[a-z][\w-]*/giu)?.length ?? 0);
  return [ids, classes, types];
}

/** Whether `winner` beats `loser` in the cascade: more specific, or as specific and later. */
function outranks(winner: { selector: string; order: number }, loser: { selector: string; order: number }): boolean {
  const [a, b] = [specificity(winner.selector), specificity(loser.selector)];
  for (let index = 0; index < 3; index++) if (a[index] !== b[index]) return a[index] > b[index];
  return winner.order > loser.order;
}

describe("Run Tab strip stylesheet", () => {
  test("an inactive Run Tab is as wide as its label up to the Tab limit, and nothing caps it below that", () => {
    // #657 Q4: the strip scrolls rather than squeezing an inactive Run Tab,
    // which keeps "Run N" whole — a fixed 120px once cut "Run 12" beside an
    // error badge to "Run 1…".
    const inactive = ruleFor(".pane-local-tabs .workbench-tab.is-run:not(.is-active)");
    expect(declared(inactive.declarations, "flex")).toBe("0 0 auto");
    expect(declared(inactive.declarations, "max-width")).toBe("var(--tab-width-limit)");
    // Only the shared floor names a length for a Run Tab: nothing caps or fixes its width.
    const runRules = cssRules.filter((rule) => rule.selectors.some((selector) => selector.includes(".workbench-tab.is-run")));
    expect(runRules.length).toBeGreaterThanOrEqual(2);
    for (const rule of runRules) {
      for (const property of ["width", "max-width", "flex", "flex-basis"]) {
        expect(declared(rule.declarations, property) ?? "").not.toMatch(/\dpx/u);
      }
    }
    expect(declared(ruleFor(".pane-local-tabs .workbench-tab.is-run").declarations, "min-width"))
      .toBe("min(120px, var(--tab-width-limit))");
    // The name is the part that gives way, and only once the Tab meets its limit.
    const name = ruleFor(".workbench-tab__name");
    expect(declared(name.declarations, "flex")).toBe("1");
    expect(declared(name.declarations, "min-width")).toBe("0");
    expect(declared(name.declarations, "white-space")).toBe("nowrap");
    expect(declared(ruleFor(".workbench-tab").declarations, "--tab-width-limit")).toBe("clamp(80px, calc(100cqi - 120px), 320px)");
  });

  test("a disabled Close or Unpin outranks every rule that reveals the button", () => {
    const opacityRules = cssRules.flatMap((rule) => rule.selectors
      // Selectors whose subject is the button itself, not something inside it.
      .filter((selector) => /\.workbench-tab__close(?::[\w-]+(?:\([^)]*\))?)*$/u.test(selector))
      .map((selector) => ({ selector, order: rule.order, opacity: declared(rule.declarations, "opacity") }))
      .filter((entry) => entry.opacity !== undefined));
    const disabled = opacityRules.filter((entry) => entry.selector.endsWith(":disabled"));
    expect(disabled.map((entry) => entry.opacity)).toEqual([".42"]);
    const reveals = opacityRules.filter((entry) => entry.opacity === "1");
    expect(reveals.map((entry) => entry.selector)).toEqual([
      ".workbench-tab:hover .workbench-tab__close",
      ".workbench-tab:focus-within .workbench-tab__close",
      ".workbench-tab.is-active .workbench-tab__close",
      ".workbench-tab.is-pinned .workbench-tab__close",
    ]);
    for (const reveal of reveals) expect({ reveal: reveal.selector, outranked: outranks(disabled[0], reveal) })
      .toEqual({ reveal: reveal.selector, outranked: true });
  });
});
