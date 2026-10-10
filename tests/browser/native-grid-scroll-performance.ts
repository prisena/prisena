// Native-only wrapper around the frozen measurement entry; no second frame loop.
// Load in a real debug Host at 1440×920. Defaults match the original native arm:
// rows=50, columns=15, visibleRows=12, vertical, 3s per arm, 5s preparation.
// durationMs=10000 reuses the same sampler for 10s idle plus 10s scrolling.
// Saved edits apply only after a native process restart; Refresh only rechecks.
import {
  applyApplicationSettingsMutation,
  readApplicationSettings,
  type ApplicationSettingsView,
} from "../../src/applicationSettings";
import { isTauri } from "../../src/api/realm";
import "../../src/styles.css";

const policy = document.querySelector<HTMLElement>("#native-policy")!;
const checkbox = document.querySelector<HTMLInputElement>("#prefer-high-refresh")!;
const apply = document.querySelector<HTMLButtonElement>("#apply-policy")!;
const read = document.querySelector<HTMLButtonElement>("#read-policy")!;
const run = document.querySelector<HTMLButtonElement>("#run")!;
const result = document.querySelector<HTMLElement>("#policy-result")!;
const report = document.querySelector<HTMLElement>("#report")!;
const state = document.querySelector<HTMLElement>("#state")!;
const native = isTauri();
let view: ApplicationSettingsView | undefined;
let busy = false;
let samplerReady = false;

const locationWithDefaults = new URL(location.href);
for (const [key, value] of Object.entries({ rows: "50", columns: "15", visibleRows: "12", axis: "vertical", startDelayMs: "5000" })) {
  if (!locationWithDefaults.searchParams.has(key)) locationWithDefaults.searchParams.set(key, value);
}
history.replaceState(null, "", locationWithDefaults);

function controls() {
  const sampling = report.dataset.result === "running";
  checkbox.disabled = apply.disabled = !native || !view || busy || sampling;
  read.disabled = !native || busy || sampling;
  run.disabled = !native || !view || !samplerReady || busy || sampling;
}

function show(next: ApplicationSettingsView) {
  view = next;
  checkbox.checked = next.appearance.highRefreshRate.value;
  result.textContent = `Saved: ${checkbox.checked ? "on" : "off"} · Status: ${next.appearance.highRefreshRateApplication} · Revision: ${next.documentRevision} · Sequence: ${next.appearance.highRefreshRateApplicationSequence}`;
  policy.dataset.native = "true";
  policy.dataset.status = next.appearance.highRefreshRateApplication;
  policy.dataset.revision = String(next.documentRevision);
  policy.dataset.sequence = String(next.appearance.highRefreshRateApplicationSequence);
}

async function request(change: boolean) {
  if (!native || busy || report.dataset.result === "running") return;
  busy = true;
  controls();
  try {
    const next = change && view
      ? await applyApplicationSettingsMutation(view.documentRevision, { kind: "setHighRefreshRate", value: checkbox.checked })
      : await readApplicationSettings();
    show(next);
    if (!samplerReady) {
      await import("./grid-scroll-performance");
      samplerReady = true;
    }
  } catch (error) {
    result.textContent = `Native policy request failed: ${String(error).slice(0, 180)}`;
    policy.dataset.status = "request-failed";
  } finally {
    busy = false;
    controls();
  }
}

apply.addEventListener("click", () => { void request(true); });
read.addEventListener("click", () => { void request(false); });

if (!native) {
  policy.dataset.native = "false";
  policy.dataset.status = "unavailable";
  result.textContent = "Native policy unavailable in Browser Mock.";
  state.textContent = "A real native Host is required; no measurement started.";
  controls();
} else {
  // The original sampler changes this attribute only at start/end. No polling,
  // geometry inspection or extra per-frame work is added to the timed arms.
  const observer = new MutationObserver(controls);
  observer.observe(report, { attributes: true, attributeFilter: ["data-result"] });
  window.addEventListener("pagehide", () => observer.disconnect(), { once: true });
  // Complete the real initial read before even an explicitly requested auto-run.
  // A failed read leaves Run disabled; a successful Refresh can prepare it later.
  await request(false);
}
