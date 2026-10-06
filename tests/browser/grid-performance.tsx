// Development-only real React/DOM regression; never imported by the app.
import { StrictMode } from "react";
import { flushSync } from "react-dom";
import { createRoot } from "react-dom/client";
import { Int32, Table, vectorFromArray } from "apache-arrow";
import { I18nProvider } from "../../src/i18n";
import { ArrowGrid } from "../../src/components/table/ArrowGrid";
import {
  enabledPluginPerformanceContext,
  pluginPerformanceLog,
  pluginPerformanceNow,
  type PluginPerformanceRecord,
} from "../../src/api/pluginPerformance";
import { armPluginGridPerformance, pluginRenderPerformance } from "../../src/api/pluginRenderPerformance";
import "../../src/styles.css";

const report = document.querySelector<HTMLPreElement>("#report")!;
const fixture = document.querySelector<HTMLDivElement>("#fixture")!;
document.body.style.cssText = "height:auto;overflow:auto;padding:16px";
fixture.style.cssText = "width:480px;height:200px";
report.style.cssText = "max-height:220px;overflow:auto";
const root = createRoot(fixture);
const results: string[] = [];
const records: PluginPerformanceRecord[] = [];
const frame = () => new Promise<void>(resolve => requestAnimationFrame(() => resolve()));
const settle = async () => { await frame(); await frame(); };
const wait = (ms: number) => new Promise<void>(resolve => window.setTimeout(resolve, ms));
const table = new Table({ row: vectorFromArray(Array.from({ length: 100 }, (_, i) => i), new Int32()) });
const emptyTable = table.slice(0, 0);
const originalRecord = pluginPerformanceLog.record.bind(pluginPerformanceLog);
pluginPerformanceLog.record = (value: unknown) => {
  const accepted = originalRecord(value);
  if (accepted) records.push(value as PluginPerformanceRecord);
  return accepted;
};
const originalNow = performance.now.bind(performance);
const ownNow = Object.getOwnPropertyDescriptor(performance, "now");
const originalFrame = window.requestAnimationFrame;
const originalTimer = window.setTimeout;
const originalCancelFrame = window.cancelAnimationFrame;
const originalClearTimer = window.clearTimeout;
const activeFrames = new Set<number>();
const activeTimers = new Set<number>();
const browserTimer: WindowOrWorkerGlobalScope["setTimeout"] = originalTimer;
const counts = { clocks: 0, frames: 0, timers: 0 };
const diagnosticCall = () => /(?:pluginPerformance|pluginRenderPerformance|scrollGesturePerformance)\.ts/.test(
  new Error().stack ?? "",
);
Object.defineProperty(performance, "now", { configurable: true, value: () => {
  if (diagnosticCall()) counts.clocks += 1;
  return originalNow();
} });
window.requestAnimationFrame = (callback) => {
  if (!diagnosticCall()) return originalFrame.call(window, callback);
  counts.frames += 1;
  const handle = originalFrame.call(window, at => { activeFrames.delete(handle); callback(at); });
  activeFrames.add(handle);
  return handle;
};
window.cancelAnimationFrame = handle => {
  activeFrames.delete(handle);
  originalCancelFrame.call(window, handle);
};
window.setTimeout = ((handler: TimerHandler, timeout?: number, ...args: unknown[]) => {
  if (!diagnosticCall() || typeof handler !== "function") return browserTimer.call(window, handler, timeout, ...args);
  counts.timers += 1;
  const handle = browserTimer.call(window, () => { activeTimers.delete(handle); handler(...args); }, timeout);
  activeTimers.add(handle);
  return handle;
}) as unknown as typeof window.setTimeout;
window.clearTimeout = ((handle?: number) => {
  if (handle !== undefined) activeTimers.delete(handle);
  originalClearTimer.call(window, handle);
}) as typeof window.clearTimeout;

function check(condition: boolean, message: string) {
  if (!condition) throw new Error(message);
  results.push(`PASS ${message}`);
}
function render(key: string, value = table, scrollTop = 0, fill = true) {
  flushSync(() => root.render(<StrictMode><I18nProvider locale="en">
    <ArrowGrid key={key} table={value} ariaLabel="Grid performance rows"
      height={fill ? "fill" : 160} scrollTop={scrollTop} gridRenderKey={key} performanceKind="runResult" />
  </I18nProvider></StrictMode>));
}
function arm(key: string, value = table) {
  const context = enabledPluginPerformanceContext("query", undefined, `attempt:${key}`);
  if (context?.sampleJobFrames === false) return;
  armPluginGridPerformance(context, { key, jobId: key }, pluginPerformanceNow(context), value);
}
function firstVisible(key: string) {
  return records.filter(record => record.stage === "gridFirstVisible" && record.jobId === key);
}
function expire(key: string) {
  pluginRenderPerformance.expire(key, "routeChanged", "canceled", "grid");
}
const suppression = document.createElement("style");
document.head.append(suppression);
try {
  pluginPerformanceLog.setEnabled(true);
  arm("job-visible");
  render("job-visible");
  await settle();
  const viewport = fixture.querySelector<HTMLDivElement>(".virtual-table__viewport")!;
  const bodyTop = viewport.getBoundingClientRect().top
    + fixture.querySelector<HTMLDivElement>(".virtual-table__header")!.offsetHeight;
  check([...fixture.querySelectorAll<HTMLDivElement>(".virtual-table__row")].some(row => (
    row.getBoundingClientRect().bottom > bodyTop
      && row.getBoundingClientRect().top < viewport.getBoundingClientRect().bottom
  )), "the enabled viewport really contains an intersecting data row");
  check(firstVisible("job-visible").length === 1, "StrictMode records one gridFirstVisible for the Job");
  render("job-visible");
  await settle();
  check(firstVisible("job-visible").length === 1, "later layout commits do not duplicate gridFirstVisible");
  let completedGeometryReads = 0;
  const visibleBounds = viewport.getBoundingClientRect.bind(viewport);
  viewport.getBoundingClientRect = () => { completedGeometryReads += 1; return visibleBounds(); };
  flushSync(() => {
    viewport.scrollTop = 320;
    viewport.dispatchEvent(new Event("scroll", { bubbles: true }));
  });
  await settle();
  check(completedGeometryReads === 0, "child-only scroll after completion skips visibility geometry");

  fixture.style.visibility = "hidden";
  arm("job-hidden");
  render("job-hidden");
  await settle();
  check(firstVisible("job-hidden").length === 0, "CSS-hidden rows do not claim visibility despite positive geometry");
  expire("job-hidden");
  fixture.style.visibility = "";

  fixture.style.visibility = "hidden";
  arm("job-expired");
  render("job-expired");
  await wait(10_050);
  const expiredViewport = fixture.querySelector<HTMLDivElement>(".virtual-table__viewport")!;
  let expiredGeometryReads = 0;
  const expiredBounds = expiredViewport.getBoundingClientRect.bind(expiredViewport);
  expiredViewport.getBoundingClientRect = () => { expiredGeometryReads += 1; return expiredBounds(); };
  fixture.style.visibility = "";
  flushSync(() => {
    expiredViewport.scrollTop = 320;
    expiredViewport.dispatchEvent(new Event("scroll", { bubbles: true }));
  });
  await settle();
  check(expiredGeometryReads === 0 && firstVisible("job-expired").length === 0
    && records.some(record => record.jobId === "job-expired" && record.stage === "renderProbeExpired"
      && record.outcome === "failed" && record.safeCode === "notObserved"),
  "child-only scroll after ten-second expiry skips visibility geometry");

  fixture.style.height = "0px";
  fixture.style.overflow = "hidden";
  arm("job-collapsed");
  render("job-collapsed", table, 0, false);
  await settle();
  check(firstVisible("job-collapsed").length === 0, "a collapsed clipping ancestor does not claim its sized grid is visible");
  expire("job-collapsed");
  fixture.style.height = "200px";
  fixture.style.overflow = "";

  arm("job-empty", emptyTable);
  render("job-empty", emptyTable);
  await settle();
  check(firstVisible("job-empty").length === 0, "an empty Arrow table never claims a visible row");
  expire("job-empty");

  // Show only the first rendered overscan row; all actual viewport rows stay
  // hidden. Arithmetic about the rendered window alone cannot prove visibility.
  suppression.textContent = "#fixture .virtual-table__row { visibility:hidden }"
    + "#fixture .virtual-table__row:first-child { visibility:visible }";
  arm("job-overscan");
  render("job-overscan", table, 640);
  await settle();
  const overscanViewport = fixture.querySelector<HTMLDivElement>(".virtual-table__viewport")!;
  const overscanRow = fixture.querySelector<HTMLDivElement>(".virtual-table__row")!;
  check(getComputedStyle(overscanRow).visibility === "visible"
    && overscanRow.getBoundingClientRect().bottom < overscanViewport.getBoundingClientRect().top,
  "the only CSS-visible row lies above the scrolled viewport in overscan");
  check(firstVisible("job-overscan").length === 0, "overscan-only row content does not produce gridFirstVisible");
  suppression.textContent = "";
  render("job-overscan", table, 640);
  await settle();
  check(firstVisible("job-overscan").length === 1, "revealing a real viewport row completes the pending grid probe");

  // Restoration can cause a real browser scroll event. Let it settle before
  // isolating the two explicitly processed updates below.
  await wait(220);
  records.length = 0;
  for (const offset of [680, 720]) {
    flushSync(() => {
      overscanViewport.scrollTop = offset;
      overscanViewport.dispatchEvent(new Event("scroll", { bubbles: true }));
    });
    await settle();
  }
  await wait(220);
  const gestures = records.filter(record => record.stage === "scrollGesture");
  const frames = records.filter(record => record.stage === "scrollGestureFrameGapMax");
  check(gestures.length === 1 && frames.length === 1,
    "processed scroll emits one gesture and one frame-gap aggregate after quiet");
  check(gestures[0]?.outcome === "observed" && gestures[0]?.safeCode === "runResult"
    && (gestures[0]?.calls ?? 0) >= 2 && (gestures[0]?.durationMs ?? 0) >= 150,
  "the gesture records its fixed kind, processed updates and 150 ms quiet window");
  check(frames[0]?.outcome === "observed" && (frames[0]?.calls ?? 0) > 0,
    "the gesture's real requestAnimationFrame sampler observes frame opportunities");

  records.length = 0;
  flushSync(() => overscanViewport.dispatchEvent(new Event("scroll", { bubbles: true })));
  arm("job-runtime-off");
  check(activeFrames.size === 1 && activeTimers.size === 3,
    "a real scroll and pending grid probe own one frame and three timers before Off");
  await wait(20);
  const beforeOff = { ...counts };
  pluginPerformanceLog.setEnabled(false);
  check(activeFrames.size === 0 && activeTimers.size === 0
    && !pluginRenderPerformance.hasPendingGrid("job-runtime-off"),
  "runtime Off synchronously cancels the gesture and render probe without another scroll");
  await wait(220);
  check(counts.clocks === beforeOff.clocks && counts.frames === beforeOff.frames
    && counts.timers === beforeOff.timers && records.length === 0,
  "Off with no new scroll performs no diagnostic sampling or publication");
  pluginPerformanceLog.setEnabled(true);
  flushSync(() => overscanViewport.dispatchEvent(new Event("scroll", { bubbles: true })));
  await wait(220);
  const afterOn = records.filter(record => record.stage === "scrollGesture");
  check(afterOn.length === 1 && afterOn[0]?.calls === 1 && afterOn[0]?.outcome === "observed",
    "re-enabling on the same grid starts a new one-update gesture");

  pluginPerformanceLog.setEnabled(false);
  records.length = 0;
  counts.clocks = counts.frames = counts.timers = 0;
  arm("job-disabled");
  render("job-disabled");
  await settle();
  const disabledViewport = fixture.querySelector<HTMLDivElement>(".virtual-table__viewport")!;
  flushSync(() => {
    disabledViewport.scrollTop = 320;
    disabledViewport.dispatchEvent(new Event("scroll", { bubbles: true }));
  });
  await settle();
  await wait(220);
  check(records.length === 0 && counts.clocks === 0 && counts.frames === 0 && counts.timers === 0,
    "disabled grid/scroll diagnostics perform no diagnostic clock reads or scheduling");
  report.dataset.result = "passed";
  report.textContent = results.join("\n");
} catch (error) {
  report.dataset.result = "failed";
  report.textContent = [...results, `FAIL ${String(error)}`].join("\n");
} finally {
  for (const key of ["job-visible", "job-hidden", "job-expired", "job-collapsed", "job-empty", "job-overscan", "job-disabled", "job-runtime-off"]) {
    expire(key);
  }
  root.unmount();
  pluginPerformanceLog.setEnabled(false);
  pluginPerformanceLog.record = originalRecord;
  if (ownNow) Object.defineProperty(performance, "now", ownNow);
  else Reflect.deleteProperty(performance, "now");
  window.requestAnimationFrame = originalFrame;
  window.setTimeout = originalTimer;
  window.cancelAnimationFrame = originalCancelFrame;
  window.clearTimeout = originalClearTimer;
  suppression.remove();
}
