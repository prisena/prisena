import { describe, expect, test } from "bun:test";
import { act } from "react";
import { I18nProvider } from "../src/i18n";
import { QueryEditor } from "../src/components/query/QueryViews";
import { RUN_LINE_STEPS, chooseRunLineSteps } from "../src/components/query/editorGiveWay";
import type { WorkbenchFailure, RunRecord, SessionQueryState } from "../src/types";
import { buttonNamed, mountReactDom } from "./reactDomFixture";
import { sessionQuery } from "./sessionFixtures";
import { stylesheet } from "./stylesheet";

/*
 * The editor page's give-way (#659, and the review of #669). happy-dom
 * evaluates no container query, sticky position or layout, so the bands are
 * locked here as stylesheet contracts, the order and the crossings as DOM
 * behaviour, and the geometry itself by the real-browser regression in
 * tests/browser/query-editor-give-way.html.
 */

const run: RunRecord = {
  runId: "run-7", displayOrdinal: 7, state: "succeeded", tabId: "tab-7", durationMs: 25,
  closedSequence: null,
  input: { sql: "SELECT 1", captureProfile: { runtimeMetrics: "collect" } },
};
const refusal: WorkbenchFailure = {
  code: "queryPlanningFailed", subject: "sql", detailOmitted: false,
  message: "The Worker Job failed: queryPlanningFailed (sql)",
  diagnostic: { stage: "planning", message: "original engine leaf\n<verbatim SQL detail>", truncated: true },
};

function editor(query: SessionQueryState, actions: {
  useSql?(runId: string): void;
  cancel?(): void;
  metrics?(choice: "collect" | "off"): void;
  goTo?(runId: string): void;
} = {}) {
  return <I18nProvider><QueryEditor sessionId="responsive-query" sql="SELECT 2" query={query}
    sourceName="a source name that must remain available.parquet"
    completion={{ fields: ["source_column"], tables: [{ name: "retained_metadata", columns: ["metadata_column"] }] }}
    onSqlChange={() => {}} onRun={async () => {}} onGoToRun={actions.goTo ?? (() => {})}
    onUseRunSql={actions.useSql} onCancel={actions.cancel} onRuntimeMetrics={actions.metrics}
  /></I18nProvider>;
}

/** A ResizeObserver the test fires, standing in for a Pane crossing a band. */
function resizeObservers() {
  const callbacks = new Set<() => void>();
  class TestResizeObserver {
    private readonly fire: () => void;
    constructor(callback: ResizeObserverCallback) { this.fire = () => callback([], this as unknown as ResizeObserver); }
    observe() { callbacks.add(this.fire); }
    unobserve() {}
    disconnect() { callbacks.delete(this.fire); }
  }
  return { ResizeObserver: TestResizeObserver, resize: () => act(async () => { for (const fire of callbacks) fire(); }) };
}

/** One `@container query-editor (…)` block's rules, by its exact condition. */
function band(condition: string): string {
  const blocks = [...stylesheet.matchAll(/@container query-editor ([^{]+) \{([\s\S]*?)\n\}/g)]
    .filter((block) => block[1].trim() === condition);
  expect(blocks).toHaveLength(1);
  return blocks[0][2];
}
/** A top-level rule's declarations, by its exact selector. */
function rule(selector: string): string {
  const escaped = selector.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
  const found = stylesheet.match(new RegExp(`(?:^|\\n|\\}\\s*)${escaped} \\{([^}]*)\\}`));
  expect(found).not.toBeNull();
  return found![1];
}
const visuallyHidden = /position: absolute; width: 1px; height: 1px; overflow: hidden; clip-path: inset\(50%\)/;

describe("the editor page's bands are the page's own", () => {
  test("only 576px and 320px of width and 240px of height decide anything", () => {
    const conditions = [...stylesheet.matchAll(/@container query-editor ([^{]+) \{/g)].map((match) => match[1].trim());
    expect(new Set(conditions)).toEqual(new Set([
      "(width < 576px)", "(width < 576px) or (height < 240px)", "(width < 320px)", "(height < 240px)",
    ]));
    // The page is its own size container (#659 Q5), never the Window.
    expect(rule(".query-editor-page")).toContain("container: query-editor / size");
  });

  test("below 576px the binding summary goes, Run and Cancel become their marks, and the run line starts from its floor", () => {
    const narrow = band("(width < 576px)");
    expect(narrow).toContain(".query-run-line { --query-run-line-give-way: duration name sql; }");
    expect(narrow).toContain(".query-editor-binding__summary { display: none; }");
    // The words stay the buttons' accessible names: clipped, never display: none.
    expect(narrow).toMatch(/\.query-editor-actions\.control-row > button > span:last-child \{ position: absolute; width: 1px; height: 1px; overflow: hidden; clip-path: inset\(50%\); \}/);
    // Run, Cancel and the metrics checkbox never give way (#659 Q2).
    expect(narrow).not.toMatch(/\.query-metrics-check \{[^}]*display: none/);
    expect(narrow).not.toMatch(/\.query-editor-actions[^{]*\{[^}]*display: none/);
    // A narrow page's refusal takes the run line (#659 Q3), as a short one's does.
    expect(band("(width < 576px) or (height < 240px)")).toContain(".query-editor-panel { --query-refusal-form: compact; }");
  });

  test("below 320px the heading leaves the header but not the page, Metrics is short and Runs keeps its count", () => {
    const narrowest = band("(width < 320px)");
    expect(narrowest).toContain(".query-run-line { --query-run-line-give-way: duration name sql runs; }");
    expect(narrowest).toMatch(new RegExp(`\\.query-editor-panel > \\.panel__header > \\.panel__heading \\{ ${visuallyHidden.source}`));
    expect(narrowest).not.toMatch(/\.panel__heading[^{]*\{[^}]*display: none/);
    expect(narrowest).toContain(".query-metrics-check__full { display: none; }");
    expect(narrowest).toContain(".query-metrics-check__short { display: inline; }");
    // The Runs label gives way to its count, never the count with it.
    expect(rule('.query-run-line[data-give-way~="runs"] .query-runs-menu__count')).toContain("display: inline");
  });

  test("below 240px of height SQL keeps three 16px lines in 48px before the page may scroll", () => {
    const short = band("(height < 240px)");
    expect(short).toContain(".query-editor-panel .sql-editor { min-height: 50px; }");
    expect(short).toContain("grid-template-rows: [refusal] auto [editor] minmax(50px, 1fr) [error] auto [run] auto");
    expect(short).toContain(".query-editor-panel .sql-editor .cm-content { padding-block: 0; line-height: 16px; }");
    expect(short).toContain(".query-editor-page__content { padding: 10px; }");
  });

  test("the run line's steps are each a rule, and none of them is the state", () => {
    expect(RUN_LINE_STEPS).toEqual(["help", "duration", "name", "sql", "runs", "go", "count", "identity"]);
    for (const step of RUN_LINE_STEPS) expect(stylesheet).toContain(`.query-run-line[data-give-way~="${step}"]`);
    expect(rule(".query-run-line")).toContain("--query-run-line-give-way: none");
    // What leaves the line stays its words: a live region still names its Run.
    const hidden = stylesheet.match(/\.query-run-line\[data-give-way~="help"\][\s\S]*?\{([^}]*)\}/)!;
    expect(hidden[0]).toContain('.query-run-line[data-give-way~="duration"] .query-run-line__status > .run-status-fact');
    expect(hidden[0]).toContain('.query-run-line[data-give-way~="name"]:has(> .query-run-line__go) .query-run-line__name');
    expect(hidden[0]).toContain('.query-run-line[data-give-way~="identity"] .query-run-line__name');
    expect(hidden[0]).toContain('.query-run-line[data-give-way~="go"] .query-run-line__go-label');
    expect(hidden[1]).toMatch(visuallyHidden);
    expect(stylesheet).not.toMatch(/\.query-run-line__state[^{]*\{[^}]*(?:display: none|position: absolute|text-overflow: ellipsis)/);
    // Nothing in the line shrinks into a clip; each part shows whole or gives way.
    expect(rule(".query-run-line__idle > *,\n.query-run-line__status > *")).toContain("flex: none");
  });

  test("the steps are taken from the band's floor, in order, only until the line fits", () => {
    const tried: string[] = [];
    const steps = chooseRunLineSteps(new Set(["duration", "name", "sql"]), (taken) => {
      tried.push(taken.join(" "));
      return taken.includes("go");
    });
    expect(steps).toEqual(["help", "duration", "name", "sql", "runs", "go"]);
    expect(tried).toEqual([
      "duration name sql", "help duration name sql", "help duration name sql runs", "help duration name sql runs go",
    ]);
    expect(chooseRunLineSteps(new Set(), () => true)).toEqual([]);
    // Even a line nothing fits takes every step, and still keeps its state.
    expect(chooseRunLineSteps(new Set(), () => false)).toEqual(RUN_LINE_STEPS);
  });

  test("the header with Run stays in view first, popovers fit beside their triggers, and the binding takes free space", () => {
    expect(rule(".query-editor-panel > .panel__header")).toMatch(/position: sticky; top: 0; z-index: 400;[^}]*background: var\(--surface-workbench\)/);
    const popovers = rule(".query-run-sql-popover,\n.query-runs-menu,\n.query-binding-popover,\n.query-refusal-popover");
    expect(popovers).toContain("max-width: var(--radix-popover-content-available-width");
    expect(popovers).toContain("max-height: var(--radix-popover-content-available-height");
    expect(popovers).toContain("overflow: auto");
    expect(rule(".query-runs-menu")).toContain("max-height: min(420px, var(--radix-popover-content-available-height");
    expect(rule(".query-run-sql-popover__code")).toContain("min-height: 0");
    expect(rule(".query-editor-binding__summary")).not.toContain("max-width");
  });

  test("a narrow Runs menu stacks each row's SQL under its facts, and keyboard focus shows a row's whole line", () => {
    const stacked = stylesheet.match(/@container query-runs-menu \(width < 560px\) \{([\s\S]*?)\n\}/)?.[1] ?? "";
    expect(stacked).toContain('grid-template-areas: "run actions" "sql sql"');
    expect(rule(".query-runs-menu__run")).toContain("flex-wrap: wrap");
    expect(rule(".query-runs-menu__row:has(:focus-visible) .query-runs-menu__sql")).toContain("white-space: pre-wrap");
  });

  test("a compact refusal is the page's attribute, and a lost Session's editor takes the rest of a tall Pane", () => {
    expect(rule(".query-refusal__details")).toContain("display: none");
    expect(rule('.query-editor-page[data-refusal="compact"] .query-refusal__details')).toContain("display: inline-flex");
    expect(rule('.query-editor-page[data-refusal="compact"] .query-refusal')).toContain("grid-row: run");
    expect(rule(".session-page-content.is-fill:has(> .session-lost):has(.query-editor-page)"))
      .toContain("grid-template-rows: auto minmax(147px, 1fr)");
    expect(stylesheet).not.toContain(".session-lost__evidence:has(.query-editor-page)");
  });
});

test("compact labels keep the full metrics and changed-SQL names and the original SQL action", async () => {
  const used: string[] = [];
  const metrics: string[] = [];
  const dom = await mountReactDom(editor(sessionQuery({ runs: [run] }), {
    useSql: (id) => used.push(id), metrics: (choice) => metrics.push(choice),
  }));
  try {
    const checkbox = dom.container.querySelector<HTMLInputElement>('input[type="checkbox"]')!;
    expect(checkbox.getAttribute("aria-label")).toBe("Collect metrics");
    expect(dom.container.querySelector(".query-metrics-check__short")?.textContent).toBe("Metrics");
    await dom.click(checkbox);
    expect(metrics).toEqual(["off"]);

    const changed = buttonNamed(dom.container, "SQL changed since Run 7");
    expect(changed.title).toBe("SQL changed since Run 7");
    expect(buttonNamed(dom.container, "Runs (1)").getAttribute("aria-label")).toBe("Runs (1)");
    await dom.click(changed);
    const dialog = document.querySelector('[role="dialog"][aria-label="Run 7\'s SQL"]')!;
    expect(dialog.textContent).toContain("Run 7 ran this SQL");
    expect(dialog.querySelector("code")?.textContent).toBe("SELECT 1");
    await dom.click(buttonNamed(dialog, "Use this SQL"));
    expect(used).toEqual(["run-7"]);
  } finally { await dom.dispose(); }
});

test("binding help retains the full source and metadata tables when the explanatory row gives up its space", async () => {
  const dom = await mountReactDom(editor(sessionQuery()));
  try {
    const help = buttonNamed(dom.container, "Query table bindings");
    expect(help.getAttribute("aria-description")).toContain("a source name that must remain available.parquet");
    expect(help.getAttribute("aria-description")).toContain("retained_metadata");
    await dom.click(help);
    const dialog = document.querySelector('[role="dialog"][aria-label="Query table bindings"]')!;
    expect(dialog.querySelector('[role="note"]')?.getAttribute("aria-label")).toContain("retained_metadata");
    expect(dialog.textContent).toContain("a source name that must remain available.parquet");
    expect(dialog.querySelector('[data-query-tables="retained_metadata"]')?.textContent).toBe("retained_metadata");
  } finally { await dom.dispose(); }
});

test("the status names its Run whether or not Go to Run N carries the name, and Go and Runs keep their words", async () => {
  const dom = await mountReactDom(editor(sessionQuery({ runs: [{ ...run, displayOrdinal: 1_234 }] })));
  try {
    const status = () => dom.container.querySelector('.query-run-line [role="status"]')!;
    // The name is in the live region's words even where the line shows only the state.
    expect(status().textContent).toBe("Run 1,234Succeeded25 ms");
    expect(status().getAttribute("title")).toBe("Run 1,234 · Succeeded · 25 ms");
    const go = buttonNamed(dom.container, "Go to Run 1,234");
    expect(go.title).toBe("Go to Run 1,234");
    // Its mark is drawn only once its words give way; the words stay its name.
    expect(go.querySelector(".workbench-icon")).not.toBeNull();
    expect(go.querySelector(".query-run-line__go-label")?.textContent).toBe("Go to Run 1,234");
    expect(dom.container.querySelector(".query-runs-menu__count")?.textContent).toBe("1");

    // Its Tab closed, nothing else carries the name, and the status still does.
    await dom.update(editor(sessionQuery({ runs: [{ ...run, displayOrdinal: 1_234, tabId: null, state: "running", durationMs: null }] })));
    expect(dom.container.querySelector(".query-run-line__go")).toBeNull();
    expect(status().textContent).toBe("Run 1,234Running");
    expect(status().getAttribute("title")).toBe("Run 1,234 · Running");
  } finally { await dom.dispose(); }
});

test("an idle line keeps No Run yet apart from the clause it gives up first", async () => {
  const dom = await mountReactDom(editor(sessionQuery()));
  try {
    const idle = dom.container.querySelector(".query-run-line__idle")!;
    expect(idle.firstElementChild?.textContent).toBe("No Run yet");
    expect(idle.querySelector(".query-run-line__idle-help")?.textContent).toBe("· Run opens each Run on its own page");
  } finally { await dom.dispose(); }
});

test("Cancel draws the stop mark rather than Close, and keeps its words as its name", async () => {
  const dom = await mountReactDom(editor(sessionQuery({ runs: [{ ...run, state: "running", durationMs: null }] }), { cancel() {} }));
  try {
    const cancel = buttonNamed(dom.container, "Cancel query");
    expect(cancel.title).toBe("Cancel this Run (⌘.)");
    expect(cancel.querySelector(".codicon-debug-stop")).not.toBeNull();
    expect(cancel.querySelector(".codicon-close")).toBeNull();
  } finally { await dom.dispose(); }
});

test("a refusal's details follow the SQL in the reading order, announce once and title only the compact form", async () => {
  const observers = resizeObservers();
  const dom = await mountReactDom(editor(sessionQuery({ runs: [run], refusal })), { ResizeObserver: observers.ResizeObserver });
  try {
    const page = dom.container.querySelector<HTMLElement>(".query-editor-page")!;
    const alert = dom.container.querySelector<HTMLElement>(".query-refusal")!;
    const trigger = buttonNamed(dom.container, "Failure details");
    const sql = dom.container.querySelector(".sql-editor")!;
    // On the page the compact button sits after the SQL, beside the run line.
    expect(sql.compareDocumentPosition(trigger) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
    expect(trigger.compareDocumentPosition(dom.container.querySelector(".query-run-line")!) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
    expect(page.dataset.refusal).toBe("full");
    // The full alert shows everything; it needs no tooltip over itself.
    expect(alert.getAttribute("title")).toBeNull();
    expect(dom.container.querySelectorAll('[role="alert"]')).toHaveLength(1);

    dom.container.querySelector<HTMLElement>(".query-editor-panel")!.style.setProperty("--query-refusal-form", "compact");
    await observers.resize();
    expect(page.dataset.refusal).toBe("compact");
    expect(alert.getAttribute("title")).toBe("This SQL could not be planned.\noriginal engine leaf\n<verbatim SQL detail>");
    expect(trigger.title).toBe("This SQL could not be planned.\noriginal engine leaf\n<verbatim SQL detail>");

    await dom.click(trigger);
    const dialog = document.querySelector('[role="dialog"][aria-label="Failure details"]')!;
    expect(dialog.querySelector("pre")?.textContent).toBe("original engine leaf\n<verbatim SQL detail>");
    expect(dialog.textContent).toContain("[Diagnostic truncated]");
    expect(dialog.textContent).toContain("retained_metadata");
    // Its copy only shows what the page's one alert already said.
    expect(document.querySelectorAll('[role="alert"]')).toHaveLength(1);
    expect(dialog.querySelector('[role="alert"]')).toBeNull();
    expect(alert.closest("[aria-hidden]")).toBeNull();
  } finally { await dom.dispose(); }
});

test("crossing a band keeps keyboard focus on whichever of the refusal's two controls is drawn", async () => {
  const observers = resizeObservers();
  const dom = await mountReactDom(editor(sessionQuery({ runs: [run], refusal })), { ResizeObserver: observers.ResizeObserver });
  try {
    const panel = dom.container.querySelector<HTMLElement>(".query-editor-panel")!;
    const summary = dom.container.querySelector<HTMLElement>(".query-refusal .failure-details > summary")!;
    const trigger = buttonNamed(dom.container, "Failure details");
    const narrow = async (compact: boolean) => {
      panel.style.setProperty("--query-refusal-form", compact ? "compact" : "full");
      await observers.resize();
    };
    summary.focus();
    await narrow(true);
    expect(document.activeElement).toBe(trigger);
    await narrow(false);
    expect(document.activeElement).toBe(summary);

    // Focus a crossing hid first drops to the document; it still comes back.
    await narrow(true);
    trigger.blur();
    await narrow(false);
    expect(document.activeElement).toBe(document.body);

    // Open details lose their button when the page widens: they close, and
    // the full alert, drawn and announced as before, takes the focus.
    await narrow(true);
    await dom.click(trigger);
    expect(document.querySelector('[role="dialog"][aria-label="Failure details"]')).not.toBeNull();
    await narrow(false);
    expect(document.querySelector('[role="dialog"][aria-label="Failure details"]')).toBeNull();
    expect(document.activeElement).toBe(summary);
    expect(dom.container.querySelector(".query-refusal")!.closest("[aria-hidden]")).toBeNull();
  } finally { await dom.dispose(); }
});

test("a refusal without Failure details gives the focus to the alert itself, and acceptance restores the Current Run", async () => {
  const plain: WorkbenchFailure = { message: "The Worker's queue is full.", code: null, subject: null, detailOmitted: false };
  const observers = resizeObservers();
  const dom = await mountReactDom(editor(sessionQuery({ runs: [run], refusal: plain })), { ResizeObserver: observers.ResizeObserver });
  try {
    const panel = dom.container.querySelector<HTMLElement>(".query-editor-panel")!;
    panel.style.setProperty("--query-refusal-form", "compact");
    await observers.resize();
    buttonNamed(dom.container, "Failure details").focus();
    panel.style.setProperty("--query-refusal-form", "full");
    await observers.resize();
    expect(document.activeElement).toBe(dom.container.querySelector(".query-refusal"));

    await dom.update(editor(sessionQuery({ runs: [{ ...run, state: "queued", durationMs: null }] }), { cancel() {} }));
    expect(dom.container.querySelector(".query-refusal")).toBeNull();
    expect(dom.container.querySelector<HTMLElement>(".query-editor-page")!.dataset.refusal).toBeUndefined();
    expect(dom.container.querySelector('[role="status"]')?.textContent).toContain("Queued");
    expect(buttonNamed(dom.container, "Cancel query").title).toBe("Cancel this Run (⌘.)");
    expect(buttonNamed(dom.container, "Cancel query").getAttribute("aria-keyshortcuts")).toBe("Meta+.");
  } finally { await dom.dispose(); }
});
