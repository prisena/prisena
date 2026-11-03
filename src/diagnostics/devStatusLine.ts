import type { Formatters } from "../format";
import type { FormatJobWorkerTiming, PluginPerformanceOperation } from "../generated/wire/types";
import type { MessageKey } from "../i18n";
import type { DevAttemptReading, DevStatusSnapshot } from "./devStatusStore";
import type { FrameSecond } from "./frameStats";

type Translate = (key: MessageKey, params?: Record<string, string | number>) => string;
type DurationField = "bridgeMs" | "parseMs" | "decodeMs" | "publishMs" | "commitMs" | "frameMs";

const OPERATIONS: Record<PluginPerformanceOperation, MessageKey> = {
  storageBrowse: "devStatus.operation.storageBrowse",
  job: "devStatus.operation.job",
  open: "devStatus.operation.open",
  metadataPreview: "devStatus.operation.metadataPreview",
  dataPreview: "devStatus.operation.dataPreview",
  query: "devStatus.operation.query",
  generate: "devStatus.operation.generate",
};

type WorkerMicros = Exclude<keyof FormatJobWorkerTiming, "privateResultBytes">;

/**
 * The Worker's coarse phases inside its execution, in display order. A phase
 * the Worker did not observe is omitted; a newly forwarded one is shown by
 * adding it here.
 */
const WORKER_PHASES: readonly (readonly [WorkerMicros, MessageKey])[] = [
  ["openSourceMicros", "devStatus.phase.openSource"],
  ["openReadMicros", "devStatus.phase.openRead"],
  ["openDecodeMicros", "devStatus.phase.openDecode"],
  ["openCaptureMicros", "devStatus.phase.openCapture"],
  ["openDocumentMicros", "devStatus.phase.openDocument"],
  ["queryPlanMicros", "devStatus.phase.queryPlan"],
  ["queryExecuteMicros", "devStatus.phase.queryExecute"],
  ["queryEncodeMicros", "devStatus.phase.queryEncode"],
  ["queryMetricsMicros", "devStatus.phase.queryMetrics"],
];

/** The WebView's measured stages in display order; an unmeasured one is omitted. */
const WEBVIEW_STAGES: readonly (readonly [DurationField, MessageKey])[] = [
  ["bridgeMs", "devStatus.bridge"],
  ["parseMs", "devStatus.parse"],
  ["decodeMs", "devStatus.decode"],
  ["publishMs", "devStatus.publish"],
  ["commitMs", "devStatus.commit"],
  ["frameMs", "devStatus.frame"],
];

/** `⌥⌘P` shows or hides the development line; `code` is the key whatever Option types. */
export function isDevStatusShortcut(
  event: Pick<KeyboardEvent, "altKey" | "code" | "ctrlKey" | "metaKey" | "shiftKey">,
): boolean {
  return event.metaKey && event.altKey && !event.ctrlKey && !event.shiftKey && event.code === "KeyP";
}

/** One attempt's measured stages on one line; whole milliseconds. */
export function attemptSummary(reading: DevAttemptReading, t: Translate, formats: Formatters): string {
  const milliseconds = (value: number) => formats.duration(Math.round(value));
  let head = t(OPERATIONS[reading.operation]);
  if (reading.outcome === "failed" || reading.outcome === "canceled") {
    head = t("devStatus.outcome", {
      operation: head,
      outcome: t(reading.outcome === "failed" ? "devStatus.outcome.failed" : "devStatus.outcome.canceled"),
    });
  }
  const parts = [reading.terminalMs === undefined ? head
    : t("devStatus.total", { operation: head, value: milliseconds(reading.terminalMs) })];
  const worker = (field: WorkerMicros) => {
    const micros = reading.worker?.[field];
    return micros === undefined ? undefined : milliseconds(micros / 1_000);
  };
  const queue = worker("queryQueueWaitMicros");
  if (queue !== undefined) parts.push(t("devStatus.workerQueue", { value: queue }));
  const phases = WORKER_PHASES.flatMap(([field, key]) => {
    const value = worker(field);
    return value === undefined ? [] : [t(key, { value })];
  });
  const execution = worker("executionMicros");
  if (execution === undefined) parts.push(...phases);
  else parts.push(phases.length === 0 ? t("devStatus.workerExecute", { value: execution })
    : t("devStatus.workerExecutePhases", { value: execution, phases: phases.join(", ") }));
  const finalization = worker("finalizationMicros");
  if (finalization !== undefined) parts.push(t("devStatus.workerFinalize", { value: finalization }));
  for (const [field, key] of WEBVIEW_STAGES) {
    const value = reading[field];
    if (value !== undefined) parts.push(t(key, { value: milliseconds(value) }));
  }
  if (reading.resultBytes !== undefined) parts.push(formats.bytes(reading.resultBytes));
  return parts.join(" · ");
}

/** The last completed second of animation frames. */
export function frameSummary(second: FrameSecond | null, t: Translate, formats: Formatters): string {
  if (second === null) return t("devStatus.framesMeasuring");
  if (second.sampleLimitExceeded) return t("devStatus.framesUnavailable");
  const interval = (value: number | null) => value === null ? "—"
    : t("devStatus.frameInterval", { value: formats.decimal(value, 2) });
  return t("devStatus.frames", {
    callbacks: formats.number(second.callbacks),
    p95: interval(second.p95Ms),
    max: interval(second.maxMs),
    reference: interval(second.referenceMs),
    overReference: second.overReference === null ? "—" : formats.number(second.overReference),
    over16: formats.number(second.over16Ms),
    over33: formats.number(second.over33Ms),
    over50: formats.number(second.over50Ms),
  });
}

/** The line's tooltip: every operation's latest attempt, the frames and how to read them. */
export function devStatusDetail(
  status: DevStatusSnapshot,
  frames: FrameSecond | null,
  t: Translate,
  formats: Formatters,
): string {
  return [
    t("devStatus.name"),
    ...(status.latest.length === 0 ? [t("devStatus.noJob")]
      : status.latest.map((reading) => attemptSummary(reading, t, formats))),
    t("devStatus.framesTitle", { summary: frameSummary(frames, t, formats) }),
    t("devStatus.help"),
  ].join("\n");
}
