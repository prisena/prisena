import { BUILD_GENERATE, BUILD_QUERY, BUILT_FORMAT_IDS, SELECTED_PLUGIN_MANIFESTS } from "../../buildSelection";
import { formatIdOfTargetKind, type PluginManifest } from "./catalog";
import { recordedOperationClasses, type RecordedOperationClass } from "../../api/browserMockRecordings";
import {
  FORMAT_CAPABILITY_DIRECTORY_SCHEMA_VERSION,
  type CapabilityDirectoryRootStatus,
  type FormatPluginDiagnostic,
  type WorkerAvailabilityStatus,
  type WorkerRecoveryState,
} from "./directory";
import { FORMAT_OPERATION_CONTRACT_VERSION } from "./directoryVocabulary";
import type { FormatCapabilityStoreDependencies } from "./store";
import type { DocumentOverview, WorkerPresentationBinding } from "../../types";
import { pluginDeclaration } from "./pluginCapabilities";
import type { PluginDefaults } from "./registry";

/** The Settings defaults the Browser Mock realm's store last followed. */
let browserMockPluginDefaults: PluginDefaults = Object.freeze({});

/** The Browser Mock realm publishes new mock Sessions from the same defaults as its store. */
export function followBrowserMockPluginDefaults(defaults: PluginDefaults): void {
  browserMockPluginDefaults = Object.freeze({ ...defaults });
}

/**
 * The Browser Mock's producer for one format: the Settings default when it
 * names a selected plugin of that format, otherwise the format's first
 * selected plugin by `open.order`. Its epoch and displayed origin remain
 * explicitly mocked.
 */
export function browserMockDefaultPlugin(
  formatId: string,
  defaults: PluginDefaults = browserMockPluginDefaults,
): PluginManifest | undefined {
  const candidates = SELECTED_PLUGIN_MANIFESTS.filter((manifest) => manifest.formatId === formatId);
  const preferred = defaults[formatId];
  return candidates.find((manifest) => manifest.id === preferred) ?? candidates[0];
}

/**
 * The Browser Mock's stand-in for the native registry. It publishes the same
 * wire shape the native directory does and is decoded by the same strict
 * decoder and store, so browser scenarios exercise real frontend behavior.
 * It proves nothing about process loss or Window propagation, and keeps the
 * visible Browser Mock label for that reason.
 */
export interface MutableMockWorkerEntry {
  entryReference: string;
  entryId: string;
  pluginId: string;
  providerId: string;
  formatId: string;
  displayName: string;
  stateRevision: number;
  status: WorkerAvailabilityStatus;
  recovery: WorkerRecoveryState;
  epochReference: string | null;
  epochOrdinal: number;
  expectedFunctionIds: readonly string[];
  verified: boolean;
  diagnostics: FormatPluginDiagnostic[];
}

export interface MutableMockDirectory {
  streamId: string;
  revision: number;
  rootStatus: CapabilityDirectoryRootStatus;
  rootDiagnostics: FormatPluginDiagnostic[];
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
  /**
   * The recorded operation class of each document Function. The directory
   * states an implementation only for a Function with a recorded class, so
   * the mock Workbench decides what a read costs exactly as native does.
   */
  readonly operationClasses?: () => Promise<Readonly<Record<string, RecordedOperationClass>>>;
}

/** A stand-in operation contract: the Browser Mock dispatches nothing native. */
const MOCK_OPERATION_CONTRACT = Object.freeze({
  operationContractVersion: FORMAT_OPERATION_CONTRACT_VERSION,
  operationContractDigestSha256: "0".repeat(64),
  protobufDescriptorSha256: "0".repeat(64),
  semanticRevisionsSha256: "0".repeat(64),
});

export const BROWSER_MOCK_WORKER_ENTRY_REFERENCE = "worker-entry-browser-mock";

function scheduleWithTimers(run: () => void, delayMs: number): void {
  setTimeout(run, delayMs);
}

/**
 * One mocked Worker per selected plugin. Each built format's Browser Mock
 * producer comes first, so the first entry is the one scenarios drive.
 */
function mockWorkerPlugins(): readonly PluginManifest[] {
  const producers = BUILT_FORMAT_IDS.flatMap((formatId) => {
    const producer = browserMockDefaultPlugin(formatId);
    return producer === undefined ? [] : [producer];
  });
  return [
    ...producers,
    ...SELECTED_PLUGIN_MANIFESTS.filter((manifest) => !producers.includes(manifest)),
  ];
}

export function createBrowserMockCapabilityDirectory(
  options: BrowserMockCapabilityOptions = {},
): BrowserMockCapabilityDirectory {
  const schedule = options.schedule ?? scheduleWithTimers;
  const initialStatus = options.initialStatus ?? "ready";
  const state: MutableMockDirectory = {
    streamId: options.streamId ?? "availability-browser-mock",
    revision: 1,
    rootStatus: "ready",
    rootDiagnostics: [],
    workers: mockWorkerPlugins().map((manifest, index) => {
      const entryReference = index === 0
        ? BROWSER_MOCK_WORKER_ENTRY_REFERENCE : `${BROWSER_MOCK_WORKER_ENTRY_REFERENCE}-${manifest.id}`;
      return {
        entryReference,
        entryId: `plugin-${manifest.id}`,
        pluginId: manifest.id,
        providerId: manifest.providerId,
        formatId: manifest.formatId,
        displayName: manifest.id,
        stateRevision: 1,
        status: initialStatus,
        recovery: "none",
        epochReference: initialStatus === "ready" ? `${entryReference}:1` : null,
        epochOrdinal: initialStatus === "ready" ? 1 : 0,
        expectedFunctionIds: pluginDeclaration(manifest, BUILD_QUERY, BUILD_GENERATE).functionIds,
        verified: true,
        diagnostics: [],
      };
    }),
  };
  const handlers = new Set<(payload: unknown) => void>();
  let readsBroken = false;
  let generation = 0;
  let classes: Readonly<Record<string, RecordedOperationClass>> = Object.freeze({});
  let classesLoaded: Promise<void> | null = null;

  function loadClasses(): Promise<void> {
    classesLoaded ??= (options.operationClasses?.() ?? Promise.resolve(classes))
      .then((loaded) => { classes = loaded; }, () => undefined);
    return classesLoaded;
  }

  function implementations(): unknown[] {
    return state.workers.flatMap((worker) => (
      worker.verified && worker.epochReference !== null
        ? worker.expectedFunctionIds.flatMap((functionId) => {
            const operationClass = classes[functionId];
            return operationClass === undefined ? [] : [{
              entryReference: worker.entryReference,
              workerGroupId: worker.providerId,
              operationKey: `${functionId}.v1`,
              functionId,
              class: operationClass,
              operationContract: { ...MOCK_OPERATION_CONTRACT },
            }];
          })
        : []
    ));
  }

  function project(): unknown {
    return {
      schemaVersion: FORMAT_CAPABILITY_DIRECTORY_SCHEMA_VERSION,
      streamId: state.streamId,
      revision: String(state.revision),
      root: {
        status: state.rootStatus,
        diagnostics: state.rootDiagnostics.map((diagnostic) => ({ ...diagnostic })),
      },
      workers: state.workers.map((worker) => ({
        entryReference: worker.entryReference,
        entryId: worker.entryId,
        pluginId: worker.pluginId,
        displayName: worker.displayName,
        stateRevision: String(worker.stateRevision),
        status: worker.status,
        recovery: worker.recovery,
        ...(worker.epochReference === null ? {} : { epochReference: worker.epochReference }),
        expectedFunctionIds: [...worker.expectedFunctionIds],
        ...(worker.verified ? { verifiedWorkerGroupId: worker.providerId } : {}),
        verifiedFormatIds: worker.verified ? [worker.formatId] : [],
        verifiedFunctionIds: worker.verified ? [...worker.expectedFunctionIds] : [],
        diagnostics: worker.diagnostics.map((diagnostic) => ({ ...diagnostic })),
      })),
      implementations: implementations(),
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

  /** The Worker every scenario drives: the first format's Browser Mock producer. */
  function driven(draft: MutableMockDirectory = state): MutableMockWorkerEntry | undefined {
    return draft.workers[0];
  }

  function fail(recovery: WorkerRecoveryState, code: FormatPluginDiagnostic["code"]): void {
    publish((draft) => {
      const entry = driven(draft);
      if (entry === undefined) return;
      entry.status = "failed";
      entry.recovery = recovery;
      entry.epochReference = null;
      entry.verified = code !== "workerIdentityMismatch";
      entry.stateRevision += 1;
      entry.diagnostics = [{ code, subject: entry.pluginId }];
    });
  }

  function finishStart(startedGeneration: number): void {
    schedule(() => {
      if (generation !== startedGeneration || driven()?.status !== "starting") return;
      publish((draft) => {
        const entry = driven(draft);
        if (entry === undefined) return;
        entry.epochOrdinal += 1;
        entry.epochReference = `${entry.entryReference}:${entry.epochOrdinal}`;
        entry.status = "ready";
        entry.stateRevision += 1;
      });
    }, 700);
  }

  function beginLazyStart(startedGeneration: number): void {
    publish((draft) => {
      const entry = driven(draft);
      if (entry === undefined) return;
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
      await loadClasses();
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
      publish(() => {
        entry.status = "starting";
        entry.recovery = "none";
        entry.verified = true;
        entry.diagnostics = [];
        entry.stateRevision += 1;
      });
      schedule(() => {
        if (generation !== startedGeneration || entry.status !== "starting") return;
        publish(() => {
          entry.epochOrdinal += 1;
          entry.epochReference = `${entry.entryReference}:${entry.epochOrdinal}`;
          entry.status = "ready";
          entry.stateRevision += 1;
        });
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
            const entry = driven(draft);
            if (entry === undefined) return;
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
            const entry = driven(draft);
            if (entry === undefined) return;
            entry.status = "notStarted";
            entry.recovery = "none";
            entry.verified = true;
            entry.diagnostics = [];
            entry.epochReference = null;
            entry.stateRevision += 1;
          });
          schedule(() => {
            if (generation === startedGeneration && driven()?.status === "notStarted") {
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
            if (generation !== startedGeneration || driven()?.recovery !== "cleanupPending") return;
            publish((draft) => {
              const entry = driven(draft);
              if (entry === undefined) return;
              entry.recovery = "retryable";
              entry.stateRevision += 1;
            });
          }, 1500);
          return;
        case "repairRequired":
          fail("repairRequired", "workerIdentityMismatch");
          return;
        case "rootFailed":
          publish((draft) => {
            draft.rootStatus = "failed";
            draft.rootDiagnostics = [{ code: "missingWorkerArtifact", subject: "prisena-default-worker" }];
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
            const entry = driven(draft);
            if (entry === undefined) return;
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
  sharedBrowserMockDirectory ??= createBrowserMockCapabilityDirectory({
    operationClasses: () => recordedOperationClasses(SELECTED_PLUGIN_MANIFESTS.map((manifest) => manifest.id)),
  });
  return sharedBrowserMockDirectory;
}

/**
 * The selected plugin that publishes a Browser Mock Session of one target. A
 * new Open follows the Settings default; `keptProviderId` keeps an existing
 * Session's producer, as native Reopen and Open Latest do.
 */
function browserMockProducer(targetKind: string, keptProviderId?: string): PluginManifest | undefined {
  const formatId = formatIdOfTargetKind(targetKind);
  if (formatId === undefined) return undefined;
  const kept = keptProviderId === undefined ? undefined : SELECTED_PLUGIN_MANIFESTS.find(
    (manifest) => manifest.formatId === formatId && manifest.providerId === keptProviderId,
  );
  return kept ?? browserMockDefaultPlugin(formatId);
}

/** The producer's mocked Worker binding; none before its mocked epoch starts. */
function producerBinding(producer: PluginManifest): WorkerPresentationBinding | null {
  const directory = browserMockCapabilityDirectory().current() as {
    workers: { entryReference: string; pluginId: string; epochReference?: string }[];
  };
  const entry = directory.workers.find((worker) => worker.pluginId === producer.id);
  if (entry?.epochReference === undefined) return null;
  return {
    workerGroupId: producer.providerId,
    entryReference: entry.entryReference,
    epochReference: entry.epochReference,
  };
}

/**
 * One Browser Mock Session as its producer would publish it: that producer's
 * Open evidence and mocked Worker binding. `keepProducer` is Open Latest: the
 * new Session keeps the source Session's plugin.
 */
export function browserMockPublishedOverview(
  fixture: DocumentOverview,
  options: { readonly keepProducer?: boolean } = {},
): DocumentOverview {
  const producer = browserMockProducer(
    fixture.targetKind,
    options.keepProducer ? fixture.worker?.workerGroupId : undefined,
  );
  if (producer === undefined) return fixture;
  const worker = producerBinding(producer);
  return worker === null ? fixture : { ...fixture, worker };
}
