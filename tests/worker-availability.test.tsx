import { describe, expect, test } from "bun:test";
import { renderToStaticMarkup } from "react-dom/server";
import { StatusBar } from "../src/components/workbench/StatusBar";
import {
  WorkerAvailabilityPanel,
  announceWorkerTransition,
  summarizeWorkerAvailability,
} from "../src/components/workbench/WorkerAvailabilitySummary";
import {
  FormatFrontendProvider,
  createFormatCapabilityStore,
  type FormatCapabilityRealmState,
  type FormatCapabilityStore,
} from "../src/formats/frontend";
import { I18nProvider } from "../src/i18n";
import { en } from "../src/i18n/en";
import {
  ENTRY,
  directoryWire,
  failedWorkerWire,
  workerWire,
  type WireRecord,
} from "./formatCapabilityFixtures";

async function realm(
  wire: WireRecord | (() => Promise<unknown>),
): Promise<{ store: FormatCapabilityStore; state: FormatCapabilityRealmState }> {
  const store = createFormatCapabilityStore({
    listen: async () => () => {},
    read: typeof wire === "function" ? wire : async () => wire,
    retry: async () => (typeof wire === "function" ? wire() : wire),
  });
  await store.start();
  return { store, state: store.getSnapshot() };
}

function t(key: keyof typeof en, params: Record<string, string | number> = {}): string {
  return en[key].replace(/\{([A-Za-z][A-Za-z0-9]*)\}/g, (match, name: string) => String(params[name] ?? match));
}

function statusWorker(status: string, overrides: WireRecord = {}): WireRecord {
  const worker = workerWire({ status, ...overrides });
  if (status !== "ready") delete worker.epochReference;
  if (status === "checking") {
    worker.verifiedFormatIds = [];
    worker.verifiedFunctionIds = [];
  }
  return worker;
}

function renderPanel(store: FormatCapabilityStore, state: FormatCapabilityRealmState): string {
  return renderToStaticMarkup(
    <I18nProvider locale="en">
      <WorkerAvailabilityPanel realm={state} store={store} focusEntry={null} />
    </I18nProvider>,
  );
}

describe("Worker Availability summary", () => {
  test("summarizes every directory state in one bounded sentence", async () => {
    const cases: Array<[WireRecord[] | WireRecord, string, string]> = [
      [[workerWire()], "ready", "workerAvailability.summaryReadyOne"],
      [[statusWorker("notStarted")], "muted", "workerAvailability.summaryNotStarted"],
      [[statusWorker("checking")], "busy", "workerAvailability.summaryChecking"],
      [[statusWorker("starting")], "busy", "workerAvailability.summaryStarting"],
      [[failedWorkerWire()], "failed", "workerAvailability.summaryFailed"],
      [[statusWorker("stopping")], "muted", "workerAvailability.summaryStopping"],
      [[], "muted", "workerAvailability.noWorkers"],
      [directoryWire({ root: { ...(directoryWire().root as WireRecord), status: "failed" } }, []), "failed", "workerAvailability.summaryRootFailed"],
    ];
    for (const [workers, tone, key] of cases) {
      const wire = Array.isArray(workers) ? directoryWire({}, workers) : workers;
      const { state } = await realm(wire);
      const summary = summarizeWorkerAvailability(state);
      expect([summary.tone, summary.key] as string[]).toEqual([tone, key]);
    }
    const failed = summarizeWorkerAvailability((await realm(directoryWire({}, [failedWorkerWire()]))).state);
    expect(failed.params).toEqual({ workers: "1 Worker", formats: "8 formats" });
    const syncing = createFormatCapabilityStore({
      listen: async () => () => {},
      read: () => new Promise(() => {}),
      retry: async () => directoryWire(),
    });
    expect(summarizeWorkerAvailability(syncing.getSnapshot())).toEqual({ tone: "busy", key: "workerAvailability.summarySyncing" });
    const faulted = await realm(async () => {
      throw new Error("formatCapabilityDirectoryUnavailable");
    });
    expect(summarizeWorkerAvailability(faulted.state)).toEqual({ tone: "fault", key: "workerAvailability.summarySyncFault" });
  });

  test("announces politely except when a previously requestable Worker fails", async () => {
    const ready = (await realm(directoryWire())).state;
    const failed = (await realm(directoryWire({ revision: "2" }, [failedWorkerWire()]))).state;
    const checking = (await realm(directoryWire({ revision: "3" }, [statusWorker("checking")]))).state;
    expect(announceWorkerTransition(null, ready, t)).toBeNull();
    expect(announceWorkerTransition(ready, failed, t)).toEqual({
      text: "Format Worker Prisena Default Format Worker failed.",
      alert: true,
    });
    expect(announceWorkerTransition(failed, checking, t)).toEqual({
      text: "Format Worker Prisena Default Format Worker is Checking.",
      alert: false,
    });
    expect(announceWorkerTransition(checking, ready, t)).toEqual({
      text: "Format Worker Prisena Default Format Worker is ready.",
      alert: false,
    });
    expect(announceWorkerTransition(ready, ready, t)).toBeNull();
    const faulted = (await realm(async () => {
      throw new Error("formatCapabilityDirectoryUnavailable");
    })).state;
    expect(announceWorkerTransition(ready, faulted, t)).toEqual({
      text: "Format Worker status is out of sync.",
      alert: false,
    });
  });

  test("renders the Status Bar item with its tone and accessible name in every Window", async () => {
    const { store } = await realm(directoryWire({}, [failedWorkerWire()]));
    const markup = renderToStaticMarkup(
      <I18nProvider locale="en">
        <FormatFrontendProvider store={store}>
          <StatusBar overview={null} queryRunning={false} browserPreview />
        </FormatFrontendProvider>
      </I18nProvider>,
    );
    expect(markup).toContain('class="status-bar__workers"');
    expect(markup).toContain('data-tone="failed"');
    expect(markup).toContain('aria-label="Format Workers"');
    expect(markup).toContain("1 Worker failed · 8 formats affected");
    expect(markup).toContain('aria-expanded="false"');
    expect(markup).toContain("Browser mock");
  });

  test("offers Retry only for failed and retryable, disables it during cleanup and guides repair", async () => {
    const retryable = await realm(directoryWire({}, [failedWorkerWire("retryable")]));
    let markup = renderPanel(retryable.store, retryable.state);
    expect(markup).toContain('data-retry="retryable"');
    expect(markup).not.toContain('aria-disabled="true"');
    expect(markup).toContain("Retry Worker");
    expect(markup).toContain("workerProtocolFailure · default-format-worker");
    expect(markup).toContain('data-entry-reference="worker-entry-test"');
    expect(markup).toContain("Directory revision 1");

    const cleanup = await realm(directoryWire({}, [failedWorkerWire("cleanupPending")]));
    markup = renderPanel(cleanup.store, cleanup.state);
    expect(markup).toContain('data-retry="cleanupPending"');
    expect(markup).toContain('aria-disabled="true"');
    expect(markup).toContain("Cleaning up the failed process");

    const repair = await realm(directoryWire({}, [failedWorkerWire("repairRequired")]));
    markup = renderPanel(repair.store, repair.state);
    expect(markup).not.toContain("data-retry=");
    expect(markup).toContain("retry cannot fix this failure");

    for (const status of ["ready", "checking", "notStarted", "starting", "stopping"]) {
      const healthy = await realm(directoryWire({}, [statusWorker(status)]));
      expect(renderPanel(healthy.store, healthy.state)).not.toContain("Retry Worker");
    }
  });

  test("explains rejected declarations, root failure and synchronization faults without raw detail", async () => {
    const rejected = await realm(directoryWire({}, [workerWire({
      expectedFunctionIds: ["parquet.open"],
      verifiedFormatIds: ["parquet"],
      verifiedFunctionIds: ["parquet.open"],
    })]));
    let markup = renderPanel(rejected.store, rejected.state);
    expect(markup).toContain('data-rejected="true"');
    expect(markup).toContain("rejected the Worker&#x27;s declarations (incompleteFunctionClosure)");
    expect(markup).not.toContain("Retry Worker");

    const root = await realm(directoryWire({
      root: {
        ...(directoryWire().root as WireRecord),
        status: "failed",
        diagnostics: [{ code: "inventoryUnavailable", subject: "inventory.json" }],
      },
    }, []));
    markup = renderPanel(root.store, root.state);
    expect(markup).toContain('data-root-notice="failed"');
    expect(markup).toContain("Installation unavailable");
    expect(markup).toContain("inventoryUnavailable · inventory.json");
    expect(markup).toContain("names no format Worker");

    const faulted = await realm(async () => {
      throw new Error("credential=/secret/token");
    });
    markup = renderPanel(faulted.store, faulted.state);
    expect(markup).toContain('data-root-notice="syncFault"');
    expect(markup).toContain("Refresh status");
    expect(markup).not.toContain("secret");
  });

  test("retrying applies the returned projection and moves the entry out of the failed state", async () => {
    let current: WireRecord = directoryWire({ revision: "2" }, [failedWorkerWire("retryable")]);
    const store = createFormatCapabilityStore({
      listen: async () => () => {},
      read: async () => current,
      retry: async (request) => {
        expect(request).toEqual({ entryReference: ENTRY, stateRevision: "3" });
        current = directoryWire({ revision: "3" }, [statusWorker("checking", { stateRevision: "4" })]);
        return current;
      },
    });
    await store.start();
    const outcome = await store.retryWorker(ENTRY, "3");
    expect(outcome).toEqual({ kind: "applied" });
    const markup = renderPanel(store, store.getSnapshot());
    expect(markup).toContain('data-status="checking"');
    expect(markup).not.toContain("Retry Worker");
    expect(markup).toContain("No current epoch");
  });
});
