// Development-only feedback loop. Vite URL: /tests/browser/grid-scroll-performance.html?run=1
// Use a viewport at least 1,880px tall for the default 50 visible rows, or set visibleRows.
// Parameters: axis=vertical|horizontal, mode=continuous|burst, visibleRows=50,
// columns=32, rows=5000, durationMs=3000, startDelayMs=2000, maxGapMs=80, theme=light|dark.
// Native Preview-sized arm: rows=50&columns=15&visibleRows=12 (still illustrative data).
// Run without external inspection first; repeat with AX/screenshot inspection separately.
// No synthetic scroll events, flushSync during sampling, per-frame DOM inspection or logging.
import { Profiler, type ProfilerOnRenderCallback } from "react";
import { flushSync } from "react-dom";
import { createRoot } from "react-dom/client";
import { I18nProvider } from "../../src/i18n";
import { VirtualTable, type VirtualColumn } from "../../src/components/table/VirtualTable";
import { pluginPerformanceLog } from "../../src/api/pluginPerformance";
import "../../src/styles.css";

const params = new URLSearchParams(location.search);
function boundedParameter(name: string, fallback: number, min: number, max: number): number {
  const value = Number(params.get(name) ?? fallback);
  if (!Number.isInteger(value) || value < min || value > max) throw new Error(`Invalid ${name}`);
  return value;
}
const configuration = {
  axis: params.get("axis") === "horizontal" ? "horizontal" : "vertical",
  mode: params.get("mode") === "burst" ? "burst" : "continuous",
  visibleRows: boundedParameter("visibleRows", 50, 5, 60),
  columns: boundedParameter("columns", 32, 2, 128),
  durationMs: boundedParameter("durationMs", 3_000, 1_000, 10_000),
  startDelayMs: boundedParameter("startDelayMs", 2_000, 0, 10_000),
  maxGapMs: boundedParameter("maxGapMs", 80, 20, 500),
  rowCount: boundedParameter("rows", 5_000, 50, 5_000),
  rowHeight: 32,
} as const;
const fixture = document.querySelector<HTMLDivElement>("#fixture")!;
const report = document.querySelector<HTMLPreElement>("#report")!;
const state = document.querySelector<HTMLSpanElement>("#state")!;
const button = document.querySelector<HTMLButtonElement>("#run")!;
document.documentElement.dataset.theme = params.get("theme") === "light" ? "light" : "dark";
document.body.style.cssText = "height:auto;overflow:auto;margin:0;padding:16px";
document.querySelector<HTMLElement>("header")!.style.cssText = "height:120px;max-width:1200px";
document.querySelector<HTMLElement>("h1")!.style.cssText = "font-size:18px;margin:0 0 8px";
fixture.style.cssText = "width:min(1200px,100%);margin:8px 0";
report.style.cssText = "white-space:pre-wrap;font-size:12px";
pluginPerformanceLog.setEnabled(false);

const MAX_SAMPLES = 10_000;
type Sample = {
  name: "idle" | "scroll";
  startedAt: number;
  endedAt: number;
  frameGaps: number[];
  renderDurations: number[];
  scrollListenerSpans: number[];
  scrollAssignments: number[];
  cellRenders: number;
  scrollEvents: number;
  processedScrolls: number;
  assignments: number;
  hidden: boolean;
  focusLost: boolean;
  startedEpochMs: number;
  startOffset: readonly [number, number];
  endOffset: readonly [number, number];
  longGaps: { startMs: number; endMs: number; gapMs: number }[];
  overflow: boolean;
};
let active: Sample | undefined;
let running = false;
let profilerObserved = false;
function retain(sample: Sample, values: number[], value: number): void {
  if (values.length < MAX_SAMPLES) values.push(value);
  else sample.overflow = true;
}
const onRender: ProfilerOnRenderCallback = (_id, _phase, actualDuration) => {
  profilerObserved = true;
  if (active) retain(active, active.renderDurations, actualDuration);
};
const rows = Array.from({ length: configuration.rowCount }, (_, index) => index);
const columns: VirtualColumn<number>[] = Array.from({ length: configuration.columns }, (_, index) => ({
  key: `column-${index}`, label: `Column ${index + 1}`, width: 160,
  render(row) {
    if (active) active.cellRenders += 1;
    return `Row ${row + 1} · value ${index + 1}`;
  },
}));
flushSync(() => createRoot(fixture).render(<I18nProvider locale="en">
  <Profiler id="ScrollFixture" onRender={onRender}>
    <VirtualTable columns={columns} rows={rows} rowKey={row => row}
      height={configuration.visibleRows * configuration.rowHeight} rowHeight={configuration.rowHeight}
      ariaLabel="Illustrative wide scroll measurement rows" frozenColumns={1}
      onScrollTopChange={() => { if (active) active.processedScrolls += 1; }} />
  </Profiler>
</I18nProvider>));
const viewport = fixture.querySelector<HTMLDivElement>(".virtual-table__viewport")!;
let eventStart = 0;
viewport.addEventListener("scroll", () => {
  if (active) eventStart = performance.now();
}, { capture: true, passive: true });
// React's mounted target listener precedes this listener. This span brackets
// event delivery, not the subsequent React commit, layout or compositor work.
viewport.addEventListener("scroll", () => {
  if (!active) return;
  active.scrollEvents += 1;
  retain(active, active.scrollListenerSpans, performance.now() - eventStart);
}, { passive: true });
document.addEventListener("visibilitychange", () => { if (active && document.hidden) active.hidden = true; });
window.addEventListener("blur", () => { if (active) active.focusLost = true; });

const frame = () => new Promise<number>(resolve => requestAnimationFrame(resolve));
const delay = (ms: number) => new Promise<void>(resolve => setTimeout(resolve, ms));
const round = (value: number) => Math.round(value * 1_000) / 1_000;
function distribution(values: readonly number[]) {
  const sorted = [...values].sort((left, right) => left - right);
  const percentile = (p: number) => sorted.length ? round(sorted[Math.ceil(sorted.length * p) - 1]!) : null;
  return { count: sorted.length, median: percentile(0.5), p95: percentile(0.95),
    max: percentile(1), total: round(values.reduce((sum, value) => sum + value, 0)) };
}
function visibleRows() {
  const bounds = viewport.getBoundingClientRect();
  const bodyTop = bounds.top + fixture.querySelector<HTMLElement>(".virtual-table__header")!.offsetHeight;
  const visibleBottom = Math.min(bounds.bottom, innerHeight);
  return [...fixture.querySelectorAll<HTMLElement>(".virtual-table__row")].filter(row => {
    const bounds = row.getBoundingClientRect();
    return bounds.top >= bodyTop && bounds.bottom <= visibleBottom;
  }).length;
}
async function sample(name: Sample["name"], duration: number): Promise<Sample> {
  // Geometry/setup precede the first measured frame. Changing scroll offsets
  // below is deliberate browser work, with its synchronous cost reported separately.
  const maximum = configuration.axis === "horizontal"
    ? viewport.scrollWidth - viewport.clientWidth : viewport.scrollHeight - viewport.clientHeight;
  const first = await frame();
  const sample: Sample = { name, startedAt: first, endedAt: first, frameGaps: [], renderDurations: [],
    scrollListenerSpans: [], scrollAssignments: [], cellRenders: 0, scrollEvents: 0,
    processedScrolls: 0, assignments: 0, hidden: document.hidden, focusLost: !document.hasFocus(),
    startedEpochMs: Date.now(), startOffset: [viewport.scrollLeft, viewport.scrollTop],
    endOffset: [viewport.scrollLeft, viewport.scrollTop], longGaps: [], overflow: false };
  let previous = first;
  let burst = -1;
  active = sample;
  while (sample.endedAt - first < duration) {
    const at = await frame();
    const gap = at - previous;
    retain(sample, sample.frameGaps, gap);
    if (gap > configuration.maxGapMs && sample.longGaps.length < 32) {
      sample.longGaps.push({ startMs: round(previous - first), endMs: round(at - first), gapMs: round(gap) });
    }
    previous = sample.endedAt = at;
    // Close after observing the preceding assignment's frame. Do not enqueue
    // one last scroll whose browser event/React commit would fall outside this sample.
    if (at - first >= duration) break;
    if (name !== "scroll") continue;
    const elapsed = Math.min(at - first, duration);
    const nextBurst = Math.min(3, Math.floor(elapsed / (duration / 4)));
    if (configuration.mode === "burst" && nextBurst === burst) continue;
    burst = nextBurst;
    const progress = configuration.mode === "burst" ? (burst + 1) / 4 : elapsed / duration;
    const offset = progress * Math.min(maximum, configuration.axis === "horizontal" ? 2_500 : 12_800);
    const before = performance.now();
    if (configuration.axis === "horizontal") viewport.scrollLeft = offset;
    else viewport.scrollTop = offset;
    retain(sample, sample.scrollAssignments, performance.now() - before);
    sample.assignments += 1;
  }
  active = undefined;
  sample.endOffset = [viewport.scrollLeft, viewport.scrollTop];
  return sample;
}
function summarize(sample: Sample) {
  const elapsedMs = sample.endedAt - sample.startedAt;
  const gapsOverThreshold = sample.frameGaps.filter(gap => gap > configuration.maxGapMs).length;
  return { name: sample.name, elapsedMs: round(elapsedMs), startedEpochMs: sample.startedEpochMs,
    startOffset: sample.startOffset, endOffset: sample.endOffset, longGaps: sample.longGaps,
    longGapsOmitted: gapsOverThreshold - sample.longGaps.length,
    rafCallbacksPerSecond: round(sample.frameGaps.length * 1_000 / elapsedMs),
    rafGapMs: distribution(sample.frameGaps),
    gapsOverThreshold,
    reactRenderMs: distribution(sample.renderDurations), cellRenders: sample.cellRenders,
    scrollEvents: sample.scrollEvents, processedScrolls: sample.processedScrolls,
    scrollListenerSpanMs: distribution(sample.scrollListenerSpans),
    scrollAssignmentMs: distribution(sample.scrollAssignments), assignments: sample.assignments,
    hidden: sample.hidden, focusLost: sample.focusLost, overflow: sample.overflow };
}
/** Short independent AX text leaves; called only after both measured arms end. */
function writeReadableSummary(lines: readonly string[]) {
  const paragraphs = lines.flatMap(line => {
    const chunks: HTMLParagraphElement[] = [];
    for (let start = 0; start < line.length; start += 240) {
      const paragraph = document.createElement("p");
      paragraph.textContent = line.slice(start, start + 240);
      chunks.push(paragraph);
    }
    return chunks;
  });
  document.querySelector<HTMLElement>("#summary")!.replaceChildren(...paragraphs);
}
async function run() {
  if (running) return;
  running = button.disabled = true;
  state.textContent = "Sampling; no external inspection until complete…";
  report.dataset.result = "running";
  try {
    viewport.scrollTo(0, 0);
    // Let the initiating click/open operation and its optional AX snapshot finish.
    // No timer ticks, countdown DOM updates or inspection occur during this delay.
    await delay(configuration.startDelayMs + 250);
    await frame(); await frame();
    const actualVisibleRows = visibleRows();
    if (actualVisibleRows < configuration.visibleRows) {
      throw new Error(`Only ${actualVisibleRows}/${configuration.visibleRows} whole rows visible; enlarge the window or lower visibleRows.`);
    }
    const idle = await sample("idle", configuration.durationMs);
    await delay(250);
    const scroll = await sample("scroll", configuration.durationMs);
    const results = [idle, scroll].map(summarize);
    const unavailable = results.some(value => value.hidden || value.focusLost || value.overflow)
      || scroll.scrollEvents === 0 || scroll.processedScrolls === 0;
    const failed = results.some(value => value.gapsOverThreshold > 0);
    report.dataset.result = unavailable ? "unavailable" : failed ? "failed" : "passed";
    const environment = { userAgent: navigator.userAgent, viewport: [innerWidth, innerHeight],
      devicePixelRatio, build: import.meta.env.DEV ? "development" : "production",
      reactProfilerAvailable: profilerObserved,
      nativeBridgePresent: "__TAURI_INTERNALS__" in window };
    report.textContent = JSON.stringify({ result: report.dataset.result, configuration,
      environment,
      actualVisibleRows, observations: results,
      limits: "rAF scheduling and React/DOM only; no painted-frame, display-refresh or native Job claim. External inspection must be labeled separately."
    }, null, 2);
    writeReadableSummary([
      `Result: ${report.dataset.result}. Illustrative rows; rAF/React/DOM measurements, not native Job acceptance.`,
      `Configuration: axis=${configuration.axis}; mode=${configuration.mode}; duration=${configuration.durationMs} ms per arm; start delay=${configuration.startDelayMs} ms; long-gap threshold=${configuration.maxGapMs} ms.`,
      `Grid: ${configuration.rowCount} rows; ${configuration.columns} columns; requested visible rows=${configuration.visibleRows}; actual whole visible rows=${actualVisibleRows}; row height=${configuration.rowHeight} px.`,
      `Environment: viewport=${environment.viewport.join("×")}; scale=${environment.devicePixelRatio}; build=${environment.build}; React Profiler=${environment.reactProfilerAvailable}; native bridge=${environment.nativeBridgePresent}.`,
      `User agent: ${environment.userAgent}`,
      ...results.flatMap(value => [
        `${value.name}: rAF=${value.rafCallbacksPerSecond}/s; gap median=${value.rafGapMs.median} ms; p95=${value.rafGapMs.p95} ms; max=${value.rafGapMs.max} ms; long gaps=${value.gapsOverThreshold}.`,
        `${value.name}: React renders=${value.reactRenderMs.count}; render p95=${value.reactRenderMs.p95} ms; max=${value.reactRenderMs.max} ms; cell renders=${value.cellRenders}.`,
        `${value.name}: scroll events=${value.scrollEvents}; processed=${value.processedScrolls}; assignments=${value.assignments}; offset [left,top]=[${value.startOffset.join(",")}]→[${value.endOffset.join(",")}].`,
        `${value.name}: event-delivery span p95=${value.scrollListenerSpanMs.p95} ms; max=${value.scrollListenerSpanMs.max} ms; assignment cost p95=${value.scrollAssignmentMs.p95} ms; max=${value.scrollAssignmentMs.max} ms.`,
        `${value.name}: elapsed=${value.elapsedMs} ms; start epoch=${value.startedEpochMs} ms; hidden=${value.hidden}; focus lost=${value.focusLost}; overflow=${value.overflow}; omitted long gaps=${value.longGapsOmitted}.`,
        ...value.longGaps.map((gap, index) => `${value.name} long gap ${index + 1}: start=${gap.startMs} ms; end=${gap.endMs} ms; gap=${gap.gapMs} ms, relative to this arm's start.`),
      ]),
    ]);
  } catch (error) {
    report.dataset.result = "unavailable";
    report.textContent = String(error);
    writeReadableSummary([`Result: unavailable. ${String(error)}`]);
  } finally {
    active = undefined;
    running = button.disabled = false;
    state.textContent = `Complete: ${report.dataset.result}.`;
  }
}
button.addEventListener("click", () => { void run(); });
state.textContent = "Ready";
if (params.get("run") === "1") void run();
