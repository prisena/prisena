import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { inspectorApi } from "../api";
import { generationErrorMessage, type GeneratorApi } from "../api/generatorApi";
import type { GenerationSnapshot, WorkspaceRootBinding } from "../types";
import { acceptGenerationSnapshot, createGenerationDraft, generationIsActive, generationRequest, transitionGenerationDraft, type GenerationDraft } from "./generationModel";
import { monitorGeneration } from "./generationMonitor";
import { sameGenerationFormatOptions } from "./formatOptions";
import { useI18n } from "../i18n";
import { BUILD_GENERATOR } from "../buildSelection";

/** Mounted once, by the Workspace owner; every window it presents follows it. */
function useGeneratorEnabled({ root, openTarget, refreshRoot, showJob, api = inspectorApi }: {
  root: WorkspaceRootBinding | null;
  openTarget(jobId: string, outputId: string): Promise<void>;
  refreshRoot(rootId: string): Promise<void>;
  /** Show one job as a Workbench Tab (ADR-0092); the Workspace decides where. */
  showJob(snapshot: GenerationSnapshot): void;
  api?: GeneratorApi;
}) {
  const { t } = useI18n();
  const [draft, updateDraft] = useState(createGenerationDraft);
  const [snapshot, updateSnapshot] = useState<GenerationSnapshot | null>(null);
  const [busy, updateBusy] = useState<"loading" | "starting" | "picking" | "canceling" | "revealing" | "opening" | null>("loading");
  const [failure, setFailure] = useState<string | null>(null);
  const [monitorRestart, setMonitorRestart] = useState(0);
  const snapshotRef = useRef(snapshot);
  const busyRef = useRef(busy);
  const lifetime = useRef(0);
  const bindingRef = useRef<{ jobId: string; rootId: string } | null>(null);
  const refreshedRef = useRef<string | null>(null);
  const latest = useRef({ root, openTarget, refreshRoot, showJob });
  latest.current = { root, openTarget, refreshRoot, showJob };

  const setBusy = useCallback((next: typeof busy) => {
    busyRef.current = next; updateBusy(next);
  }, []);
  const replaceSnapshot = useCallback((next: GenerationSnapshot | null) => {
    snapshotRef.current = next; updateSnapshot(next);
  }, []);
  const publish = useCallback((next: GenerationSnapshot) => {
    const previous = snapshotRef.current;
    if (previous?.jobId === next.jobId && !sameGenerationFormatOptions(previous.formatOptions, next.formatOptions)) {
      throw new Error(t("generator.options.snapshotChanged"));
    }
    if (acceptGenerationSnapshot(snapshotRef.current, next)) {
      replaceSnapshot(next); setFailure(null);
    }
  }, [replaceSnapshot, t]);

  useEffect(() => {
    const owner = ++lifetime.current;
    void api.getGenerationState().then((state) => {
      if (lifetime.current === owner) replaceSnapshot(state);
    }, (error: unknown) => {
      if (lifetime.current === owner) setFailure(generationErrorMessage(error));
    }).finally(() => { if (lifetime.current === owner) setBusy(null); });
    return () => { lifetime.current += 1; };
  }, [api, replaceSnapshot, setBusy]);

  const jobId = snapshot?.jobId ?? null;
  const active = snapshot !== null && generationIsActive(snapshot.phase);
  useEffect(() => {
    if (!jobId || !active) return;
    let current = true;
    void monitorGeneration(jobId, {
      isCurrent: () => current && snapshotRef.current?.jobId === jobId && generationIsActive(snapshotRef.current.phase),
      wait: (milliseconds) => new Promise((resolve) => window.setTimeout(resolve, milliseconds)),
      read: () => api.getGenerationState(),
      publish,
      failure: (error) => setFailure(generationErrorMessage(error)),
    });
    return () => { current = false; };
  }, [active, api, jobId, monitorRestart, publish]);

  useEffect(() => {
    if (snapshot?.phase !== "completed" || refreshedRef.current === snapshot.jobId) return;
    refreshedRef.current = snapshot.jobId;
    const binding = bindingRef.current;
    if (binding?.jobId === snapshot.jobId && latest.current.root?.rootId === binding.rootId) {
      void latest.current.refreshRoot(binding.rootId);
    }
  }, [snapshot]);

  const edit = useCallback((change: (current: GenerationDraft) => GenerationDraft) => {
    if (busyRef.current !== null || (snapshotRef.current && generationIsActive(snapshotRef.current.phase))) return;
    updateDraft(change);
    setFailure(null);
  }, []);

  const pickDirectory = useCallback(async () => {
    if (busyRef.current !== null || (snapshotRef.current && generationIsActive(snapshotRef.current.phase))) return;
    const owner = lifetime.current;
    setBusy("picking"); setFailure(null);
    try {
      const directory = await api.pickGenerationDirectory();
      if (lifetime.current !== owner) return;
      if (directory) updateDraft((current) => ({ ...current, destinationKind: "selected", selectedDirectory: directory }));
    } catch (error) { if (lifetime.current === owner) setFailure(generationErrorMessage(error)); }
    finally { if (lifetime.current === owner) setBusy(null); }
  }, [api, setBusy]);

  const start = useCallback(async () => {
    if (busyRef.current !== null || (snapshotRef.current && generationIsActive(snapshotRef.current.phase))) return;
    if (draft.destinationKind === "workspace" && latest.current.root?.removing) return;
    const request = generationRequest(draft, latest.current.root);
    if (!request) return;
    const owner = lifetime.current;
    const boundRootId = request.destination.kind === "workspace" ? request.destination.rootId : null;
    setBusy("starting"); setFailure(null);
    try {
      const next = await api.startGeneration(request);
      if (lifetime.current !== owner) return;
      bindingRef.current = boundRootId ? { jobId: next.jobId, rootId: boundRootId } : null;
      replaceSnapshot(next);
      // The accepted attempt is the flow's hand-off: from here the batch is
      // read in its own Tab, and the sidebar only points at it.
      latest.current.showJob(next);
    } catch (error) { if (lifetime.current === owner) setFailure(generationErrorMessage(error)); }
    finally { if (lifetime.current === owner) setBusy(null); }
  }, [api, draft, replaceSnapshot, setBusy]);

  const cancel = useCallback(async () => {
    const current = snapshotRef.current;
    if (busyRef.current !== null || !current || !generationIsActive(current.phase) || current.phase === "canceling") return;
    const owner = lifetime.current;
    setBusy("canceling"); setFailure(null);
    try {
      const next = await api.cancelGeneration(current.jobId);
      if (lifetime.current === owner && snapshotRef.current?.jobId === current.jobId) publish(next);
    } catch (error) { if (lifetime.current === owner) setFailure(generationErrorMessage(error)); }
    finally { if (lifetime.current === owner) setBusy(null); }
  }, [api, publish, setBusy]);

  const useOutput = useCallback(async (outputId: string | null) => {
    const current = snapshotRef.current;
    if (busyRef.current !== null || current?.phase !== "completed") return;
    const owner = lifetime.current;
    setBusy(outputId === null ? "revealing" : "opening"); setFailure(null);
    try {
      if (outputId === null) await api.revealGenerationDirectory(current.jobId);
      else await latest.current.openTarget(current.jobId, outputId);
    } catch (error) { if (lifetime.current === owner) setFailure(generationErrorMessage(error)); }
    finally { if (lifetime.current === owner) setBusy(null); }
  }, [api, setBusy]);

  const retryStatus = useCallback(async () => {
    if (busyRef.current !== null) return;
    const owner = lifetime.current;
    const expectedId = snapshotRef.current?.jobId ?? null;
    setBusy("loading");
    try {
      const next = await api.getGenerationState();
      if (lifetime.current !== owner || snapshotRef.current?.jobId !== expectedId && expectedId !== null) return;
      if (next && expectedId === next.jobId) publish(next);
      else if (expectedId === null) replaceSnapshot(next);
      else throw new Error("The generation is no longer available in this Window.");
      setFailure(null); setMonitorRestart((value) => value + 1);
    } catch (error) { if (lifetime.current === owner) setFailure(generationErrorMessage(error)); }
    finally { if (lifetime.current === owner) setBusy(null); }
  }, [api, publish, replaceSnapshot, setBusy]);

  /** Bring the current job's Tab forward, opening one if it was closed. */
  const show = useCallback(() => {
    const current = snapshotRef.current;
    if (current) latest.current.showJob(current);
  }, []);

  const newBatch = useCallback(() => {
    if (busyRef.current !== null || snapshotRef.current && generationIsActive(snapshotRef.current.phase)) return;
    replaceSnapshot(null); setFailure(null);
    const now = new Date();
    updateDraft((current) => transitionGenerationDraft(current, { type: "newBatch", now }));
  }, [replaceSnapshot]);

  return useMemo(() => ({ draft, snapshot, busy, failure, active, edit, pickDirectory, start, cancel, useOutput, retryStatus, newBatch, show }),
    [draft, snapshot, busy, failure, active, edit, pickDirectory, start, cancel, useOutput, retryStatus, newBatch, show]);
}

const disabledController: ReturnType<typeof useGeneratorEnabled> = {
  draft: createGenerationDraft(), snapshot: null, busy: null, failure: null, active: false,
  edit: () => {}, pickDirectory: async () => {}, start: async () => {}, cancel: async () => {},
  useOutput: async () => {}, retryStatus: async () => {}, newBatch: () => {}, show: () => {},
};

/** A no-Generate build starts no poller and publishes no generation job. */
export const useGenerator: typeof useGeneratorEnabled = BUILD_GENERATOR
  ? useGeneratorEnabled
  : () => disabledController;

export type GeneratorController = ReturnType<typeof useGenerator>;
