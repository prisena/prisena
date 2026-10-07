import { describe, expect, test } from "bun:test";
import { act } from "react";
import { I18nProvider } from "../src/i18n";
import { PerformanceCaptureButton } from "../src/components/workbench/PerformanceCaptureButton";
import { PerformanceCaptureClient } from "../src/api/performanceCapture";
import type { PerformanceCapturePreviewV1, PerformanceCaptureStateView, PerformanceExportOutcomeV1 } from "../src/generated/wire/types";
import { buttonNamed, mountReactDom } from "./reactDomFixture";

function deferred<T>() {
  let resolve!: (value: T) => void;
  let reject!: (error: Error) => void;
  const promise = new Promise<T>((yes, no) => { resolve = yes; reject = no; });
  return { promise, resolve, reject };
}

const preview: PerformanceCapturePreviewV1 = {
  recordCount: 1, unplacedCount: 0, unalignedCount: 0, beforeCaptureCount: 0, report: [], summary: "Capture summary",
  coverage: {
    workerTailUnavailable: 0, skippedEntries: 0, skippedEntriesSaturated: false, reportOmittedRows: 0, summaryOmittedRows: 0,
    rateLimited: 0, quotaExceeded: 0, invalid: 0, duplicate: 0, localOverflow: 0, afterCutoff: 0, otherOwnerRecords: 0,
    identityOverflow: 0, missingSegments: 0, closedRealms: 0, missingFinal: 0, projectionOmitted: 0, exportOmitted: 0,
    outsideWindow: 0, unalignedWindow: 0,
  },
};
const tokenA = "a".repeat(32), tokenB = "b".repeat(32);

function fakeClient() {
  let sequence = 0;
  const exports = new Map<string, ReturnType<typeof deferred<PerformanceExportOutcomeV1>>>();
  const previews = new Map<string, ReturnType<typeof deferred<PerformanceCapturePreviewV1>>>();
  const controls = deferred<PerformanceCaptureStateView>();
  const client = new PerformanceCaptureClient({
    async invoke(command, args) {
      const request = args instanceof Uint8Array ? JSON.parse(new TextDecoder().decode(args)) as { captureToken?: string } : {};
      if (command === "preview_performance_capture") return previews.get(request.captureToken!)?.promise ?? preview;
      if (command === "export_performance_capture") {
        const result = deferred<PerformanceExportOutcomeV1>(); exports.set(request.captureToken!, result); return result.promise;
      }
      if (command === "control_performance_capture") return controls.promise;
      throw new Error(`Unexpected command: ${command}`);
    },
    async listen() { return () => {}; }, now: () => 0, timer() { throw new Error("Unexpected timer while Off"); }, cancelTimer() {},
  });
  const capture = async (captureToken?: string) => { await act(async () => { client.apply({
    stateSequence: ++sequence, captureGeneration: 0, phase: "off", stderrMode: false, recordedHere: false,
    extendUntilJobsSettle: false, recordingAvailable: true, watchingAvailable: true, frozenRecords: captureToken ? 1 : 0,
    ...(captureToken ? { captureToken } : {}),
  }); }); };
  return { client, capture, exports, previews, controls };
}
const status = (container: ParentNode) => container.querySelector('[role="status"]')?.textContent ?? "";

describe("Performance capture messages", () => {
  test("a menu-driven token change clears a saved message; the new capture reports its own save and cancellation", async () => {
    const fake = fakeClient();
    const dom = await mountReactDom(<I18nProvider locale="en"><PerformanceCaptureButton client={fake.client} /></I18nProvider>);
    try {
      await fake.capture(tokenA);
      await dom.click(buttonNamed(dom.container, "Export JSON…"));
      await act(async () => { fake.exports.get(tokenA)!.resolve("saved"); });
      expect(status(dom.container)).toBe("Capture saved locally.");
      await fake.capture(tokenB); // Native menu publishes state without the component's control().
      expect(status(dom.container)).toBe("");
      await dom.click(buttonNamed(dom.container, "Export JSON…"));
      await act(async () => { fake.exports.get(tokenB)!.resolve("saved"); });
      expect(status(dom.container)).toBe("Capture saved locally.");
      await dom.click(buttonNamed(dom.container, "Export JSON…"));
      await act(async () => { fake.exports.get(tokenB)!.resolve("canceled"); });
      expect(status(dom.container)).toBe("Save canceled. The capture is still available.");
    } finally { await dom.dispose(); fake.client.dispose(); }
  });

  for (const outcome of ["saved", "canceled", "expired", "failed"] as const) test(`ignores an old export's late ${outcome} outcome`, async () => {
    const fake = fakeClient();
    const dom = await mountReactDom(<I18nProvider><PerformanceCaptureButton client={fake.client} /></I18nProvider>);
    try {
      await fake.capture(tokenA);
      await dom.click(buttonNamed(dom.container, "Export JSON…"));
      await fake.capture(tokenB);
      await act(async () => { if (outcome === "failed") fake.exports.get(tokenA)!.reject(new Error("Export failed")); else fake.exports.get(tokenA)!.resolve(outcome); });
      expect(status(dom.container)).toBe("");
    } finally { await dom.dispose(); fake.client.dispose(); }
  });

  for (const failed of [false, true]) test(`ignores an old clipboard ${failed ? "failure" : "success"}`, async () => {
    const fake = fakeClient();
    const copied = deferred<void>();
    const dom = await mountReactDom(<I18nProvider><PerformanceCaptureButton client={fake.client} /></I18nProvider>);
    Object.defineProperty(navigator, "clipboard", { configurable: true, value: { writeText: () => copied.promise } });
    try {
      await fake.capture(tokenA);
      await dom.click(buttonNamed(dom.container, "Copy summary"));
      await fake.capture(tokenB);
      await act(async () => { if (failed) copied.reject(new Error("Clipboard failed")); else copied.resolve(); });
      expect(status(dom.container)).toBe("");
    } finally { await dom.dispose(); fake.client.dispose(); }
  });

  test("ignores an old preview's late expiry and an old control's late failure", async () => {
    const fake = fakeClient();
    const oldPreview = deferred<PerformanceCapturePreviewV1>(); fake.previews.set(tokenA, oldPreview);
    const dom = await mountReactDom(<I18nProvider><PerformanceCaptureButton client={fake.client} /></I18nProvider>);
    try {
      await fake.capture(tokenA);
      await dom.click(buttonNamed(dom.container, "Discard capture"));
      await fake.capture(tokenB);
      await act(async () => { oldPreview.reject(new Error("Expired")); fake.controls.reject(new Error("Control failed")); });
      expect(status(dom.container)).toBe("");
      expect(dom.container.textContent).toContain("1 records");
    } finally { await dom.dispose(); fake.client.dispose(); }
  });
});
