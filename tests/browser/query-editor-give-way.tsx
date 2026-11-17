// Development-only real-browser regression for the Query editor page's
// give-way (#659, the review of #669). Run through Vite at
// /tests/browser/query-editor-give-way.html; never imported by the
// application or emitted by its build. Container queries, sticky positioning,
// ResizeObserver and focus are real here, which happy-dom's are not.
import { flushSync } from "react-dom";
import { createRoot } from "react-dom/client";
import "@vscode/codicons/dist/codicon.css";
import "../../src/styles.css";
import { I18nProvider } from "../../src/i18n";
import { QueryEditor } from "../../src/components/query/QueryViews";
import type { WorkbenchFailure, RunRecord, RunState, SessionQueryState } from "../../src/types";

const report = document.querySelector<HTMLPreElement>("#report")!;
const fixture = document.querySelector<HTMLDivElement>("#fixture")!;
const params = new URLSearchParams(location.search);
document.documentElement.dataset.theme = params.get("theme") === "dark" ? "dark" : "light";
document.documentElement.style.colorScheme = document.documentElement.dataset.theme;

const SQL = "SELECT pickup_location.borough AS borough,\n  count(*) AS trips\nFROM data\nGROUP BY 1\nORDER BY trips DESC";
const PLANNING: WorkbenchFailure = {
  message: "The Worker Job failed: queryPlanningFailed (sql)", code: "queryPlanningFailed", subject: "sql",
  detailOmitted: false,
  diagnostic: { stage: "planning", message: "Error during planning: table 'datum' not found", truncated: false },
};
const PLAIN: WorkbenchFailure = { message: "The Worker's queue is full. Run again when a Run ends.", code: null, subject: null, detailOmitted: false };

function record(ordinal: number, state: RunState, tabOpen: boolean): RunRecord {
  return {
    runId: `run-${ordinal}`, displayOrdinal: ordinal, state,
    durationMs: state === "queued" || state === "running" ? null : 1_840,
    tabId: tabOpen ? `tab-${ordinal}` : null, closedSequence: tabOpen ? null : ordinal,
    input: { sql: SQL, captureProfile: { runtimeMetrics: ordinal % 2 === 0 ? "off" : "collect" } },
  };
}

/** A Session's Runs menu holding `count` Runs, the newest numbered `ordinal`. */
function query(current: RunRecord | null, count: number, refusal: WorkbenchFailure | null = null): SessionQueryState {
  const runs: RunRecord[] = [];
  if (current !== null) {
    for (let index = 1; index < count; index++) runs.push({ ...record(index, "succeeded", false), runId: `older-${index}` });
    runs.push(current);
  }
  return {
    runtimeMetrics: "collect", submitting: false, cancelRequested: false, refusal,
    currentRun: current, runs, openRunTabs: [],
  };
}

interface Case {
  readonly key: string;
  readonly width: number;
  readonly height: number;
  readonly query: SessionQueryState;
  readonly sql?: string;
  readonly lost?: boolean;
}

const noop = () => {};
function Pane({ each }: { each: Case }) {
  return (
    <figure className="fixture-pane" data-case={each.key} style={{ width: each.width, height: each.height, margin: 0 }}>
      <div className="session-page-scroll is-fill">
        <div className="session-page-content is-fill">
          {each.lost && <div className="session-lost fixture-lost-banner" role="status">Lost Session banner stand-in</div>}
          <div className={each.lost ? "session-lost__evidence" : undefined}>
            <QueryEditor
              sessionId={`give-way-${each.key}`}
              sql={each.sql ?? "SELECT * FROM data"}
              query={each.query}
              sourceName="yellow_tripdata_2025-01.parquet"
              completion={{ fields: ["borough"], tables: [{ name: "row_groups", columns: ["num_rows"] }] }}
              onSqlChange={noop}
              onRun={async () => {}}
              onCancel={noop}
              onGoToRun={noop}
              onUseRunSql={noop}
              onCloseRunTabs={async () => {}}
            />
          </div>
        </div>
      </div>
      <figcaption>{each.width}×{each.height}</figcaption>
    </figure>
  );
}

const root = createRoot(fixture);
const frame = () => new Promise<void>((resolve) => requestAnimationFrame(() => resolve()));
const settle = async () => { await frame(); await frame(); };
function show(cases: readonly Case[]) {
  flushSync(() => root.render(<I18nProvider>{cases.map((each) => <Pane key={each.key} each={each} />)}</I18nProvider>));
}
const pane = (key: string) => fixture.querySelector<HTMLElement>(`[data-case="${key}"]`)!;
const drawn = (element: Element) => {
  const style = getComputedStyle(element);
  const box = element.getBoundingClientRect();
  return style.display !== "none" && style.visibility !== "hidden" && style.position !== "absolute" && box.width > 1;
};
// A spinning mark's bounding box turns with it; its circle stays in place.
const measured = (element: Element) => drawn(element) && getComputedStyle(element).transform === "none";

/** Every part a line draws sits whole inside its own part of the line, and the line inside its page. */
function wholeLine(line: HTMLElement): string | null {
  const lineBox = line.getBoundingClientRect();
  for (const child of line.children) {
    if (!drawn(child)) continue;
    const box = child.getBoundingClientRect();
    if (box.left < lineBox.left - 0.5 || box.right > lineBox.right + 0.5) return `${child.className} leaves the line`;
    for (const part of child.querySelectorAll("*")) {
      if (!measured(part)) continue;
      const inner = part.getBoundingClientRect();
      if (inner.left < box.left - 0.5 || inner.right > box.right + 0.5) {
        return `"${part.textContent}" (${String(part.className)}) is clipped in ${child.className}`;
      }
    }
  }
  return null;
}

const passed: string[] = [];
const failures: string[] = [];
function check(condition: boolean, message: string) {
  if (condition) passed.push(`PASS ${message}`);
  else failures.push(`FAIL ${message}`);
}

async function runLines() {
  // The widths of a Pane with both Side Bars open, the minimum Window, and
  // each band's edges; Runs numbered 1 to 1,234 in each of the line's forms.
  const widths = [218, 240, 278, 300, 319, 320, 342, 400, 480, 575, 576, 600, 640, 720, 900];
  let checked = 0;
  const problems: string[] = [];
  for (const ordinal of [1, 12, 123, 1_234]) {
    for (const state of ["succeeded", "running"] as const) {
      for (const tabOpen of [true, false]) {
        for (const changed of [false, true]) {
          for (const count of [3, 100]) {
            show(widths.map((width) => ({
              key: `${width}`, width, height: 147,
              query: query(record(ordinal, state, tabOpen), count),
              sql: changed ? "SELECT 2" : SQL,
            })));
            await settle();
            for (const width of widths) {
              checked++;
              const page = pane(`${width}`);
              const line = page.querySelector<HTMLElement>(".query-run-line")!;
              const status = line.querySelector<HTMLElement>(".query-run-line__status")!;
              const stateText = status.querySelector<HTMLElement>(".query-run-line__state")!;
              const name = `Run ${ordinal.toLocaleString("en")}`;
              const steps = new Set((line.dataset.giveWay ?? "").split(" ").filter(Boolean));
              const label = `Run ${ordinal} ${state} tab=${tabOpen} changed=${changed} runs=${count} at ${width}px`;
              const whole = wholeLine(line);
              if (whole !== null) problems.push(`${label}: ${whole}`);
              if (!drawn(stateText) || stateText.scrollWidth > stateText.getBoundingClientRect().width + 0.5) problems.push(`${label}: the state is not drawn whole`);
              if (!(status.textContent ?? "").startsWith(name)) problems.push(`${label}: the live region does not name ${name}`);
              const scroller = page.querySelector<HTMLElement>(".session-page-scroll")!;
              if (scroller.scrollWidth > scroller.clientWidth) problems.push(`${label}: the page scrolls sideways`);
              if (width < 576 && !["duration", "name", "sql"].every((step) => steps.has(step))) problems.push(`${label}: the 576px band's floor is missing`);
              if (width < 320 && !steps.has("runs")) problems.push(`${label}: the 320px band's floor is missing`);
              const nameDrawn = drawn(status.querySelector(".query-run-line__name")!);
              if (!tabOpen && !nameDrawn && !steps.has("identity")) problems.push(`${label}: the name went without Go to Run N`);
              if (tabOpen && width < 576 && nameDrawn) problems.push(`${label}: the name stayed beside Go to Run N`);
            }
          }
        }
      }
    }
  }
  check(problems.length === 0, `${checked} run lines draw every part whole, keep the state and name their Run${problems.length ? `\n  ${problems.length} problems, first: ${problems.slice(0, 12).join("\n  ")}` : ""}`);
  // Room to spare takes no step at all.
  show([{ key: "wide", width: 900, height: 400, query: query(record(1, "succeeded", true), 3) }]);
  await settle();
  check(pane("wide").querySelector<HTMLElement>(".query-run-line")!.dataset.giveWay === "", "a wide page's run line takes no step");
}

async function idleLines() {
  const widths = [218, 260, 278, 300, 342, 400, 576];
  show(widths.map((width) => ({ key: `${width}`, width, height: 147, query: query(null, 0) })));
  await settle();
  const problems: string[] = [];
  for (const width of widths) {
    const line = pane(`${width}`).querySelector<HTMLElement>(".query-run-line")!;
    const whole = wholeLine(line);
    if (whole !== null) problems.push(`${width}px: ${whole}`);
    const lead = line.querySelector<HTMLElement>(".query-run-line__idle > :first-child")!;
    if (!drawn(lead) || lead.textContent !== "No Run yet") problems.push(`${width}px: No Run yet is not drawn`);
  }
  check(problems.length === 0, `idle lines keep No Run yet and drop their clause whole${problems.length ? `\n  ${problems.join("\n  ")}` : ""}`);
  const help = (width: number) => drawn(pane(`${width}`).querySelector(".query-run-line__idle-help")!);
  check(!help(218) && help(400), "the idle clause gives way at 218px and shows at 400px");
}

async function shortPages() {
  // The minimum Window's page, a Pane with both Side Bars open, and the
  // refusal bands from 240px to past the full alert's height.
  const cases: Case[] = [
    { key: "min", width: 342, height: 147, query: query(record(7, "succeeded", true), 3) },
    { key: "min-refused", width: 342, height: 147, query: query(record(7, "succeeded", true), 3, PLANNING) },
    ...[240, 260, 280, 300, 320, 340].map((height) => ({
      key: `wide-${height}`, width: 700, height, query: query(record(7, "succeeded", true), 3, PLANNING),
    })),
    { key: "wide-tall", width: 700, height: 520, query: query(record(7, "succeeded", true), 3, PLANNING) },
  ];
  show(cases);
  await settle();
  const problems: string[] = [];
  for (const each of cases) {
    const page = pane(each.key);
    const scroller = page.querySelector<HTMLElement>(".session-page-scroll")!;
    const editor = page.querySelector<HTMLElement>(".sql-editor")!.getBoundingClientRect();
    const line = page.querySelector<HTMLElement>(".query-run-line")!.getBoundingClientRect();
    const box = scroller.getBoundingClientRect();
    if (scroller.scrollHeight > scroller.clientHeight) problems.push(`${each.key}: the page scrolls ${scroller.scrollHeight - scroller.clientHeight}px`);
    if (editor.height < 50 - 0.5) problems.push(`${each.key}: SQL is ${editor.height}px`);
    if (line.bottom > box.bottom + 0.5) problems.push(`${each.key}: the run line ends ${line.bottom - box.bottom}px below the page`);
  }
  check(problems.length === 0, `pages from 147px keep SQL of 48px, Run and the run line without scrolling${problems.length ? `\n  ${problems.join("\n  ")}` : ""}`);
  const form = (key: string) => pane(key).querySelector<HTMLElement>(".query-editor-page")!.dataset.refusal;
  check(form("wide-260") === "compact" && form("wide-tall") === "full", "a 700×260 refusal is compact and a 700×520 one is full");
}

async function stickyHeader() {
  show([{ key: "short", width: 342, height: 60, query: query(record(3, "running", true), 3) }]);
  await settle();
  const page = pane("short");
  const scroller = page.querySelector<HTMLElement>(".session-page-scroll")!;
  scroller.scrollTop = 80;
  await settle();
  const header = page.querySelector<HTMLElement>(".query-editor-panel > .panel__header")!.getBoundingClientRect();
  const cancel = page.querySelector<HTMLElement>(".run-cancel-button")!.getBoundingClientRect();
  const box = scroller.getBoundingClientRect();
  check(scroller.scrollTop > 0 && Math.abs(header.top - box.top) <= 0.5 && cancel.bottom <= box.bottom + 0.5,
    "a short Pane scrolled down keeps its header and Cancel in view");
}

async function lostSession() {
  show([
    { key: "lost-tall", width: 342, height: 700, query: query(record(2, "succeeded", true), 2), lost: true },
    { key: "lost-short", width: 342, height: 300, query: query(record(2, "succeeded", true), 2), lost: true },
  ]);
  await settle();
  const height = (key: string) => pane(key).querySelector<HTMLElement>(".query-editor-page")!.getBoundingClientRect().height;
  check(height("lost-tall") > 400 && Math.abs(height("lost-short") - 147) <= 0.5,
    `a lost Session's editor takes a tall Pane's rest (${height("lost-tall")}px) and keeps 147px in a short one`);
}

async function refusalFocus() {
  const at = (width: number, failure = PLANNING) => show([{
    key: "focus", width, height: 400, query: query(record(4, "succeeded", true), 3, failure),
  }]);
  const page = () => pane("focus");
  const summary = () => page().querySelector<HTMLElement>(".query-refusal .failure-details > summary")!;
  const trigger = () => page().querySelector<HTMLButtonElement>(".query-refusal__trigger")!;
  at(700);
  await settle();
  summary().focus();
  at(400);
  await settle();
  check(document.activeElement === trigger(), "narrowing past 576px moves focus from Failure details to its compact button");
  at(700);
  await settle();
  check(document.activeElement === summary(), "widening moves focus back to the full alert's Failure details");
  at(400);
  await settle();
  trigger().click();
  await settle();
  const popover = () => document.querySelector(".query-refusal-popover");
  check(popover() !== null && document.querySelectorAll('[role="alert"]').length === 1,
    "open details add no second alert");
  at(700);
  await settle();
  const alert = page().querySelector<HTMLElement>(".query-refusal")!;
  check(popover() === null && document.activeElement === summary() && alert.closest("[aria-hidden]") === null,
    "widening with details open closes them and leaves the full alert in focus and in the accessibility tree");
  at(400, PLAIN);
  await settle();
  trigger().focus();
  at(700, PLAIN);
  await settle();
  check(document.activeElement === page().querySelector(".query-refusal"),
    "a refusal without Failure details takes the focus itself when its button goes");
  at(700);
  await settle();
  check(page().querySelector(".query-refusal")!.getAttribute("title") === null, "a full alert carries no whole-alert tooltip");
  at(400);
  await settle();
  check((page().querySelector(".query-refusal")!.getAttribute("title") ?? "").startsWith("This SQL could not be planned."),
    "a compact refusal keeps its whole reason in its title");
  const order = [...page().querySelectorAll<HTMLElement>(".cm-content, .sql-editor textarea, .sql-editor-loading__content, .query-refusal__trigger")];
  check(order.at(-1) === trigger(), "the compact details button follows the SQL in the reading order");
}

async function popovers() {
  // The editor fills the viewport, so its run line sits at the Window's foot
  // as it does in the minimum Window; each popover must stay inside.
  const viewport = { width: Math.min(innerWidth - 24, 700), height: Math.min(innerHeight - 24, 400) };
  fixture.style.cssText = "position:fixed;inset:auto 12px 12px auto";
  const problems: string[] = [];
  const open = async (selector: string, popover: string) => {
    const button = pane("popover").querySelector<HTMLElement>(selector)!;
    button.click();
    await settle();
    const content = document.querySelector<HTMLElement>(popover);
    if (content === null) { problems.push(`${popover} did not open`); return null; }
    const box = content.getBoundingClientRect();
    if (box.top < -0.5 || box.left < -0.5 || box.bottom > innerHeight + 0.5 || box.right > innerWidth + 0.5) {
      problems.push(`${popover} reaches past the Window (${Math.round(box.top)}, ${Math.round(box.bottom)} of ${innerHeight})`);
    }
    return content;
  };
  const close = async () => {
    document.activeElement?.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true }));
    await settle();
  };
  show([{ key: "popover", ...viewport, query: query(record(1_234, "succeeded", true), 12), sql: "SELECT 2" }]);
  await settle();
  await open(".query-sql-changed", ".query-run-sql-popover");
  await close();
  const menu = await open(".query-runs-menu__trigger", ".query-runs-menu");
  if (menu !== null) {
    for (const row of menu.querySelectorAll<HTMLElement>(".query-runs-menu__row")) {
      const box = row.getBoundingClientRect();
      for (const part of row.querySelectorAll("*")) {
        if (!measured(part) || part.matches(".query-runs-menu__sql")) continue;
        const inner = part.getBoundingClientRect();
        if (inner.right > box.right + 0.5) problems.push(`Runs menu: "${part.textContent}" is clipped`);
      }
      const sql = row.querySelector<HTMLElement>(".query-runs-menu__sql")!.getBoundingClientRect();
      if (sql.width < 40) problems.push(`Runs menu: a row's SQL is ${Math.round(sql.width)}px wide`);
    }
  }
  await close();
  show([{ key: "popover", ...viewport, query: query(record(4, "succeeded", true), 3, PLANNING) }]);
  await settle();
  if (pane("popover").querySelector<HTMLElement>(".query-editor-page")!.dataset.refusal === "compact") {
    await open(".query-refusal__trigger", ".query-refusal-popover");
    await close();
  }
  fixture.style.cssText = "";
  check(problems.length === 0, `popovers at ${innerWidth}×${innerHeight} stay inside the Window and Runs rows draw whole${problems.length ? `\n  ${problems.join("\n  ")}` : ""}`);
}

function gallery() {
  // For screenshots: each band and state at the sizes the review measured.
  const cases: Case[] = [
    { key: "a", width: 342, height: 147, query: query(record(1_234, "succeeded", true), 3), sql: "SELECT 2" },
    { key: "b", width: 342, height: 147, query: query(record(1_234, "succeeded", false), 3), sql: "SELECT 2" },
    { key: "c", width: 278, height: 147, query: query(null, 0) },
    { key: "d", width: 218, height: 147, query: query(record(1_234, "running", true), 100), sql: "SELECT 2" },
    { key: "e", width: 218, height: 147, query: query(record(123, "failed", false), 12), sql: "SELECT 2" },
    { key: "f", width: 600, height: 147, query: query(record(1_234, "succeeded", true), 100), sql: "SELECT 2" },
    { key: "g", width: 700, height: 260, query: query(record(4, "succeeded", true), 3, PLANNING) },
    { key: "h", width: 700, height: 420, query: query(record(4, "succeeded", true), 3, PLANNING) },
  ];
  show(cases);
}

if (params.has("visual")) {
  gallery();
  report.textContent = "Visual gallery: no assertions.";
} else {
  try {
    await runLines();
    await idleLines();
    await shortPages();
    await stickyHeader();
    await lostSession();
    await refusalFocus();
    await popovers();
    report.dataset.result = failures.length === 0 ? "passed" : "failed";
    report.textContent = [...passed, ...failures].join("\n");
  } catch (error) {
    report.dataset.result = "failed";
    report.textContent = [...passed, ...failures, `FAIL ${String(error)}`].join("\n");
  } finally {
    root.unmount();
  }
}
