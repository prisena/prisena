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
import { messages as en } from "../src/i18n";
import {
  directoryWire,
  failedWorkerWire,
  workerWire,
  type WireRecord,
} from "./formatCapabilityFixtures";
import { buttonsNamed, elementWith, labelled, openingTag, textOf } from "./markupQueries";

/** A realm synced from `wire`, or one whose every directory read fails with it. */
async function realm(
  wire: WireRecord | Error,
): Promise<{ store: FormatCapabilityStore; state: FormatCapabilityRealmState }> {
  const read = async () => {
    if (wire instanceof Error) throw wire;
    return wire;
  };
  const store = createFormatCapabilityStore({
    listen: async () => () => {},
    read,
    retry: read,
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
    expect(failed.params).toEqual({ workers: "1 Worker", formats: "1 format" });
    const syncing = createFormatCapabilityStore({
      listen: async () => () => {},
      read: () => new Promise(() => {}),
      retry: async () => directoryWire(),
    });
    expect(summarizeWorkerAvailability(syncing.getSnapshot())).toEqual({ tone: "busy", key: "workerAvailability.summarySyncing" });
    const faulted = await realm(new Error("formatCapabilityDirectoryUnavailable"));
    expect(summarizeWorkerAvailability(faulted.state)).toEqual({ tone: "fault", key: "workerAvailability.summarySyncFault" });
  });

  test("announces politely except when a previously requestable Worker fails", async () => {
    const ready = (await realm(directoryWire())).state;
    const failed = (await realm(directoryWire({ revision: "2" }, [failedWorkerWire()]))).state;
    const starting = (await realm(directoryWire({ revision: "3" }, [statusWorker("starting")]))).state;
    expect(announceWorkerTransition(null, ready, t)).toBeNull();
    expect(announceWorkerTransition(ready, failed, t)).toEqual({
      text: "Format Worker parquet failed.",
      alert: true,
    });
    expect(announceWorkerTransition(failed, starting, t)).toEqual({
      text: "Format Worker parquet is Starting.",
      alert: false,
    });
    expect(announceWorkerTransition(starting, ready, t)).toEqual({
      text: "Format Worker parquet is ready.",
      alert: false,
    });
    expect(announceWorkerTransition(ready, ready, t)).toBeNull();
    const faulted = (await realm(new Error("formatCapabilityDirectoryUnavailable"))).state;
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
          <StatusBar queryRunning={false} browserPreview />
        </FormatFrontendProvider>
      </I18nProvider>,
    );
    const workers = openingTag(markup, "aria-label", "Format Workers");
    expect(buttonsNamed(markup, "Format Workers")).toHaveLength(1);
    expect(workers).toContain('data-tone="failed"');
    expect(textOf(labelled(markup, "Format Workers"))).toBe("1 Worker failed · 1 format affected");
    expect(workers).toContain('aria-expanded="false"');
    expect(markup).toContain("Browser mock");
  });

  test("offers Retry only for failed and retryable, disables it during cleanup and guides repair", async () => {
    const retryable = await realm(directoryWire({}, [failedWorkerWire("retryable")]));
    let markup = renderPanel(retryable.store, retryable.state);
    expect(buttonsNamed(markup, "Retry Worker")).toHaveLength(1);
    expect(markup).not.toContain('aria-disabled="true"');
    expect(markup).toContain("Prisena could not communicate with the Format Worker.");
    expect(markup).toContain("workerProtocolFailure · parquet");
    expect(openingTag(markup, "aria-label", "parquet")).toContain('data-entry-reference="worker-entry-test"');
    expect(markup).toContain("Directory revision 1");

    const cleanup = await realm(directoryWire({}, [failedWorkerWire("cleanupPending")]));
    markup = renderPanel(cleanup.store, cleanup.state);
    const [pending] = buttonsNamed(markup, "Retry Worker");
    expect(pending).toContain('aria-disabled="true"');
    expect(markup).toContain("Cleaning up the failed process");

    const repair = await realm(directoryWire({}, [failedWorkerWire("repairRequired")]));
    markup = renderPanel(repair.store, repair.state);
    expect(buttonsNamed(markup, "Retry Worker")).toEqual([]);
    expect(markup).toContain("retry cannot fix this failure");

    for (const status of ["ready", "notStarted", "starting", "stopping"] as const) {
      const healthy = await realm(directoryWire({}, [statusWorker(status)]));
      markup = renderPanel(healthy.store, healthy.state);
      expect(markup).not.toContain("Retry Worker");
      // Every state is named on its row, and only a ready Worker has an epoch.
      const row = textOf(labelled(markup, "parquet"));
      expect(row).toContain(t(`workerAvailability.status.${status}`));
      expect(row.includes("No current epoch")).toBe(status !== "ready");
    }
  });

  test("explains rejected declarations, root failure and synchronization faults without raw detail", async () => {
    const rejected = await realm(directoryWire({}, [workerWire({
      expectedFunctionIds: ["parquet.open"],
      verifiedFormatIds: ["parquet"],
      verifiedFunctionIds: ["parquet.open"],
    })]));
    let markup = renderPanel(rejected.store, rejected.state);
    expect(textOf(labelled(markup, "parquet"))).toContain("rejected the Worker's declarations (incompleteFunctionClosure)");
    expect(markup).not.toContain("Retry Worker");

    const root = await realm(directoryWire({
      root: {
        ...(directoryWire().root as WireRecord),
        status: "failed",
        diagnostics: [{ code: "missingWorkerArtifact", subject: "prisena-default-worker" }],
      },
    }, []));
    markup = renderPanel(root.store, root.state);
    const rootNotice = textOf(elementWith(markup, "role", "status"));
    expect(rootNotice).toContain("Installation unavailable");
    expect(rootNotice).toContain("Prisena could not find its Format Worker.");
    expect(rootNotice).toContain("missingWorkerArtifact · prisena-default-worker");
    expect(markup).toContain("compiles no format Worker");

    const foreign = await realm(directoryWire({}, [workerWire({ pluginId: "xlsx", entryId: "plugin-xlsx" })]));
    markup = renderPanel(foreign.store, foreign.state);
    expect(markup).toContain("rejected the Worker&#x27;s declarations (unknownPlugin)");

    const faulted = await realm(new Error("credential=/secret/token"));
    markup = renderPanel(faulted.store, faulted.state);
    expect(textOf(elementWith(markup, "role", "status"))).toContain("Status out of sync");
    expect(buttonsNamed(markup, "Refresh status")).toHaveLength(1);
    expect(markup).not.toContain("secret");
  });
});
