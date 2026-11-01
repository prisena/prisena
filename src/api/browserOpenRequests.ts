/** Browser-only queue for interaction evidence. These are not measured file reads. */
import { MAX_ACTIVE_OPENS, MAX_WINDOW_PENDING_OPENS } from "../shared/openPolicy";
import type { OpenAttemptSnapshot } from "../types";
import type { FormatJobEvent } from "../generated/wire/types";
import { formatJobFailureOf } from "./formatOperation";

/**
 * The mock Open budget, in milliseconds.
 *
 * Native freezes the real policy at dispatch and returns it in the snapshot;
 * the mock has no policy to freeze, but it must still *send* the field, because
 * the deadline is what turns elapsed into a reading with a whole — and the
 * required light/dark matrix runs against this mock. Without it that claim's
 * one branch was never rendered in any gate.
 */
const MOCK_DEADLINE_MILLIS = 120_000;

interface Request {
  id: string;
  status: OpenAttemptSnapshot["status"];
  submitted: number;
  started: number | null;
  canceled: boolean;
  sourceCopyProgress?: OpenAttemptSnapshot["sourceCopyProgress"];
  wake(): void;
}
const requests = new Map<string, Request>();
const terminal: string[] = [];

/**
 * Whether a mock Query holds this Window, which is the other reason to wait.
 *
 * Native refuses a Query while a source reads and queues an Open behind a
 * running Query, so `waitReason: "query"` is a state a real run reaches. The
 * mock could not produce it, which left that copy renderable only in prose.
 */
let runningQueryCount = 0;
export function setBrowserQueryRunning(running: boolean) {
  runningQueryCount = Math.max(0, runningQueryCount + (running ? 1 : -1));
  if (runningQueryCount === 0) advance();
}

function advance() {
  if (runningQueryCount > 0) return;
  let active = [...requests.values()].filter(r => r.status === "running" || r.status === "canceling").length;
  for (const request of requests.values()) {
    if (active >= MAX_ACTIVE_OPENS) break;
    if (request.status !== "queued" || request.canceled) continue;
    request.status = "running";
    request.started = performance.now();
    active += 1;
    request.wake();
  }
}
export interface BrowserOpenControl {
  event(event: FormatJobEvent): void;
  wait(milliseconds: number): Promise<void>;
}

export async function browserOpen<T>(id: string, work: (control: BrowserOpenControl) => T | Promise<T>, milliseconds = 340, discard?: (value: T) => void): Promise<T> {
  if ([...requests.values()].filter(r => ["queued", "running", "canceling"].includes(r.status)).length >= MAX_WINDOW_PENDING_OPENS) throw new Error("Too many pending opens");
  if (requests.has(id)) throw new Error("Open request id cannot be reused");
  let wake = () => {};
  const ready = new Promise<void>(resolve => { wake = resolve; });
  const request: Request = { id, status: "queued", submitted: performance.now(), started: null, canceled: false, wake };
  requests.set(id, request);
  advance();
  try {
    await ready;
    if (request.canceled) throw new Error("Mock Open request was canceled");
    await new Promise<void>(resolve => { request.wake = resolve; setTimeout(resolve, milliseconds); });
    if (request.canceled) throw new Error("Mock Open request was canceled");
    const checkCanceled = () => { if (request.canceled) throw formatJobFailureOf({ kind: "canceled", jobId: id }); };
    const value = await work({
      event: (event) => {
        checkCanceled();
        if (event.kind === "progress") {
          request.sourceCopyProgress = event.state === "copyingSource" ? { ...event,
            completed: event.completed ?? request.sourceCopyProgress?.completed,
            total: event.total ?? request.sourceCopyProgress?.total }
            : request.sourceCopyProgress ? { ...request.sourceCopyProgress, state: event.state } : undefined;
        }
        if (event.kind === "failed" || event.kind === "canceled") throw formatJobFailureOf(event);
      },
      wait: async (delay) => {
        checkCanceled();
        let timer: ReturnType<typeof setTimeout> | undefined;
        try { await new Promise<void>(resolve => { request.wake = resolve; timer = setTimeout(resolve, delay); }); }
        finally { clearTimeout(timer); }
        checkCanceled();
      },
    });
    if (request.canceled) {
      discard?.(value);
      throw new Error("Mock Open request was canceled");
    }
    request.status = "succeeded";
    return value;
  } catch (error) {
    request.status = request.canceled ? "canceled" : "failed";
    throw error;
  } finally {
    terminal.push(id);
    while (terminal.length > 64) requests.delete(terminal.shift()!);
    advance();
  }
}
export function cancelBrowserRequest(id: string): "accepted" | "alreadyRequested" | "tooLate" | "notRegistered" {
  const request = requests.get(id);
  if (!request) return "notRegistered";
  if (["succeeded", "failed", "canceled"].includes(request.status)) return "tooLate";
  if (request.canceled) return "alreadyRequested";
  request.canceled = true;
  request.status = "canceling";
  request.wake();
  return "accepted";
}
export function browserOpenSnapshots(ids: string[]): OpenAttemptSnapshot[] {
  const queued = [...requests.values()].filter(r => r.status === "queued");
  return ids.flatMap(id => {
    const r = requests.get(id);
    if (!r) return [];
    return [{ openRequestId: id, status: r.status, progress: null,
      ...(r.sourceCopyProgress ? { sourceCopyProgress: r.sourceCopyProgress } : {}),
      waitingMillis: Math.round((r.started ?? performance.now()) - r.submitted),
      // Native returns the policy it froze at dispatch, so the mock stops
      // sending one the moment a request stops waiting for its own dispatch.
      ...(r.started === null ? {} : { deadlineMillis: MOCK_DEADLINE_MILLIS }),
      ...(r.status === "queued"
        ? {
            queuePosition: queued.indexOf(r) + 1,
            waitReason: runningQueryCount > 0 ? ("query" as const) : ("readers" as const),
          }
        : {}),
    }];
  });
}
