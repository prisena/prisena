// Development-only real-browser regression for the Run page's give-way
// (#651 layout E, #659 D1–D3, #656 scenario 37). Run through Vite at
// /tests/browser/run-page-give-way.html; never imported by the application or
// emitted by its build. Container queries, ResizeObserver and layout are real
// here, which happy-dom's are not. The Run is the Browser Mock's recording,
// decoded as a native claim decodes it; its states are illustrative.
import { flushSync } from "react-dom";
import { createRoot } from "react-dom/client";
import "@vscode/codicons/dist/codicon.css";
import "../../src/styles.css";
import { browserMockDocumentOverview, browserMockDocumentQueryRun, browserMockRecordedQuery } from "../../src/api/browserMockDocuments";
import { RunPage } from "../../src/components/run/RunPage";
import { RUN_HEAD_STEPS, RUN_TABS_STEPS } from "../../src/components/run/runPageGiveWay";
import { preloadDeferredPresentations } from "../../src/components/workbench/deferredPresentations";
import {
  createCompleteFormatFrontendsForTest,
  createFixedFormatCapabilityStore,
  FormatFrontendProvider,
} from "../../src/formats/frontend";
import { I18nProvider } from "../../src/i18n";
import type {
  DocumentOverview,
  InspectionSessionBinding,
  InspectionTabBinding,
  QueryCaptureOutcomeV1,
  QueryFailure,
  QueryRun,
  QueryRunExecution,
  RunEvidence,
  RunRoute,
  RunState,
  RunView,
  SessionActions,
} from "../../src/types";
import { offeredRunAddresses } from "../../src/workbench/runPages";

const report = document.querySelector<HTMLPreElement>("#report")!;
const fixture = document.querySelector<HTMLDivElement>("#fixture")!;
const params = new URLSearchParams(location.search);
document.documentElement.dataset.theme = params.get("theme") === "dark" ? "dark" : "light";
document.documentElement.style.colorScheme = document.documentElement.dataset.theme;

const overview: DocumentOverview = await browserMockDocumentOverview("parquetFile");
const recorded = await browserMockRecordedQuery("parquetFile");
if (recorded === null) throw new Error("The Browser Mock records no Query to replay");
const collected = await browserMockDocumentQueryRun(overview, {
  runId: "give-way-run", sql: recorded.sql, durationMs: 1_840, captureProfile: { runtimeMetrics: "collect" },
});
const metricsOff = await browserMockDocumentQueryRun(overview, {
  runId: "give-way-run", sql: recorded.sql, durationMs: 1_840, captureProfile: { runtimeMetrics: "off" },
});
await preloadDeferredPresentations();
const store = createFixedFormatCapabilityStore(createCompleteFormatFrontendsForTest());
const producer = overview.worker ?? null;

const PLANNING: QueryFailure = {
  message: "The Worker Job failed: queryPlanningFailed (sql)", code: "queryPlanningFailed", subject: "sql",
  detailOmitted: false,
  diagnostic: { stage: "planning", message: "Error during planning: table 'datum' not found", truncated: false },
};
const NOT_KEPT: QueryCaptureOutcomeV1 = {
  outcome: "notKept", reason: "exceedsBudget", budget: "runMetrics", budgetMib: 64, atLeastObservations: 1_048_577,
};

/** One Run page to draw: its Run's state and evidence, its view, and the Pane's size. */
interface Variant {
  readonly key: string;
  readonly state: RunState;
  readonly ordinal: number;
  /** The editor holds other SQL, so Use this SQL shows. */
  readonly differs: boolean;
  /** What its evidence says of its metrics; `null` for a Run that left no evidence. */
  readonly capture: "complete" | "partial" | "notKept" | "off" | null;
  readonly cancelRequested?: boolean;
}

const VARIANTS: readonly Variant[] = [
  { key: "succeeded", state: "succeeded", ordinal: 1, differs: false, capture: "complete" },
  { key: "succeeded-use", state: "succeeded", ordinal: 3, differs: true, capture: "complete" },
  { key: "not-kept-use", state: "succeeded", ordinal: 1_234, differs: true, capture: "notKept" },
  { key: "off-use", state: "succeeded", ordinal: 12, differs: true, capture: "off" },
  { key: "running-use", state: "running", ordinal: 1_234, differs: true, capture: null },
  { key: "queued", state: "queued", ordinal: 7, differs: false, capture: null },
  { key: "cancel-requested", state: "running", ordinal: 8, differs: true, capture: null, cancelRequested: true },
  { key: "failed-use", state: "failed", ordinal: 1_234, differs: true, capture: null },
  { key: "failed-partial", state: "failed", ordinal: 1_234, differs: true, capture: "partial" },
  { key: "canceled", state: "canceled", ordinal: 5, differs: true, capture: null },
  { key: "canceled-partial", state: "canceled", ordinal: 1_234, differs: true, capture: "partial" },
];

function evidenceOf(variant: Variant): { run: QueryRun | null; evidence: RunEvidence | null } {
  if (variant.capture === null) return { run: null, evidence: null };
  const base = variant.capture === "off" ? metricsOff : collected;
  const evidence: RunEvidence = variant.capture === "notKept"
    ? { ...base.evidence, capture: NOT_KEPT, metrics: null }
    : variant.capture === "partial" ? { ...base.evidence, capture: { outcome: "partial" } }
    : base.evidence;
  if (variant.state !== "succeeded") return { run: null, evidence };
  return { run: { ...base, runId: runIdOf(variant), evidence }, evidence };
}

const runIdOf = (variant: Variant) => `run-${variant.key}`;
const noop = () => {};
const actions = (variant: Variant): SessionActions => new Proxy({}, {
  get(_target, name) {
    if (name === "cancelQuery") return variant.state === "queued" || variant.state === "running" ? async () => {} : undefined;
    return noop;
  },
}) as SessionActions;

/** A view of the page, and for Profile which of its two. */
type Shown = RunView | "observations";

function binding(variant: Variant, shown: Shown): { session: InspectionSessionBinding; execution: QueryRunExecution; route: RunRoute } {
  const { run, evidence } = evidenceOf(variant);
  const route: RunRoute = shown === "results" ? { root: "run", view: shown, part: "rows" }
    : shown === "plan" ? { root: "run", view: shown, phase: "physical.executed" }
    : { root: "run", view: "profile", part: shown === "observations" ? "observations" : "operators" };
  const execution: QueryRunExecution = {
    runId: runIdOf(variant), displayOrdinal: variant.ordinal, state: variant.state, attemptId: `attempt-${variant.key}`,
    acceptedAtMillis: variant.state === "queued" || variant.state === "running" ? performance.now() - 83_000 : null,
    durationMs: variant.state === "queued" || variant.state === "running" ? null : 1_840,
    failure: variant.state === "failed" ? PLANNING : null,
    cancelRequested: variant.cancelRequested,
    input: { sql: recorded!.sql, captureProfile: { runtimeMetrics: variant.capture === "off" ? "off" : "collect" } },
  };
  const tab: Extract<InspectionTabBinding, { kind: "run" }> = {
    sessionId: overview.sessionId, targetKind: overview.targetKind, sourceName: overview.sourceName,
    sourcePath: overview.sourcePath, sourceRevision: overview.sourceRevision, fileSize: overview.fileSize,
    modifiedAt: overview.modifiedAt, openedAt: overview.modifiedAt, duplicateOrdinal: 1,
    presentation: { state: "live" }, resourceReport: "notReported", hasError: false, closing: false,
    tabId: `tab-${variant.key}`, kind: "run", route, runId: execution.runId, displayOrdinal: variant.ordinal,
    pinned: false, execution, producer, closeHeld: false,
  };
  const session: InspectionSessionBinding = {
    tab, route,
    document: { overview, pages: {}, descriptors: {}, outline: {}, rows: {}, preview: null },
    runSnapshot: run, runEvidence: evidence, runExecution: execution,
    runAddresses: offeredRunAddresses(run, evidence), producer,
    query: { runtimeMetrics: "collect", submitting: false, cancelRequested: false, refusal: null, currentRun: null, runs: [], openRunTabs: [] },
    ui: { queryDraft: variant.differs ? "SELECT 2" : recorded!.sql, busy: null, error: null, errorCategory: null },
    actions: actions(variant),
  };
  return { session, execution, route };
}

interface Size { readonly width: number; readonly height: number }
/** The page sizes scenario 37 names and each band's edges. */
const SIZES: readonly Size[] = [
  { width: 342, height: 147 }, // the 400×270 Window's page
  { width: 278, height: 557 }, // 980×680 with both Side Bars open
  { width: 218, height: 420 }, // the narrowest Editor Group
  { width: 240, height: 480 }, { width: 260, height: 480 }, { width: 300, height: 500 }, { width: 320, height: 520 },
  { width: 379, height: 420 }, { width: 380, height: 420 }, { width: 420, height: 420 },
  { width: 575, height: 420 }, { width: 576, height: 420 },
  { width: 278, height: 200 }, { width: 575, height: 239 }, { width: 576, height: 239 }, { width: 700, height: 200 },
  { width: 900, height: 600 }, { width: 1382, height: 777 },
];

function Pane({ variant, view, size }: { variant: Variant; view: Shown; size: Size }) {
  const { session, execution, route } = binding(variant, view);
  const fill = session.runAddresses?.delivered === true;
  return (
    <figure className="fixture-pane" data-case={`${size.width}x${size.height}`} style={{ width: size.width, height: size.height, margin: 0 }}>
      <div className={`session-page-scroll is-${fill ? "fill" : "flow"}`}>
        <div className={`session-page-content is-${fill ? "fill" : "flow"}`}>
          <div>
            <RunPage session={session} execution={execution} route={route} onNavigate={noop} onSelectView={noop} />
          </div>
        </div>
      </div>
      <figcaption>{size.width}×{size.height}</figcaption>
    </figure>
  );
}

const root = createRoot(fixture);
const frame = () => new Promise<void>((resolve) => requestAnimationFrame(() => resolve()));
const settle = async () => { await frame(); await frame(); await frame(); };
function show(variant: Variant, view: Shown, sizes: readonly Size[]) {
  flushSync(() => root.render(
    <I18nProvider>
      <FormatFrontendProvider store={store}>
        {sizes.map((size) => <Pane key={`${variant.key}/${view}/${size.width}x${size.height}`} variant={variant} view={view} size={size} />)}
      </FormatFrontendProvider>
    </I18nProvider>,
  ));
}

/* ---- Measures ------------------------------------------------------------ */

const accessibleOnly = (element: Element) => {
  const style = getComputedStyle(element);
  return style.position === "absolute" && (style.clipPath.startsWith("inset(50%") || (element.getBoundingClientRect().width <= 1.5));
};
/** Drawn: not hidden, not kept only for assistive technology, and with a box. */
function drawn(element: Element, within: Element): boolean {
  for (let node: Element | null = element; node && node !== within.parentElement; node = node.parentElement) {
    const style = getComputedStyle(node);
    if (style.display === "none" || style.visibility === "hidden" || accessibleOnly(node)) return false;
  }
  const box = element.getBoundingClientRect();
  return box.width > 0.5 && box.height > 0.5;
}
const describe = (element: Element) => `${element.tagName.toLowerCase()}.${String(element.className).trim().split(/\s+/).slice(0, 2).join(".")}`;

/** The page's own lines: each holds one row at every size. */
const LINES = [".run-page__head", ".run-page__actions", ".run-page__tabs", ".run-page__sql-head", ".run-view__toolbar"];
/** A view's own toolbars: one compact row on a short page; elsewhere their rows are their own. */
const SHORT_LINES = [".profile-toolbar", ".plan-pane__toolbar"];
/** Chrome inside a view: whole, never cut, its text never broken. */
const INNER = [".plan-map-controls", ".profile-inspector__head", ".profile-inspector__bar"];
/** Chrome whose prose may take several lines, never cut. */
const PROSE = [".run-page__outcome", ".run-page__waiting", ".run-view__note", ".run-view--empty", ".run-view__surface--empty", ".plan-pane__map-limit", ".plan-pane__evidence-bar"];

interface PageReading {
  readonly wrapped: string[];
  readonly clipped: string[];
  readonly other: string[];
}

/** A short page's: its head gave way to its evidence. */
function shortPage(page: HTMLElement): boolean {
  const head = page.querySelector(".run-page__head");
  return page.querySelector(".run-page__layout.has-evidence") !== null && head !== null && getComputedStyle(head).display === "none";
}

function readPage(pane: HTMLElement): PageReading {
  const page = pane.querySelector<HTMLElement>(".run-page")!;
  const reading: PageReading = { wrapped: [], clipped: [], other: [] };
  const pageBox = page.getBoundingClientRect();
  const scroller = pane.querySelector<HTMLElement>(".session-page-scroll")!;
  if (scroller.scrollWidth > scroller.clientWidth + 0.5) reading.other.push(`the page scrolls sideways ${scroller.scrollWidth - scroller.clientWidth}px`);
  const short = shortPage(page);
  // [selector, element, one row, single-line text]
  const parts: Array<[string, HTMLElement, boolean, boolean]> = [];
  const collect = (selectors: readonly string[], row: boolean, single: boolean) => {
    for (const selector of selectors) for (const element of page.querySelectorAll<HTMLElement>(selector)) {
      if (drawn(element, page)) parts.push([selector, element, row, single]);
    }
  };
  collect(LINES, true, true);
  collect(SHORT_LINES, short, true);
  collect(INNER, false, true);
  collect(PROSE, false, false);
  for (const [selector, part, row, line] of parts) {
    const box = part.getBoundingClientRect();
    if (box.left < pageBox.left - 0.5 || box.right > pageBox.right + 0.5) reading.clipped.push(`${selector} leaves the page`);
    // A line's parts stay inside it, unless it scrolls them in its own strip.
    if (line && !/auto|scroll/.test(getComputedStyle(part).overflowX)) {
      for (const child of part.children) {
        if (!drawn(child, page)) continue;
        const inner = child.getBoundingClientRect();
        if (inner.left < box.left - 0.5 || inner.right > box.right + 0.5) reading.clipped.push(`${describe(child)} sticks out of ${selector}`);
      }
    }
    if (row) {
      const kids = [...part.children].filter((child) => drawn(child, page)).map((child) => child.getBoundingClientRect());
      if (kids.length > 1) {
        const top = Math.min(...kids.map((kid) => kid.top));
        const shortest = Math.min(...kids.map((kid) => kid.height));
        if (kids.some((kid) => kid.top - top > shortest * 0.6)) reading.wrapped.push(`${selector} lays its parts in more than one row`);
      }
    }
    const walker = document.createTreeWalker(part, NodeFilter.SHOW_TEXT);
    for (let node = walker.nextNode(); node; node = walker.nextNode()) {
      const text = (node.textContent ?? "").trim();
      const host = node.parentElement;
      if (!text || !host || !drawn(host, page)) continue;
      const range = document.createRange();
      range.selectNodeContents(node);
      const rects = [...range.getClientRects()].filter((rect) => rect.width > 0.5);
      if (rects.length === 0) continue;
      if (line && new Set(rects.map((rect) => Math.round(rect.top))).size > 1) reading.wrapped.push(`"${text.slice(0, 32)}" (${describe(host)}) wraps`);
      let textBox = range.getBoundingClientRect();
      for (let ancestor: HTMLElement | null = host; ancestor && ancestor !== page.parentElement; ancestor = ancestor.parentElement) {
        const style = getComputedStyle(ancestor);
        if (style.overflowX === "visible" && style.overflowY === "visible") continue;
        const outer = ancestor.getBoundingClientRect();
        const left = outer.left + ancestor.clientLeft;
        const right = left + ancestor.clientWidth;
        const top = outer.top + ancestor.clientTop;
        const bottom = top + ancestor.clientHeight;
        const outside = textBox.left < left - 0.5 || textBox.right > right + 0.5 || textBox.top < top - 0.5 || textBox.bottom > bottom + 0.5;
        if (!outside) continue;
        const scrolls = /auto|scroll/.test(style.overflowX + style.overflowY);
        if (style.textOverflow === "ellipsis") {
          // An ellipsis cuts only text whose whole stays in its hover.
          const whole = ancestor.closest("[title]")?.getAttribute("title") ?? "";
          if (!whole.includes(text) && !(ancestor.getAttribute("aria-label") ?? "").includes(text)) {
            reading.clipped.push(`"${text.slice(0, 32)}" (${describe(host)}) is ellipsized with no hover`);
          }
          textBox = outer;
          continue;
        }
        if (scrolls && style.scrollbarWidth !== "none") { textBox = outer; continue; }
        reading.clipped.push(`"${text.slice(0, 32)}" (${describe(host)}) is cut by ${describe(ancestor)}`);
        break;
      }
    }
  }
  return reading;
}

/* ---- Run ------------------------------------------------------------------ */

const passed: string[] = [];
const failures: string[] = [];
function check(condition: boolean, message: string) {
  if (condition) passed.push(`PASS ${message}`);
  else failures.push(`FAIL ${message}`);
}

const VIEWS: readonly Shown[] = ["results", "plan", "profile", "observations"];
/** The sizes the summary table names: scenario 37's, the narrowest, a split's and a wide page. */
const TABLE_SIZES = ["342x147", "278x557", "218x420", "240x480", "320x520", "278x200", "900x600"];
const table = new Map<string, Map<string, string>>();
const center = (box: DOMRect) => box.top + box.height / 2;
const stepsOf = (page: HTMLElement) => new Set((page.querySelector<HTMLElement>(".run-page__layout")!.dataset.giveWay ?? "").split(" ").filter(Boolean));

/** Whether `taken` is the first steps of `order`, as a ladder takes them. */
function prefix(order: readonly string[], taken: ReadonlySet<string>): boolean {
  const last = Math.max(-1, ...order.map((step, index) => (taken.has(step) ? index : -1)));
  return order.slice(0, last + 1).every((step) => taken.has(step));
}

/**
 * The rules one page keeps (#651, #659 D1–D3): the head line and its actions
 * on one row, or on a short page the actions beside the Tabs; Edit SQL always,
 * Cancel as its mark below 576px; counts and marks by their bands; steps taken
 * in order; the state, the name and what gave way still reachable.
 */
function pageRules(pane: HTMLElement, variant: Variant, size: Size): string[] {
  const page = pane.querySelector<HTMLElement>(".run-page")!;
  const problems: string[] = [];
  const steps = stepsOf(page);
  const pending = variant.state === "queued" || variant.state === "running";
  const fill = variant.capture !== null && !pending;
  const head = page.querySelector<HTMLElement>(".run-page__head")!;
  const actions = page.querySelector<HTMLElement>(".run-page__actions")!;
  const short = fill && size.height < 240;
  if (short) {
    const tabs = page.querySelector<HTMLElement>(".run-page__tabs")!;
    if (!shortPage(page)) problems.push("a short page keeps its head");
    if (drawn(page.querySelector(".run-page__sql")!, page)) problems.push("a short page keeps its folded SQL");
    if (Math.abs(center(actions.getBoundingClientRect()) - center(tabs.getBoundingClientRect())) > 4) problems.push("the actions leave the Tabs' row");
  } else {
    if (!drawn(head, page)) problems.push("the head is not drawn");
    if (Math.abs(center(actions.getBoundingClientRect()) - center(head.getBoundingClientRect())) > 4) problems.push("the actions leave the head's row");
    if (head.getBoundingClientRect().height > 30.5) problems.push(`the head is ${head.getBoundingClientRect().height}px tall`);
  }
  const edit = page.querySelector(".run-page__edit-sql");
  if (edit === null || !drawn(edit, page)) problems.push("Edit SQL gave way");
  const use = page.querySelector(".run-page__use-sql");
  if (variant.differs && (use === null || drawn(use, page) === steps.has("use"))) problems.push("Use this SQL is neither drawn nor given way by its step");
  const cancel = page.querySelector<HTMLElement>(".run-cancel-button");
  if (pending) {
    if (cancel === null || !drawn(cancel, page)) problems.push("Cancel gave way");
    else {
      const words = cancel.querySelector("span:last-child")!;
      if (size.width < 576 === drawn(words, page)) problems.push(`Cancel's words are ${drawn(words, page) ? "drawn" : "hidden"} at ${size.width}px`);
      if (cancel.getAttribute("aria-keyshortcuts") !== "Meta+." || !(cancel.title.includes("⌘.") || variant.cancelRequested)) problems.push("Cancel lost its key");
      if (!(cancel.textContent ?? "").trim()) problems.push("Cancel lost its accessible name");
    }
  }
  // The state: its light drawn, its word in the live region, the whole in hover.
  const status = page.querySelector<HTMLElement>(".run-page__status")!;
  const state = status.querySelector(".run-page__state")!.textContent ?? "";
  const name = `Run ${variant.ordinal.toLocaleString("en")}`;
  if (!short && !drawn(status.firstElementChild!, page)) problems.push("the state's light gave way");
  if (!(status.textContent ?? "").includes(state) || !status.title.startsWith(`${name} · ${state}`)) problems.push("the status lost its words or its hover");
  const title = page.querySelector<HTMLElement>(".run-page__title")!;
  if (title.textContent !== name || getComputedStyle(title).display === "none") problems.push("the name left the page's heading");
  // Counts and marks by their bands.
  if (fill) {
    const counts = [...page.querySelectorAll(".run-page__tab-count")];
    const marks = [...page.querySelectorAll(".run-page__tab > .workbench-icon")];
    if ((short && size.width < 576) || size.width < 380) {
      if (counts.some((count) => drawn(count, page))) problems.push("a count shows below its band");
    }
    if (size.width < 300 && marks.some((mark) => drawn(mark, page))) problems.push("a mark shows below 300px");
    for (const tab of page.querySelectorAll<HTMLElement>(".run-page__tab")) {
      if (!tab.title.startsWith(tab.getAttribute("aria-label") ?? "\u0000")) problems.push("a Tab's hover lost its count");
    }
  }
  if (!prefix(RUN_HEAD_STEPS, new Set([...steps].filter((step) => step !== "use" || !short)))) problems.push(`the head's steps skip one: ${[...steps].join(" ")}`);
  if (!prefix(RUN_TABS_STEPS, new Set([...steps].filter((step) => step !== "use" || short)))) problems.push(`the Tabs' steps skip one: ${[...steps].join(" ")}`);
  if (size.width >= 900 && steps.size > 0) problems.push(`a wide page takes ${[...steps].join(" ")}`);
  return problems;
}

async function pages() {
  const problems: string[] = [];
  let drawnPages = 0;
  for (const variant of VARIANTS) {
    const views = variant.capture === null ? ["results" as const] : VIEWS;
    for (const view of views) {
      show(variant, view, SIZES);
      await settle();
      for (const size of SIZES) {
        drawnPages++;
        const key = `${size.width}x${size.height}`;
        const pane = fixture.querySelector<HTMLElement>(`[data-case="${key}"]`)!;
        const reading = readPage(pane);
        const label = `${variant.key}/${variant.capture === null ? "page" : view} at ${size.width}×${size.height}`;
        const rules = pageRules(pane, variant, size);
        const row = table.get(`${variant.key}/${variant.capture === null ? "page" : view}`) ?? new Map<string, string>();
        row.set(key, `${reading.wrapped.length ? "W" : "-"}${reading.clipped.length ? "C" : "-"}${rules.length ? "R" : "-"}`);
        table.set(`${variant.key}/${variant.capture === null ? "page" : view}`, row);
        for (const problem of [...reading.wrapped, ...reading.clipped, ...reading.other, ...rules]) problems.push(`${label}: ${problem}`);
      }
    }
  }
  const shown = params.has("all") ? problems : problems.slice(0, 40);
  check(problems.length === 0, `${drawnPages} Run pages keep one row per line, cut nothing and keep their bands${problems.length ? `\n  ${problems.length} problems, first: ${shown.join("\n  ")}` : ""}`);
}

/** A Pane that crosses its bands takes and gives back its steps (ResizeObserver, not a remount). */
async function crossing() {
  const variant = VARIANTS.find((each) => each.key === "not-kept-use")!;
  show(variant, "results", [{ width: 900, height: 600 }]);
  await settle();
  const pane = fixture.querySelector<HTMLElement>(".fixture-pane")!;
  const page = () => pane.querySelector<HTMLElement>(".run-page")!;
  const wide = stepsOf(page()).size === 0;
  pane.style.width = "278px";
  pane.style.height = "557px";
  await settle();
  const narrow = stepsOf(page());
  const narrowOk = ["duration", "capture", "state"].every((step) => narrow.has(step)) && !narrow.has("name")
    && pageRules(pane, variant, { width: 278, height: 557 }).length === 0;
  pane.style.height = "147px";
  pane.style.width = "342px";
  await settle();
  const short = stepsOf(page());
  const shortOk = short.has("counts") && short.has("use") && pageRules(pane, variant, { width: 342, height: 147 }).length === 0;
  pane.style.width = "900px";
  pane.style.height = "600px";
  await settle();
  check(wide && narrowOk && shortOk && stepsOf(page()).size === 0,
    `a Pane crossing 900 → 278 → 342×147 → 900 takes and gives back its steps (${[...narrow].join(" ")} | ${[...short].join(" ")})`);
}

/** What gave way stays in hover and words: the status's title, the Profile Tab's name. */
async function reachable() {
  const variant = VARIANTS.find((each) => each.key === "not-kept-use")!;
  show(variant, "results", [{ width: 278, height: 557 }]);
  await settle();
  const page = fixture.querySelector<HTMLElement>(".run-page")!;
  const status = page.querySelector<HTMLElement>(".run-page__status")!;
  const profile = page.querySelector<HTMLElement>('.run-page__tab[data-run-view="profile"]')!;
  check(status.title === "Run 1,234 · Succeeded · 1.84 s · metrics not kept"
    && /Succeeded/.test(status.textContent ?? "") && /metrics not kept/.test(status.textContent ?? "")
    && profile.getAttribute("aria-label") === "Profile, metrics not kept",
  `a 278px page's given-way facts stay in its status's words and hover ("${status.title}") and on Profile's Tab`);
}

/**
 * The last resorts: a waiting page in a short Pane scrolls with its actions
 * first; a short page with a failure's reason scrolls, its Tabs and actions
 * stuck at the top and its view keeping the minimum page's height.
 */
async function scrolling() {
  const running = VARIANTS.find((each) => each.key === "running-use")!;
  show(running, "results", [{ width: 342, height: 147 }]);
  await settle();
  let pane = fixture.querySelector<HTMLElement>(".fixture-pane")!;
  const scroller = pane.querySelector<HTMLElement>(".session-page-scroll")!;
  const cancel = pane.querySelector<HTMLElement>(".run-cancel-button")!.getBoundingClientRect();
  check(scroller.scrollHeight > scroller.clientHeight && cancel.bottom <= scroller.getBoundingClientRect().bottom,
    "a waiting page in a 342×147 Pane scrolls, Cancel in view first");
  const failed = VARIANTS.find((each) => each.key === "failed-partial")!;
  show(failed, "profile", [{ width: 342, height: 147 }]);
  await settle();
  pane = fixture.querySelector<HTMLElement>(".fixture-pane")!;
  const layout = pane.querySelector<HTMLElement>(".run-page__layout")!;
  const view = pane.querySelector<HTMLElement>(".run-page__view")!;
  layout.scrollTop = layout.scrollHeight;
  await settle();
  const tabs = pane.querySelector<HTMLElement>(".run-page__tabs")!.getBoundingClientRect();
  const edit = pane.querySelector<HTMLElement>(".run-page__edit-sql")!.getBoundingClientRect();
  const top = layout.getBoundingClientRect().top;
  check(layout.scrollTop > 0 && view.getBoundingClientRect().height >= 99.5 && tabs.top >= top - 0.5 && tabs.top <= top + 6.5
    && edit.top >= top - 0.5,
  `a failed Run's short page scrolls its reason, its Tabs and Edit SQL stuck at the top, its view ${Math.round(view.getBoundingClientRect().height)}px`);
}

function summary(): string[] {
  const lines = [`Summary (W wrapped, C clipped, R a band rule broken; - - - is whole): ${TABLE_SIZES.join(" ")}`];
  for (const [key, row] of table) lines.push(`${key.padEnd(30)} ${TABLE_SIZES.map((size) => (row.get(size) ?? "   ").padEnd(size.length)).join(" ")}`);
  return lines;
}

function gallery() {
  const cases: Array<{ variant: Variant; view: Shown; size: Size }> = [];
  const by = (key: string) => VARIANTS.find((variant) => variant.key === key)!;
  // `?visual=<variant>,…&view=<view>&sizes=342x147,…` draws those; bare `?visual` the scenario-37 set.
  const named = (params.get("visual") ?? "").split(",").filter(Boolean);
  const sizes = (params.get("sizes") ?? "").split(",").filter(Boolean).map((each) => {
    const [width, height] = each.split("x").map(Number);
    return { width: width!, height: height! };
  });
  const views = (params.get("view") ?? "").split(",").filter(Boolean) as Shown[];
  if (named.length > 0) {
    for (const key of named) for (const view of views.length ? views : ["results" as const]) {
      for (const size of sizes.length ? sizes : [{ width: 342, height: 147 }]) cases.push({ variant: by(key), view, size });
    }
  } else {
    for (const view of VIEWS) cases.push({ variant: by("succeeded-use"), view, size: { width: 342, height: 147 } });
    for (const view of VIEWS) cases.push({ variant: by("succeeded-use"), view, size: { width: 278, height: 557 } });
    cases.push({ variant: by("running-use"), view: "results", size: { width: 278, height: 557 } });
    cases.push({ variant: by("failed-partial"), view: "profile", size: { width: 278, height: 557 } });
    cases.push({ variant: by("canceled"), view: "results", size: { width: 342, height: 147 } });
  }
  flushSync(() => root.render(
    <I18nProvider>
      <FormatFrontendProvider store={store}>
        {cases.map((each, index) => <Pane key={index} variant={each.variant} view={each.view} size={each.size} />)}
      </FormatFrontendProvider>
    </I18nProvider>,
  ));
}

if (params.has("visual")) {
  gallery();
  report.textContent = "Visual gallery: no assertions.";
} else {
  try {
    await pages();
    await crossing();
    await reachable();
    await scrolling();
    report.dataset.result = failures.length === 0 ? "passed" : "failed";
    report.textContent = [...passed, ...failures, "", ...summary()].join("\n");
  } catch (error) {
    report.dataset.result = "failed";
    report.textContent = [...passed, ...failures, `FAIL ${String(error)}`].join("\n");
  } finally {
    if (!params.has("keep")) root.unmount();
  }
}
