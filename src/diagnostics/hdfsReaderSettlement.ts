import {
  acknowledgeFormatJobResult,
  discardFormatJobResult,
  fetchFormatJobResult,
  FormatJobFailure,
  type ClaimedFormatJobResult,
  type FormatOperationTransport,
} from "../api/formatOperation";
import type { FormatAckDisposition, FormatJobReceipt, HostSessionAttachment, HostSessionSourceAccess, SessionPresentationResponse } from "../generated/wire/types";
import { errorMessage } from "../shared/errors";
import { validateSessionPresentationResponse } from "../generated/wire/validators";
import { validateWire } from "../api/wire";
import { hdfsReaderAcceptance } from "./hdfsReaderAcceptance";

type Phase = "running" | "ready" | "fetching" | "fetched" | "acknowledging" | "claimed" | "discarding" | "discarded" | "failed";
interface SettlementView {
  readonly openRequestId: string;
  readonly jobId: string | null;
  readonly phase: Phase;
  readonly fetchAttempted: boolean;
  readonly acknowledgeAttempted: boolean;
  readonly discardAttempted: boolean;
  readonly discardDisposition: FormatAckDisposition | null;
  readonly workerJobId: string | null;
  readonly encodedPayloadBytes: number | null;
  readonly receipt: FormatJobReceipt | null;
  readonly sessionHandle: string | null;
  readonly sessionAvailable: boolean;
  readonly presentationStatus: "none" | "sending" | "read" | "failed";
  readonly presentation: SessionPresentationResponse | null;
  readonly cancelRequested: boolean;
  readonly openTerminal: "succeeded" | "failed" | "canceled" | null;
  readonly error: string | null;
}
export interface HdfsReaderSettlementSnapshot {
  readonly armed: boolean;
  readonly run: SettlementView | null;
}
export interface HdfsReaderSettlementRun {
  onJob(jobId: string): void;
  wait<T>(jobId: string, decode: (payload: unknown) => T): Promise<ClaimedFormatJobResult<T>>;
  /** True only when the existing result-discard path handles this cancel. */
  cancel(): Promise<boolean>;
  attached(sessionHandle: string, readPresentation: () => Promise<SessionPresentationResponse>): void;
  fail(error: unknown): void;
}
interface Actions {
  fetch(): Promise<void>;
  acknowledge(): Promise<void>;
  discard(): Promise<void>;
  cancel(): Promise<boolean>;
}
interface Owner {
  readonly token: symbol;
  readonly transport: FormatOperationTransport;
  actions: Actions | null;
  cancelRequested: boolean;
  readPresentation: (() => Promise<SessionPresentationResponse>) | null;
}
const active = (view: SettlementView | null) => view !== null
  && (view.presentationStatus === "sending" || view.openTerminal === null);

/** Frontend-only one-shot controls on the next actual HDFS Open. No new wire syntax. */
export function createHdfsReaderSettlementStore(canArm: () => boolean = () => true) {
  let state: HdfsReaderSettlementSnapshot = { armed: false, run: null };
  let owner: Owner | null = null;
  const listeners = new Set<() => void>();
  const publish = (next: HdfsReaderSettlementSnapshot) => {
    state = next;
    for (const listener of listeners) listener();
  };
  const update = (token: symbol, change: Partial<SettlementView>) => {
    if (owner?.token === token && state.run !== null) publish({ ...state, run: { ...state.run, ...change } });
  };
  const requireActions = () => {
    if (owner?.actions === null || owner?.actions === undefined) throw new Error("hdfsReaderSettlementNotReady");
    return owner.actions;
  };
  return {
    getSnapshot: () => state,
    subscribe(listener: () => void) {
      listeners.add(listener);
      return () => { listeners.delete(listener); };
    },
    arm(): boolean {
      if (!canArm() || state.armed || active(state.run)) return false;
      owner = null;
      publish({ armed: true, run: null });
      return true;
    },
    disarm() {
      if (state.armed) publish({ armed: false, run: null });
    },
    begin(openRequestId: string, transport: FormatOperationTransport): HdfsReaderSettlementRun | null {
      if (!state.armed) return null;
      const current: Owner = { token: Symbol(), transport, actions: null, cancelRequested: false, readPresentation: null };
      owner = current;
      publish({ armed: false, run: { openRequestId, jobId: null, phase: "running", fetchAttempted: false,
        acknowledgeAttempted: false, discardAttempted: false, discardDisposition: null, workerJobId: null,
        encodedPayloadBytes: null, receipt: null, sessionHandle: null, sessionAvailable: false,
        presentationStatus: "none", presentation: null, cancelRequested: false, openTerminal: null, error: null } });
      return {
        onJob(jobId) {
          if (owner !== current || state.run?.jobId !== null) throw new Error("hdfsReaderSettlementJobMismatch");
          update(current.token, { jobId });
        },
        wait<T>(jobId: string, decode: (payload: unknown) => T): Promise<ClaimedFormatJobResult<T>> {
          if (owner !== current || state.run?.jobId !== jobId || current.actions !== null) {
            throw new Error("hdfsReaderSettlementJobMismatch");
          }
          let resolve!: (value: ClaimedFormatJobResult<T>) => void;
          let reject!: (error: unknown) => void;
          const result = new Promise<ClaimedFormatJobResult<T>>((yes, no) => { resolve = yes; reject = no; });
          // Cancellation can reject before Open resumes its await. Never lose the original rejection.
          void result.catch(() => undefined);
          let decoded: { value: T } | null = null;
          let fetched = false;
          let ackStarted = false;
          let discardStarted = false;
          let settled = false;
          let fetchWork: Promise<void> | null = null;
          const fail = (error: unknown) => {
            if (!settled) { settled = true; decoded = null; reject(error); }
            update(current.token, { phase: "failed", error: errorMessage(error) });
          };
          const discard = async (failedFetch?: { error: unknown }) => {
            if (settled || ackStarted || discardStarted) throw new Error("hdfsReaderSettlementAlreadySettling");
            discardStarted = true;
            decoded = null;
            update(current.token, { phase: "discarding", discardAttempted: true });
            try {
              const disposition = await discardFormatJobResult(jobId, transport);
              update(current.token, { discardDisposition: disposition });
              // An already-claimed replay must never count as this fresh result's first discard.
              if (disposition !== "discarded") throw new Error(`hdfsReaderSettlementDiscardRefused:${disposition}`);
              settled = true;
              update(current.token, { phase: "discarded" });
              reject(failedFetch === undefined ? new FormatJobFailure(jobId, "canceled", null) : failedFetch.error);
            } catch (error) {
              const failure = failedFetch === undefined ? error
                : new AggregateError([failedFetch.error, error], errorMessage(failedFetch.error));
              fail(failure);
              throw failure;
            }
          };
          const actions: Actions = {
            fetch() {
              if (current.cancelRequested || settled || fetched || fetchWork !== null || ackStarted || discardStarted) return Promise.reject(new Error("hdfsReaderSettlementFetchOnce"));
              update(current.token, { phase: "fetching", fetchAttempted: true });
              fetchWork = (async () => {
                try {
                  const value = await fetchFormatJobResult(jobId, transport);
                  if (!value.publishesSession || value.queryRun !== undefined || value.generationResult !== undefined) {
                    throw new Error("hdfsReaderSettlementNotMetadataOpen");
                  }
                  decoded = { value: decode(value.privatePayload) };
                  fetched = true;
                  update(current.token, { phase: "fetched", workerJobId: value.workerJobId, encodedPayloadBytes: value.encodedPayloadBytes });
                } catch (error) {
                  // Uses the existing issued result cleanup; never refetch a malformed/lost frame.
                  await discard({ error });
                  throw error;
                }
              })();
              return fetchWork;
            },
            async acknowledge() {
              if (current.cancelRequested || settled || !fetched || decoded === null || ackStarted || discardStarted) throw new Error("hdfsReaderSettlementAcknowledgeUnavailable");
              ackStarted = true;
              const value = decoded.value;
              decoded = null;
              update(current.token, { phase: "acknowledging", acknowledgeAttempted: true });
              try {
                // Preserve the existing primitive's uncertainty reconciliation. This UI never retries.
                const receipt = await acknowledgeFormatJobResult(jobId, transport);
                if (receipt.disposition !== "claimed" && receipt.disposition !== "alreadyApplied") {
                  throw new Error(`hdfsReaderSettlementAcknowledgeRefused:${receipt.disposition}`);
                }
                settled = true;
                update(current.token, { phase: "claimed", receipt });
                resolve({ value, receipt });
              } catch (error) {
                // An ambiguous ACK cannot safely be followed by Discard. Host ownership stays authoritative.
                fail(error);
                throw error;
              }
            },
            async discard() {
              if (fetchWork !== null && !fetched) await fetchWork;
              return discard();
            },
            async cancel() {
              current.cancelRequested = true;
              update(current.token, { cancelRequested: true });
              if (ackStarted || settled) return false;
              if (fetchWork !== null) {
                try { await fetchWork; } catch { return true; }
              }
              if (settled || discardStarted) return true;
              await discard();
              return true;
            },
          };
          current.actions = actions;
          update(current.token, { phase: "ready" });
          if (current.cancelRequested) void actions.cancel().catch(() => undefined);
          return result;
        },
        async cancel() {
          current.cancelRequested = true;
          update(current.token, { cancelRequested: true });
          return current.actions === null ? false : current.actions.cancel();
        },
        attached(sessionHandle, readPresentation) {
          if (owner !== current || state.run?.phase !== "claimed" || state.run.receipt?.attachment?.sessionHandle !== sessionHandle) {
            throw new Error("hdfsReaderSettlementAttachmentMismatch");
          }
          // Only the native API's shared attachment/source/provider checks may install this callback.
          current.readPresentation = readPresentation;
          update(current.token, { sessionHandle, sessionAvailable: true, openTerminal: "succeeded" });
        },
        fail(error) {
          current.readPresentation = null;
          update(current.token, { phase: state.run?.phase === "discarded" ? "discarded" : "failed", sessionAvailable: false,
            openTerminal: error instanceof FormatJobFailure && error.state === "canceled" ? "canceled" : "failed", error: errorMessage(error) });
        },
      };
    },
    fetch: () => requireActions().fetch(),
    acknowledge: () => requireActions().acknowledge(),
    discard: () => requireActions().discard(),
    async readPresentation() {
      const current = owner;
      if (current === null || current.readPresentation === null || state.run?.sessionAvailable !== true
        || state.run.presentationStatus !== "none") throw new Error("hdfsReaderSettlementPresentationUnavailable");
      update(current.token, { presentationStatus: "sending" });
      try {
        const presentation = await current.readPresentation();
        update(current.token, { presentationStatus: "read", presentation });
      } catch (error) {
        update(current.token, { presentationStatus: "failed", error: errorMessage(error) });
        throw error;
      }
    },
    sessionClosed(sessionHandle: string) {
      if (owner !== null && state.run?.sessionHandle === sessionHandle) {
        owner.readPresentation = null;
        update(owner.token, { sessionAvailable: false });
      }
    },
  };
}
export type HdfsReaderSettlementStore = ReturnType<typeof createHdfsReaderSettlementStore>;
export const hdfsReaderSettlement = /* @__PURE__ */ createHdfsReaderSettlementStore(() => {
  const state = hdfsReaderAcceptance.getSnapshot();
  return state.armedPhase === null && !state.armedWithheldAck && (state.run === null || state.run.terminal !== null);
});

/** Existing native command and Rust-generated reply; the caller supplies its shared source-access comparison. */
export async function readHdfsReaderSessionPresentation(
  attachment: HostSessionAttachment,
  sameSourceAccess: (expected: HostSessionSourceAccess, actual: HostSessionSourceAccess) => boolean,
  transport: FormatOperationTransport,
): Promise<SessionPresentationResponse> {
  const response = validateWire(await transport<unknown>("read_session_presentation", {
    sessionHandle: attachment.sessionHandle,
  }), validateSessionPresentationResponse, "HDFS acceptance Session presentation");
  const expected = attachment.worker;
  const actual = response.worker;
  if (response.sourceReference !== attachment.sourceReference
    || !sameSourceAccess(attachment.sourceAccess, response.sourceAccess)
    || actual.workerGroupId !== expected.workerGroupId || actual.entryReference !== expected.entryReference
    || actual.epochReference !== expected.epochReference) {
    throw new Error("hdfsReaderSettlementPresentationBindingMismatch");
  }
  return response;
}
