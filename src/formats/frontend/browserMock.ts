import { BUILT_PLUGIN_IDS } from "../../buildSelection";
import {
  FORMAT_PLUGIN_CAPABILITY_DIRECTORY_SCHEMA_VERSION,
  COMPLETE_PLUGIN_SOURCE_CATALOG,
} from "../../../src-tauri/resources/format-plugins/formatPluginStartup.generated";
import {
  ALL_FORMAT_FUNCTION_IDS,
  MANAGED_FORMAT_CATALOG,
} from "./catalog";
import {
  FORMAT_PLUGIN_EXPECTED_STARTUP_IDENTITIES,
  type CapabilityDirectoryRootStatus,
  type StartupAdmissionDiagnostic,
  type WorkerAvailabilityStatus,
  type WorkerLaunchPolicy,
  type WorkerRecoveryState,
} from "./directory";
import type { FormatCapabilityStoreDependencies } from "./store";
import type { FileOverview, QueryResult, RetainedRun } from "../../types";
import { BUNDLED_PARQUET_PLUGINS } from "./plugins.generated";
import { admitOfferedRunPages } from "./pluginCapabilities";

// Browser Mock uses the selected contribution's routing identity while its
// package, epoch and displayed origin remain explicitly mocked.
const mockProviderId = (() => {
  const selected = COMPLETE_PLUGIN_SOURCE_CATALOG.filter(plugin => BUILT_PLUGIN_IDS.includes(plugin.pluginId));
  const plugin = selected.find(plugin => plugin.legacyDefault) ?? selected[0];
  return plugin?.providerId ?? "prisena.default-worker.v1";
})();

/**
 * The Browser Mock's stand-in for the native registry. It publishes the same
 * wire shape the native directory does and is decoded by the same strict
 * decoder and store, so browser scenarios exercise real frontend behavior.
 * It proves nothing about package verification, process loss or Window
 * propagation, and keeps the visible Browser Mock label for that reason.
 */
export interface MutableMockWorkerEntry {
  entryReference: string;
  entryId: string;
  displayName: string;
  stateRevision: number;
  launchPolicy: WorkerLaunchPolicy;
  status: WorkerAvailabilityStatus;
  recovery: WorkerRecoveryState;
  epochReference: string | null;
  epochOrdinal: number;
  expectedFunctionIds: readonly string[];
  verified: boolean;
  diagnostics: StartupAdmissionDiagnostic[];
}

export interface MutableMockDirectory {
  streamId: string;
  revision: number;
  rootStatus: CapabilityDirectoryRootStatus;
  rootDiagnostics: StartupAdmissionDiagnostic[];
  workers: MutableMockWorkerEntry[];
}

export type BrowserMockCapabilityScenario =
  | "ready"
  | "lazyStart"
  | "workerFailed"
  | "cleanupPending"
  | "repairRequired"
  | "rootFailed"
  | "syncFault"
  | "recover"
  | "stopping";

export interface BrowserMockCapabilityDirectory extends Pick<
  FormatCapabilityStoreDependencies,
  "listen" | "read" | "retry"
> {
  /** Apply one atomic change, bump the revision and emit the invalidation hint. */
  publish(mutate: (draft: MutableMockDirectory) => void): void;
  /** Emit the hint again without a change (duplicate/old-event coverage). */
  emitHint(revision?: number): void;
  /** Make reads fail until `recover`; a synchronization fault in the realm. */
  breakReads(): void;
  restoreReads(): void;
  play(scenario: BrowserMockCapabilityScenario): void;
  current(): unknown;
  readonly defaultEntryReference: string;
}

export interface BrowserMockCapabilityOptions {
  /** How the default Worker starts; the ordinary fixture starts ready. */
  readonly initialStatus?: WorkerAvailabilityStatus;
  readonly schedule?: (run: () => void, delayMs: number) => void;
  readonly streamId?: string;
}

export const BROWSER_MOCK_WORKER_ENTRY_REFERENCE = "worker-entry-browser-mock";

function scheduleWithTimers(run: () => void, delayMs: number): void {
  setTimeout(run, delayMs);
}

export function createBrowserMockCapabilityDirectory(
  options: BrowserMockCapabilityOptions = {},
): BrowserMockCapabilityDirectory {
  const schedule = options.schedule ?? scheduleWithTimers;
  const identity = FORMAT_PLUGIN_EXPECTED_STARTUP_IDENTITIES[0];
  if (identity === undefined) throw new Error("Generated startup identities are empty");
  const initialStatus = options.initialStatus ?? "ready";
  const state: MutableMockDirectory = {
    streamId: options.streamId ?? "availability-browser-mock",
    revision: 1,
    rootStatus: "ready",
    rootDiagnostics: [],
    workers: [{
      entryReference: BROWSER_MOCK_WORKER_ENTRY_REFERENCE,
      entryId: "default-format-worker",
      displayName: "Prisena Default Format Worker",
      stateRevision: 1,
      launchPolicy: "lazy",
      status: initialStatus,
      recovery: "none",
      epochReference: initialStatus === "ready" ? `${BROWSER_MOCK_WORKER_ENTRY_REFERENCE}:1` : null,
      epochOrdinal: initialStatus === "ready" ? 1 : 0,
      expectedFunctionIds: ALL_FORMAT_FUNCTION_IDS,
      verified: initialStatus !== "checking",
      diagnostics: [],
    }],
  };
  const handlers = new Set<(payload: unknown) => void>();
  let readsBroken = false;
  let generation = 0;

  function project(): unknown {
    return {
      schemaVersion: FORMAT_PLUGIN_CAPABILITY_DIRECTORY_SCHEMA_VERSION,
      streamId: state.streamId,
      revision: String(state.revision),
      root: {
        status: state.rootStatus,
        startupContract: {
          startupContractVersion: identity.startupContractVersion,
          startupContractDigestSha256: identity.startupContractDigestSha256,
        },
        functionCatalogSha256: identity.functionCatalogSha256,
        diagnostics: state.rootDiagnostics.map((diagnostic) => ({ ...diagnostic })),
      },
      workers: state.workers.map((worker) => ({
        entryReference: worker.entryReference,
        entryId: worker.entryId,
        displayName: worker.displayName,
        stateRevision: String(worker.stateRevision),
        launchPolicy: worker.launchPolicy,
        status: worker.status,
        recovery: worker.recovery,
        ...(worker.epochReference === null ? {} : { epochReference: worker.epochReference }),
        expectedFunctionIds: [...worker.expectedFunctionIds],
        ...(worker.verified
          ? {
              verifiedPackageId: "prisena.default-worker.browser-mock",
              verifiedWorkerGroupId: mockProviderId,
            }
          : {}),
        verifiedFormatIds: worker.verified ? MANAGED_FORMAT_CATALOG.map((format) => format.formatId) : [],
        verifiedFunctionIds: worker.verified ? [...worker.expectedFunctionIds] : [],
        diagnostics: worker.diagnostics.map((diagnostic) => ({ ...diagnostic })),
      })),
      implementations: [],
    };
  }

  function emit(revision: number): void {
    const payload = { streamId: state.streamId, revision: String(revision) };
    for (const handler of [...handlers]) handler(payload);
  }

  function publish(mutate: (draft: MutableMockDirectory) => void): void {
    mutate(state);
    state.revision += 1;
    emit(state.revision);
  }

  function worker(): MutableMockWorkerEntry {
    const entry = state.workers[0];
    if (entry === undefined) throw new Error("Browser Mock directory has no worker");
    return entry;
  }

  function fail(recovery: WorkerRecoveryState, code: StartupAdmissionDiagnostic["code"]): void {
    publish((draft) => {
      const entry = draft.workers[0]!;
      entry.status = "failed";
      entry.recovery = recovery;
      entry.epochReference = null;
      entry.verified = code !== "artifactIdentityMismatch";
      entry.stateRevision += 1;
      entry.diagnostics = [{ code, subject: entry.entryId }];
    });
  }

  function startAfterDelay(startedGeneration: number): void {
    schedule(() => {
      if (generation !== startedGeneration || worker().status !== "checking") return;
      publish((draft) => {
        const entry = draft.workers[0]!;
        entry.status = entry.launchPolicy === "lazy" ? "notStarted" : "starting";
        entry.verified = true;
        entry.stateRevision += 1;
      });
      if (worker().status === "starting") finishStart(startedGeneration);
    }, 600);
  }

  function finishStart(startedGeneration: number): void {
    schedule(() => {
      if (generation !== startedGeneration || worker().status !== "starting") return;
      publish((draft) => {
        const entry = draft.workers[0]!;
        entry.epochOrdinal += 1;
        entry.epochReference = `${entry.entryReference}:${entry.epochOrdinal}`;
        entry.status = "ready";
        entry.stateRevision += 1;
      });
    }, 700);
  }

  function beginLazyStart(startedGeneration: number): void {
    publish((draft) => {
      const entry = draft.workers[0]!;
      entry.status = "starting";
      entry.stateRevision += 1;
    });
    finishStart(startedGeneration);
  }

  return {
    defaultEntryReference: BROWSER_MOCK_WORKER_ENTRY_REFERENCE,
    async listen(handler) {
      handlers.add(handler);
      return () => {
        handlers.delete(handler);
      };
    },
    async read() {
      if (readsBroken) throw new Error("formatCapabilityDirectoryUnavailable");
      return project();
    },
    async retry(request) {
      const entry = state.workers.find((candidate) => candidate.entryReference === request.entryReference);
      if (entry === undefined) throw new Error("formatCapabilityEntryUnknown");
      if (request.stateRevision !== String(entry.stateRevision)) {
        throw new Error("formatCapabilityStateRevisionStale");
      }
      if (entry.status !== "failed" || entry.recovery !== "retryable") {
        throw new Error("formatCapabilityRetryNotAllowed");
      }
      generation += 1;
      const startedGeneration = generation;
      publish((draft) => {
        const target = draft.workers[0]!;
        target.status = "checking";
        target.recovery = "none";
        target.diagnostics = [];
        target.stateRevision += 1;
      });
      schedule(() => {
        if (generation !== startedGeneration || worker().status !== "checking") return;
        publish((draft) => {
          const target = draft.workers[0]!;
          target.status = "starting";
          target.verified = true;
          target.stateRevision += 1;
        });
        finishStart(startedGeneration);
      }, 500);
      return project();
    },
    publish,
    emitHint(revision = state.revision) {
      emit(revision);
    },
    breakReads() {
      readsBroken = true;
    },
    restoreReads() {
      readsBroken = false;
    },
    play(scenario) {
      generation += 1;
      const startedGeneration = generation;
      switch (scenario) {
        case "ready":
          readsBroken = false;
          publish((draft) => {
            draft.rootStatus = "ready";
            draft.rootDiagnostics = [];
            const entry = draft.workers[0]!;
            entry.status = "ready";
            entry.recovery = "none";
            entry.verified = true;
            entry.diagnostics = [];
            entry.epochOrdinal += 1;
            entry.epochReference = `${entry.entryReference}:${entry.epochOrdinal}`;
            entry.stateRevision += 1;
          });
          return;
        case "lazyStart":
          publish((draft) => {
            const entry = draft.workers[0]!;
            entry.status = "checking";
            entry.recovery = "none";
            entry.verified = false;
            entry.diagnostics = [];
            entry.epochReference = null;
            entry.stateRevision += 1;
          });
          startAfterDelay(startedGeneration);
          schedule(() => {
            if (generation === startedGeneration && worker().status === "notStarted") {
              beginLazyStart(startedGeneration);
            }
          }, 1400);
          return;
        case "workerFailed":
          fail("retryable", "workerProtocolFailure");
          return;
        case "cleanupPending":
          fail("cleanupPending", "workerLaunchFailed");
          schedule(() => {
            if (generation !== startedGeneration || worker().recovery !== "cleanupPending") return;
            publish((draft) => {
              const entry = draft.workers[0]!;
              entry.recovery = "retryable";
              entry.stateRevision += 1;
            });
          }, 1500);
          return;
        case "repairRequired":
          fail("repairRequired", "artifactIdentityMismatch");
          return;
        case "rootFailed":
          publish((draft) => {
            draft.rootStatus = "failed";
            draft.rootDiagnostics = [{ code: "inventoryUnavailable", subject: "inventory.json" }];
          });
          return;
        case "syncFault":
          readsBroken = true;
          emit(state.revision + 1);
          return;
        case "recover":
          readsBroken = false;
          publish(() => {});
          return;
        case "stopping":
          publish((draft) => {
            draft.rootStatus = "stopping";
            const entry = draft.workers[0]!;
            entry.status = "stopping";
            entry.stateRevision += 1;
          });
          return;
      }
    },
    current: project,
  };
}

/** The realm-wide Browser Mock instance the API layer and bootstrap share. */
let sharedBrowserMockDirectory: BrowserMockCapabilityDirectory | null = null;

export function browserMockCapabilityDirectory(): BrowserMockCapabilityDirectory {
  sharedBrowserMockDirectory ??= createBrowserMockCapabilityDirectory();
  return sharedBrowserMockDirectory;
}

/** The Worker binding a Browser Mock Session receives when it is published. */
/**
 * The Browser Mock's illustrative result, published as its producer would.
 * Only the default Parquet plugin's private Run model is the normalized
 * DataFusion result, so only that producer receives a private snapshot.
 * Every other Session keeps the development-format result and fixed pages.
 */
export function browserMockRun(overview: FileOverview, result: QueryResult): RetainedRun {
  const producer = overview.worker;
  const plugin = producer
    ? BUNDLED_PARQUET_PLUGINS.find(item => item.declaration.providerId === producer.workerGroupId
      && item.declaration.targetKind === overview.targetKind)
    : undefined;
  const query = plugin?.declaration.legacyDefault ? plugin.contributions.query : undefined;
  if (!producer || !query) return result;
  return Object.freeze({
    kind: "plugin" as const,
    providerId: producer.workerGroupId,
    runId: result.runId,
    status: "completed" as const,
    durationMs: result.durationMs,
    sql: result.sql,
    targetBinding: result.targetBinding,
    privateResult: result,
    offeredRunPageKeys: admitOfferedRunPages(query, result),
  });
}

export function browserMockWorkerPresentationBinding(): {
  workerGroupId: string;
  entryReference: string;
  epochReference: string;
} | null {
  const directory = browserMockCapabilityDirectory().current() as {
    workers: { entryReference: string; epochReference?: string }[];
  };
  const entry = directory.workers[0];
  if (entry?.epochReference === undefined) return null;
  return {
    workerGroupId: mockProviderId,
    entryReference: entry.entryReference,
    epochReference: entry.epochReference,
  };
}
