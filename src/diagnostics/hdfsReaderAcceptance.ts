import type { FormatJobEvent, HdfsReaderTestEcho, HdfsReaderTestPhase, HdfsReaderTestReleaseRequest, HdfsReaderTestWithheldAckCode, HdfsReaderTestWithheldAckRejection } from "../generated/wire/types";
import type { FormatJobReading, FormatOperationTransport } from "../api/formatOperation";
import { errorMessage } from "../shared/errors";

type Reached = Extract<FormatJobEvent, { kind: "readerTestReached" }>;
type Evidence = Extract<FormatJobEvent, { kind: "readerTestEvidence" }>;
type Terminal = "succeeded" | "failed" | "canceled";
type Release = "none" | "sending" | "released" | "aborted" | "failed";

export interface HdfsReaderAcceptanceSnapshot {
  readonly armedPhase: HdfsReaderTestPhase | null;
  readonly armedWithheldAck: boolean;
  readonly run: {
    readonly openRequestId: string;
    readonly phase: HdfsReaderTestPhase | null;
    readonly withholdDispatchAck: boolean;
    readonly withheldAckRejected: HdfsReaderTestWithheldAckCode | null;
    readonly withheldAckObservation: HdfsReaderTestWithheldAckRejection | null;
    readonly jobId: string | null;
    readonly reached: HdfsReaderTestEcho | null;
    readonly evidence: Evidence["evidence"] | null;
    readonly release: Release;
    readonly reading: FormatJobReading | null;
    readonly terminal: Terminal | null;
    readonly error: string | null;
  } | null;
}

export interface HdfsReaderAcceptanceRun {
  readonly phase: HdfsReaderTestPhase | null;
  readonly withholdDispatchAck: boolean;
  onWithheldAckRejected(code: HdfsReaderTestWithheldAckCode, observation: HdfsReaderTestWithheldAckRejection): void;
  onJob(jobId: string): void;
  onReached(event: Reached): void;
  onEvidence(event: Evidence): void;
  onReading(reading: FormatJobReading): void;
  finish(terminal: Terminal, error: string | null): void;
}

/** One Window, one explicit arm and one actual Open. No request or event polling. */
export function createHdfsReaderAcceptanceStore() {
  let snapshot: HdfsReaderAcceptanceSnapshot = { armedPhase: null, armedWithheldAck:false, run: null };
  const listeners = new Set<() => void>();
  let current: { token: symbol; transport: FormatOperationTransport } | null = null;
  const publish = (next: HdfsReaderAcceptanceSnapshot) => {
    snapshot = next;
    for (const listener of listeners) listener();
  };
  const update = (token: symbol, changes: Partial<NonNullable<HdfsReaderAcceptanceSnapshot["run"]>>) => {
    if (current?.token !== token || snapshot.run === null) return;
    publish({ ...snapshot, run: { ...snapshot.run, ...changes } });
  };
  return {
    getSnapshot: () => snapshot,
    subscribe(listener: () => void) {
      listeners.add(listener);
      return () => { listeners.delete(listener); };
    },
    arm(phase: HdfsReaderTestPhase): boolean {
      if (snapshot.armedPhase !== null || snapshot.armedWithheldAck || (snapshot.run !== null && snapshot.run.terminal === null)) return false;
      current = null;
      publish({ armedPhase: phase, armedWithheldAck:false, run: null });
      return true;
    },
    armWithheldAck():boolean {
      if (snapshot.armedPhase !== null || snapshot.armedWithheldAck || (snapshot.run !== null && snapshot.run.terminal === null)) return false;
      current=null;publish({armedPhase:null,armedWithheldAck:true,run:null});return true;
    },
    disarm() {
      if (snapshot.armedPhase !== null || snapshot.armedWithheldAck) publish({ armedPhase: null, armedWithheldAck:false, run: null });
    },
    begin(openRequestId: string, transport: FormatOperationTransport): HdfsReaderAcceptanceRun | null {
      const phase = snapshot.armedPhase;
      const withholdDispatchAck=snapshot.armedWithheldAck;
      if (phase === null && !withholdDispatchAck) return null;
      const token = Symbol();
      current = { token, transport };
      publish({ armedPhase: null, armedWithheldAck:false, run: { openRequestId, phase, withholdDispatchAck, withheldAckRejected:null, withheldAckObservation:null, jobId: null, reached: null, evidence: null, release: "none", reading: null, terminal: null, error: null } });
      return {
        phase,withholdDispatchAck,
        onWithheldAckRejected(code, observation){
          const run=snapshot.run;
          if(current?.token!==token||run===null||!withholdDispatchAck||run.jobId===null||run.evidence===null||run.withheldAckRejected!==null||run.withheldAckObservation!==null
            ||observation.code!==code||observation.jobId!==run.jobId
            ||run.reading===null||!["succeeded","failed","canceled"].includes(run.reading.state))
            throw new Error("hdfsReaderAcceptanceAckFaultMismatch");
          const cut=run.evidence.withheldAckCut;
          if(cut===null||cut.mode!==code||!cut.nativeSubmittedObserved||!cut.originalCancelRequested)
            throw new Error("hdfsReaderAcceptanceAckFaultTraceMissing");
          // Preserve the same generated/validated descriptive object for actual-state display.
          update(token,{withheldAckRejected:code,withheldAckObservation:observation});
        },
        onJob(jobId) {
          if (current?.token !== token || snapshot.run?.jobId !== null) throw new Error("hdfsReaderAcceptanceJobMismatch");
          update(token, { jobId });
        },
        onReached(event) {
          const run = snapshot.run;
          if (current?.token !== token || run === null || run.terminal !== null
            || event.jobId !== run.jobId || event.reached.phase !== phase || run.reached !== null) {
            throw new Error("hdfsReaderAcceptanceReachedMismatch");
          }
          // Preserve the actual generated/validated wire echo unchanged.
          update(token, { reached: event.reached });
        },
        onEvidence(event) {
          const run = snapshot.run;
          const evidence = event.evidence;
          if (current?.token !== token || run === null || run.terminal !== null || run.evidence !== null
            || event.jobId !== run.jobId || evidence.phase !== phase) {
            throw new Error("hdfsReaderAcceptanceEvidenceMismatch");
          }
          const same = (a: readonly number[], b: readonly number[]) => a.length === b.length && a.every((value, i) => value === b[i]);
          if (run.reached !== null) {
            const reached = run.reached;
            if ((evidence.correlation !== null && !evidence.correlation.every((row, i) => same(row, reached.correlation[i])))
              || (evidence.connectionRevision !== null && !same(evidence.connectionRevision, reached.connectionRevision))
              || (evidence.bootstrapDigest !== null && !same(evidence.bootstrapDigest, reached.bootstrapDigest))
              || (evidence.observation !== null && (!same(evidence.observation.supplyNonce, reached.supplyNonce)
                || !same(evidence.observation.barrierNonce, reached.barrierNonce)))) {
              throw new Error("hdfsReaderAcceptanceEvidenceBindingMismatch");
            }
          }
          // Preserve the real validated generated structure. Neither unavailable
          // fields nor subset retirement flags are converted into test success.
          update(token, { evidence });
        },
        onReading(reading) { update(token, { reading }); },
        finish(terminal, error) { update(token, { terminal, error }); },
      };
    },
    async release(abort: boolean): Promise<void> {
      const run = snapshot.run;
      const owner = current;
      if (owner === null || run === null || run.jobId === null || run.reached === null
        || run.release !== "none" || run.terminal !== null) throw new Error("hdfsReaderAcceptanceReleaseUnavailable");
      const request = { jobId: run.jobId, reached: run.reached, abort } satisfies HdfsReaderTestReleaseRequest;
      // Mark before dispatch: rejected/ambiguous commands are never retried.
      update(owner.token, { release: "sending" });
      try {
        await owner.transport<void>("release_hdfs_reader_test_barrier", { request });
        update(owner.token, { release: abort ? "aborted" : "released" });
      } catch (error) {
        update(owner.token, { release: "failed", error: errorMessage(error) });
        throw error;
      }
    },
  };
}

export const hdfsReaderAcceptance = /* @__PURE__ */ createHdfsReaderAcceptanceStore();
