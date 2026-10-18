import { beforeAll, describe, expect, test } from "bun:test";
import { act } from "react";
import { RunPage } from "../src/components/run/RunPage";
import { useVirtualWindow } from "../src/components/run/profile/ProfileGrid";
import {
  RUN_HEAD_STEPS,
  RUN_SQL_STEPS,
  RUN_TABS_STEPS,
  chooseGiveWaySteps,
} from "../src/components/run/runPageGiveWay";
import { preloadDeferredPresentations } from "../src/components/workbench/deferredPresentations";
import {
  FormatFrontendProvider,
  createCompleteFormatFrontendsForTest,
  createFixedFormatCapabilityStore,
} from "../src/formats/frontend";
import { I18nProvider } from "../src/i18n";
import type { QueryCaptureOutcomeV1, QueryRunExecution, RunRoute } from "../src/types";
import { mockPlanEvidence, mockRunMetrics, runEvidenceFor } from "./planEvidenceFixtures";
import { buttonNamed, mountReactDom } from "./reactDomFixture";
import { runExecution, sessionBinding } from "./sessionFixtures";
import { stylesheet } from "./stylesheet";
import { mockQueryRun } from "./tabularFixtures";
import { runTabBinding } from "./workspaceFixtures";

/*
 * The Run page's give-way (#651 layout E, #659 D1–D3 as #656 scenario 37
 * applies them to the Run page). happy-dom evaluates no container query and
 * lays nothing out, so the bands are locked here as stylesheet contracts, the
 * ladders' order and the crossings as DOM behaviour, and the geometry itself
 * by the real-browser regression in tests/browser/run-page-give-way.html.
 */

const capabilities = createFixedFormatCapabilityStore(createCompleteFormatFrontendsForTest());
beforeAll(preloadDeferredPresentations);
const ROWS: RunRoute = { root: "run", view: "results", part: "rows" };

/** Every `@container run-page (…)` block's rules for one exact condition, joined. */
function band(condition: string): string {
  const blocks = [...stylesheet.matchAll(/@container run-page ([^{]+) \{([\s\S]*?)\n\}/g)]
    .filter((block) => block[1].trim() === condition);
  expect(blocks.length).toBeGreaterThan(0);
  return blocks.map((block) => block[2]).join("\n");
}
/** A top-level rule's declarations, by its exact selector. */
function rule(selector: string): string {
  const escaped = selector.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
  const found = stylesheet.match(new RegExp(`(?:^|\\n|\\}\\s*)${escaped} \\{([^}]*)\\}`));
  expect(found).not.toBeNull();
  return found![1];
}
const visuallyHidden = /position: absolute; width: 1px; height: 1px; overflow: hidden; clip-path: inset\(50%\)/;

describe("the Run page's bands are the page's own", () => {
  test("576, 380, 320 and 300px of width and 240px of height decide, never the Window", () => {
    const conditions = [...stylesheet.matchAll(/@container run-page ([^{]+) \{/g)].map((match) => match[1].trim());
    expect(new Set(conditions)).toEqual(new Set([
      "(width < 576px)", "(height < 240px)", "(height < 240px) and (width < 576px)",
      "(width < 380px)", "(width < 320px)", "(width < 300px)", "(width < 760px)",
    ]));
    // The page is its own container and owns its insets (#659 Q5), as the editor page does.
    expect(rule(".run-page")).toContain("container: run-page / inline-size");
    expect(rule(".session-page-content:has(> * > .run-page)")).toContain("padding: 0");
    expect(rule(".session-page-content.is-fill .run-page")).toContain("container-type: size");
    // The 420px of #651's short page became the shared 576px (#659 D3).
    expect(stylesheet).not.toMatch(/@container run-page[^{]*420px/);
  });

  test("below 576px Cancel draws only its stop mark; nothing else gives way by width", () => {
    const narrow = band("(width < 576px)");
    expect(narrow).toMatch(new RegExp(`\\.run-page__actions\\.control-row > \\.run-cancel-button > span:last-child \\{ ${visuallyHidden.source}`));
    expect(narrow).toContain(".run-page__actions:has(> .run-cancel-button) { grid-template-columns: auto; }");
    expect(narrow).not.toContain("display: none");
    // The shared Workspace Pane rule must not hide Cancel's words at another width.
    expect(rule(".run-page__actions.control-row > button > span:last-child")).toContain("position: static");
    expect(stylesheet).not.toMatch(/\.run-page__edit-sql[^{]*\{[^}]*(?:display: none|position: absolute)/);
  });

  test("below 240px of height a page with evidence gives its head and SQL to the evidence, its actions beside the Tabs", () => {
    const short = band("(height < 240px)");
    expect(short).toContain('grid-template-areas: "tabs actions" "view view"');
    expect(short).toContain(".run-page__layout.has-evidence > :is(.run-page__head, .run-page__sql) { display: none; }");
    // A failed or canceled Run's reason scrolls, the view keeping the minimum page's height.
    expect(short).toMatch(/\.run-page__layout\.has-evidence\.has-outcome \{ overflow-y: auto; scroll-padding-top: 32px; grid-template-rows: auto auto minmax\(100px, 1fr\)/);
    expect(short).toMatch(/:is\(\.run-page__tabs, \.run-page__actions\) \{ position: sticky; top: -6px;/);
    // Each view keeps one compact toolbar row.
    expect(short).toContain(".run-page .run-view__toolbar { min-height: 26px;");
    expect(short).toMatch(/\.run-page \.profile-toolbar \{[^}]*flex-wrap: nowrap; overflow-x: auto;/);
    expect(short).toMatch(/\.run-page \.plan-pane__toolbar \{[^}]*flex-wrap: nowrap;[^}]*overflow-x: auto;/);
    expect(short).toMatch(new RegExp(`\\.run-page \\.plan-phase-tabs button small \\{ ${visuallyHidden.source}`));
  });

  test("the bands' floors: counts below 380px or a short page below 576px, marks below 300px", () => {
    expect(rule(".run-page__layout")).toContain("--run-page-give-way: none");
    expect(band("(height < 240px) and (width < 576px)")).toContain(".run-page__layout { --run-page-give-way: counts; }");
    expect(band("(width < 380px)")).toContain(".run-page__layout { --run-page-give-way: counts; }");
    expect(band("(width < 300px)")).toContain(".run-page__layout { --run-page-give-way: counts marks; }");
    // Below 320px the page's own insets and gaps narrow.
    expect(band("(width < 320px)")).toContain(".run-page .run-page__layout { --run-page-gap-x: 8px; padding-inline: 10px; }");
  });

  test("each step is a rule; facts leave the line but stay words, and the state's light never goes", () => {
    for (const step of new Set([...RUN_HEAD_STEPS, ...RUN_TABS_STEPS, ...RUN_SQL_STEPS])) {
      expect(stylesheet).toContain(`.run-page__layout[data-give-way~="${step}"]`);
    }
    const hidden = stylesheet.match(/\.run-page__layout\[data-give-way~="duration"\] \.run-page__status[\s\S]*?\{([^}]*)\}/)!;
    for (const selector of [
      '.run-page__layout[data-give-way~="capture"] .run-page__capture',
      '.run-page__layout[data-give-way~="state"] .run-page__state',
      '.run-page__layout[data-give-way~="name"] .run-page__title',
    ]) expect(hidden[0]).toContain(selector);
    expect(hidden[1]).toMatch(visuallyHidden);
    expect(rule('.run-page__layout[data-give-way~="sql"] .run-page__sql-label-short')).toContain("display: inline");
    expect(stylesheet).not.toMatch(/\.run-state-light[^{]*\{[^}]*(?:display: none|position: absolute)/);
    // The head never wraps, and no part of it shrinks into a clip.
    expect(rule(".run-page__head")).toMatch(/flex-wrap: nowrap;[^}]*overflow: hidden/);
    expect(rule(".run-page__head > *,\n.run-page__status > *")).toContain("flex: none");
  });

  test("a view never cuts: Profile keeps 240px and its inspector scrolls; Plan's toolbar follows its Pane", () => {
    expect(rule(".run-page .run-profile-view .run-view__surface > *")).toContain("min-height: 240px");
    expect(rule(".run-page .run-profile-view .run-view__surface")).toContain("overflow-y: auto");
    expect(rule(".run-page .profile-inspector")).toContain("overflow-y: auto");
    expect(rule(".run-page :is(.profile-toolbar, .profile-inspector__bar)")).toContain("overflow-x: auto");
    // One row needs about 1,040px; below 1,080px the phases and the controls take a row each.
    const plan = stylesheet.match(/@container plan-pane \(max-width: 1080px\) \{([\s\S]*?)\n\}/)?.[1] ?? "";
    expect(plan).toContain(".plan-pane__toolbar { flex-wrap: wrap;");
    expect(plan).toContain(".plan-pane__view-controls { flex: 0 1 auto; margin-left: auto; overflow-x: auto;");
    expect(stylesheet).not.toMatch(/@media \(max-width: 1180px\) \{[^}]*\.plan-pane__toolbar/);
    // Beside the phases the controls keep their width; the phases give the room first.
    expect(rule(".plan-pane__view-controls")).toContain("flex: 0 0 auto");
    const origin = stylesheet.match(/@container plan-pane \(max-width: 360px\) \{([\s\S]*?)\n\}/)?.[1] ?? "";
    expect(origin).toMatch(new RegExp(`\\.plan-pane__origin-label \\{ ${visuallyHidden.source}`));
    const map = stylesheet.match(/@container plan-map \(max-width: 410px\) \{([\s\S]*?)\n\}/)?.[1] ?? "";
    expect(map).toMatch(new RegExp(`\\.plan-map-path__title \\{ ${visuallyHidden.source}`));
  });

  test("a narrow Profile tree row drops whole, onto a hidden line, the id and repeat mark and then the share's percent", () => {
    expect(rule(".run-page .profile-tree__kind")).toBe(" flex-wrap: wrap; align-content: flex-start; max-height: 18px; row-gap: 18px; ");
    expect(rule(".run-page .profile-tree__reading > .profile-tree__share"))
      .toBe(" flex-wrap: wrap; align-content: flex-start; row-gap: 15px; overflow: hidden; ");
  });

  test("a strip that scrolls its controls fades the edge with more beyond it, where the engine can say so", () => {
    const strips = ".run-page :is(.plan-phase-tabs, .plan-pane__view-controls, .plan-pane__toolbar, .plan-pane__evidence-bar, .plan-map-path__nav ol, .profile-toolbar, .profile-inspector__bar)";
    expect(rule(strips)).toContain("scroll-padding-inline: 24px");
    const fade = stylesheet.match(/@supports \(animation-timeline: scroll\(self inline\)\) \{([\s\S]*?)\n\}/)?.[1] ?? "";
    expect(fade).toContain(strips);
    expect(fade).toContain("mask-image: linear-gradient(to right, transparent, #000 var(--run-strip-start), #000 calc(100% - var(--run-strip-end)), transparent)");
    expect(fade).toContain("animation-timeline: scroll(self inline)");
    // Only the content fades; the strip's border and padding stay whole.
    expect(fade).toContain("mask-clip: content-box, content-box, border-box;");
    expect(fade).toContain("mask-composite: add, exclude;");
    // No reading in a strip breaks a line; a Plan path's name ellipsizes in a box of its own.
    expect(rule(".run-page :is(.profile-toolbar, .profile-inspector__bar)")).toContain("white-space: nowrap");
    expect(rule(".plan-map-path__name")).toContain("text-overflow: ellipsis");
    expect(stylesheet).toContain("@property --run-strip-end { syntax: \"<length>\"; inherits: false; initial-value: 0px; }");
  });

  test("a failed Run's short page scrolls under one stuck row, keyboard focus clear of it", () => {
    const short = band("(height < 240px)");
    expect(short).toContain("scroll-padding-top: 32px");
    expect(short).toContain("box-shadow: calc(-1 * var(--run-page-gap-x)) 0 0 var(--surface-workbench)");
    // The head's inline padding holds the state light's halo, outside the measured line.
    expect(rule(".run-page__head")).toContain("margin-inline: -3px; padding-inline: 3px;");
  });
});

describe("the ladders", () => {
  test("the head gives way duration, capture, state, name, then Use this SQL; the Tabs counts, marks, then Use this SQL", () => {
    expect(RUN_HEAD_STEPS).toEqual(["duration", "capture", "state", "name", "use"]);
    expect(RUN_TABS_STEPS).toEqual(["counts", "marks", "use"]);
    expect(RUN_SQL_STEPS).toEqual(["sql"]);
  });

  test("a later step's room gives back the earlier steps that fit again, the latest first, never the floor", () => {
    const tried: string[] = [];
    // Only "c" makes the line fit; "a" and "b" were needed on the way but not after it.
    const steps = chooseGiveWaySteps(["a", "b", "c"], new Set(), (taken) => {
      tried.push(taken.join(" "));
      return taken.includes("c");
    });
    expect(steps).toEqual(["c"]);
    expect(tried).toEqual(["", "a", "a b", "a b c", "a c", "c"]);
    // A floor step is the band's: it is never given back.
    expect(chooseGiveWaySteps(["a", "b", "c"], new Set(["a"]), (taken) => taken.includes("c"))).toEqual(["a", "c"]);
    // A step that still matters stays.
    expect(chooseGiveWaySteps(["a", "b", "c"], new Set(), (taken) => taken.includes("c") && taken.includes("a"))).toEqual(["a", "c"]);
  });

  test("steps are taken from the band's floor, in order, only until the line fits", () => {
    const tried: string[] = [];
    const steps = chooseGiveWaySteps(RUN_TABS_STEPS, new Set(["counts"]), (taken) => {
      tried.push(taken.join(" "));
      return taken.includes("marks");
    });
    expect(steps).toEqual(["counts", "marks"]);
    expect(tried).toEqual(["counts", "counts marks"]);
    expect(chooseGiveWaySteps(RUN_HEAD_STEPS, new Set(["counts"]), () => true)).toEqual([]);
    // A line nothing fits takes every step; Edit SQL and the state's light are none of them.
    expect(chooseGiveWaySteps(RUN_HEAD_STEPS, new Set(), () => false)).toEqual(RUN_HEAD_STEPS);
  });
});

/** A ResizeObserver the test fires, standing in for a Pane crossing a band; it keeps what it watches. */
function resizeObservers() {
  const callbacks = new Set<() => void>();
  const observed: Element[] = [];
  class TestResizeObserver {
    private readonly fire: () => void;
    constructor(callback: ResizeObserverCallback) { this.fire = () => callback([], this as unknown as ResizeObserver); }
    observe(element: Element) { callbacks.add(this.fire); observed.push(element); }
    unobserve() {}
    disconnect() { callbacks.delete(this.fire); }
  }
  return { ResizeObserver: TestResizeObserver, observed, resize: () => act(async () => { for (const fire of callbacks) fire(); }) };
}

function page(execution: QueryRunExecution, { draft = "SELECT * FROM data", capture }: { draft?: string; capture?: QueryCaptureOutcomeV1 } = {}) {
  const evidence = capture ? runEvidenceFor(mockPlanEvidence, capture.outcome === "notKept" ? null : mockRunMetrics, capture) : null;
  const run = execution.state === "succeeded" ? { ...mockQueryRun, runId: execution.runId, ...(evidence ? { evidence } : {}) } : null;
  const session = sessionBinding({
    tab: runTabBinding(execution.runId, { execution, route: ROWS, displayOrdinal: execution.displayOrdinal }), route: ROWS,
    runSnapshot: run, runEvidence: evidence ?? run?.evidence ?? null, ui: { queryDraft: draft },
  });
  return <I18nProvider><FormatFrontendProvider store={capabilities}>
    <RunPage session={session} execution={execution} route={ROWS} onNavigate={() => {}} onSelectView={() => {}} />
  </FormatFrontendProvider></I18nProvider>;
}

test("the head's status keeps every fact it may give way in its words and its hover", async () => {
  const notKept: QueryCaptureOutcomeV1 = { outcome: "notKept", reason: "freezeFailed" };
  const dom = await mountReactDom(page(runExecution({ runId: mockQueryRun.runId, displayOrdinal: 1_234, durationMs: 1_840 }),
    { draft: "SELECT 2", capture: notKept }));
  try {
    const status = dom.container.querySelector<HTMLElement>(".run-page__status")!;
    expect(status.getAttribute("role")).toBe("status");
    expect(status.title).toBe("Run 1,234 · Succeeded · 1.84 s · metrics not kept");
    expect(status.textContent).toBe("Succeeded1.84 smetrics not kept");
    expect(dom.container.querySelector("h2.run-page__title")?.textContent).toBe("Run 1,234");
    // The actions carry the classes their steps and bands name.
    expect(buttonNamed(dom.container, "Use this SQL").classList.contains("run-page__use-sql")).toBe(true);
    expect(buttonNamed(dom.container, "Edit SQL").classList.contains("run-page__edit-sql")).toBe(true);
  } finally { await dom.dispose(); }
});

test("a pending Run's Cancel keeps its words as its name and ⌘. in its title, and its clock is the head's duration", async () => {
  const observers = resizeObservers();
  const dom = await mountReactDom(page(runExecution({ runId: "run-held", state: "running", durationMs: null, acceptedAtMillis: 0 })),
    { ResizeObserver: observers.ResizeObserver });
  try {
    // The clock gains a digit while the page keeps its size, so it is watched as well as the page.
    expect(observers.observed).toContain(dom.container.querySelector(".run-page__clock")!);
    expect(observers.observed).toContain(dom.container.querySelector(".run-page")!);
    const cancel = buttonNamed(dom.container, "Cancel query");
    expect(cancel.title).toBe("Cancel this Run (⌘.)");
    expect(cancel.getAttribute("aria-keyshortcuts")).toBe("Meta+.");
    expect(cancel.querySelector(".codicon-debug-stop")).not.toBeNull();
    expect(dom.container.querySelector(".run-page__head > .run-page__clock")?.getAttribute("aria-hidden")).toBe("true");
    expect(dom.container.querySelector<HTMLElement>(".run-page__status")!.title).toBe("Run 1 · Running");
  } finally { await dom.dispose(); }
});

test("the page takes its band's floor on its layout and follows its Pane across bands", async () => {
  const observers = resizeObservers();
  const dom = await mountReactDom(page(runExecution({ runId: mockQueryRun.runId }), { draft: "SELECT 2" }),
    { ResizeObserver: observers.ResizeObserver });
  try {
    const layout = dom.container.querySelector<HTMLElement>(".run-page__layout")!;
    expect(layout.dataset.giveWay).toBe("");
    layout.style.setProperty("--run-page-give-way", "counts marks");
    await observers.resize();
    expect(layout.dataset.giveWay).toBe("counts marks");
    layout.style.setProperty("--run-page-give-way", "none");
    await observers.resize();
    expect(layout.dataset.giveWay).toBe("");
  } finally { await dom.dispose(); }
});

test("metrics off reads SQL · metrics off, with its short label ready and its whole words in hover", async () => {
  const dom = await mountReactDom(page(runExecution({
    runId: mockQueryRun.runId, input: { sql: "SELECT * FROM data", captureProfile: { runtimeMetrics: "off" } },
  }), { capture: { outcome: "notCollected" } }));
  try {
    const label = dom.container.querySelector<HTMLElement>(".run-page__sql-label")!;
    expect(label.title).toBe("SQL · metrics off");
    expect(label.querySelector(".run-page__sql-label-full")?.textContent).toBe("SQL · metrics off");
    expect(label.querySelector(".run-page__sql-label-short")?.getAttribute("aria-hidden")).toBe("true");
    // Unfolding re-measures the line it changes: a floor declared since the
    // last fit is taken without the page changing size.
    const layout = dom.container.querySelector<HTMLElement>(".run-page__layout")!;
    layout.style.setProperty("--run-page-give-way", "sql");
    expect(layout.dataset.giveWay).toBe("");
    await dom.click(buttonNamed(dom.container, "Show SQL"));
    expect(dom.container.querySelector(".run-page__sql")?.classList.contains("is-open")).toBe(true);
    expect(layout.dataset.giveWay).toBe("sql");
  } finally { await dom.dispose(); }
});

test("Use this SQL leaving the page hands keyboard focus to Edit SQL beside it", async () => {
  const observers = resizeObservers();
  const dom = await mountReactDom(page(runExecution({ runId: mockQueryRun.runId }), { draft: "SELECT 2" }),
    { ResizeObserver: observers.ResizeObserver });
  try {
    const layout = dom.container.querySelector<HTMLElement>(".run-page__layout")!;
    buttonNamed(dom.container, "Use this SQL").focus();
    layout.style.setProperty("--run-page-give-way", "use");
    await observers.resize();
    expect(layout.dataset.giveWay).toBe("use");
    expect(document.activeElement).toBe(buttonNamed(dom.container, "Edit SQL"));
  } finally { await dom.dispose(); }
});

test("Profile's virtual window keeps one reveal while its Pane resizes, so a selection is not revealed again", async () => {
  const observers = resizeObservers();
  const reveals: Array<(index: number) => void> = [];
  function Probe() {
    const frame = useVirtualWindow(100, 44);
    reveals.push(frame.reveal);
    return <div ref={frame.ref} className="probe" />;
  }
  const dom = await mountReactDom(<Probe />, { ResizeObserver: observers.ResizeObserver });
  try {
    const element = dom.container.querySelector<HTMLElement>(".probe")!;
    let height = 300;
    Object.defineProperty(element, "clientHeight", { configurable: true, get: () => height });
    await observers.resize();
    const settled = reveals.at(-1);
    const renders = reveals.length;
    height = 260;
    await observers.resize();
    // The window drew again for its new height, with the same reveal: the
    // tree's effect that reveals its selection on `reveal` does not run again.
    expect(reveals.length).toBeGreaterThan(renders);
    expect(reveals.at(-1)).toBe(settled);
  } finally { await dom.dispose(); }
});

test("a narrow page folds Profile's inspector: one-line bar and label, a lower tree and reading", () => {
  const narrow = band("(width < 760px)");
  expect(narrow).toContain(".run-page .profile-operators { grid-template-rows: minmax(96px, 34%) minmax(0, 1fr); }");
  expect(narrow).toContain(".run-page .profile-operators__tree > .profile-toolbar { flex-wrap: nowrap; }");
  expect(narrow).toContain(".run-page .profile-inspector__bar { flex-wrap: nowrap; }");
  expect(narrow).toContain(".run-page .profile-inspector__label:not(:focus) { padding-block: 4px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }");
  expect(narrow).toContain(".run-page .profile-drawer--inspector { max-height: 30%; }");
  // The heat cells' ring goes round the scroller that shows them, at any
  // scroll position and over no sticky head; the grid, laid out whole, draws none.
  expect(rule(".profile-heat__scroll:has(> .profile-heat__grid:focus-visible)"))
    .toContain("outline: 2px solid var(--focus-ring); outline-offset: 1px;");
  expect(rule(".profile-heat__grid")).toContain("outline: 0");
  expect(stylesheet).not.toMatch(/\.profile-heat__grid:focus-visible(?:::after)?\s*\{/u);
});
