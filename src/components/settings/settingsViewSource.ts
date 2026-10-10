import {
  applyApplicationSettingsMutation,
  connectApplicationSettingsChanges,
  readApplicationSettings,
  type ApplicationSettingsView,
} from "../../applicationSettings";

const nativeSettings = {
  read: readApplicationSettings,
  mutate: applyApplicationSettingsMutation,
  connect: connectApplicationSettingsChanges,
};

/** All SettingsWindow replies and events enter through this lifetime. */
export function createSettingsViewSource(
  publish: (view: ApplicationSettingsView) => void,
  transport: typeof nativeSettings = nativeSettings,
) {
  let generation = 0;
  let active = false;
  let clock = 0;
  let view: ApplicationSettingsView | null = null;
  let viewTicket = 0;
  type Reading = ApplicationSettingsView["workerJobs"]["queryResources"][number];
  const order = new Map<string, { ticket: number; sequence: number }>();
  const identity = (reading: Reading) => JSON.stringify([
    reading.worker.workerGroupId, reading.worker.entryReference, reading.worker.epochReference,
  ]);
  const unknown = (reading: Reading): Reading => ({ ...reading, status: null, readDocumentRevision: null });
  const adopt = (next: ApplicationSettingsView, owner: number, ticket: number, explicit: boolean) => {
    if (!active || owner !== generation || (view && next.documentRevision < view.documentRevision)) return;
    const previous = new Map(view?.workerJobs.queryResources.map((reading) => [reading.worker.workerGroupId, reading]));
    const incoming = new Map(next.workerJobs.queryResources.map((reading) => [reading.worker.workerGroupId, reading]));
    const readings: Reading[] = [];
    for (const producer of new Set([...previous.keys(), ...incoming.keys()])) {
      const before = previous.get(producer);
      const after = incoming.get(producer);
      const last = order.get(producer) ?? { ticket: viewTicket, sequence: 0 };
      const retain = () => before && readings.push(before.readDocumentRevision === next.documentRevision ? before : unknown(before));
      if (!after) {
        if (explicit && ticket >= last.ticket) order.delete(producer);
        else if (explicit) retain();
        else if (before) {
          readings.push(unknown(before));
          order.set(producer, { ...last, ticket: Math.max(ticket, last.ticket) });
        }
      } else if (!before || identity(before) !== identity(after)) {
        // Epochs and entry identities have no ordering. Only an explicit
        // request issued after the last observation may replace this binding.
        if ((!view || explicit) && ticket >= last.ticket) {
          readings.push(after);
          order.set(producer, { ticket, sequence: after.status?.readingSequence ?? 0 });
        } else if (explicit) retain();
        else {
          readings.push(unknown(before ?? after));
          order.set(producer, { ...last, ticket: Math.max(ticket, last.ticket) });
        }
      } else if (after.status !== null) {
        if (before.status === null && (!explicit || ticket < last.ticket)) retain();
        else if (after.status.readingSequence > last.sequence
          || (before.status === null && after.status.readingSequence === last.sequence)) {
          readings.push(after);
          order.set(producer, { ticket: Math.max(ticket, last.ticket), sequence: after.status.readingSequence });
        } else retain();
      } else if (ticket >= last.ticket) {
        readings.push(after);
        // Remember the high-water mark even while the reading is unavailable.
        order.set(producer, { ...last, ticket });
      } else retain();
    }
    const base = view && view.documentRevision === next.documentRevision && ticket < viewTicket ? view : next;
    // Native policy checks have their own observation order. A delayed
    // broadcast is not newer merely because it arrived after Refresh.
    const appearanceReading = view && view.documentRevision === next.documentRevision
      && view.appearance.highRefreshRateApplicationSequence >= next.appearance.highRefreshRateApplicationSequence
      ? view.appearance : next.appearance;
    view = { ...base, appearance: { ...base.appearance,
      highRefreshRateApplication: appearanceReading.highRefreshRateApplication,
      highRefreshRateApplicationSequence: appearanceReading.highRefreshRateApplicationSequence,
    }, workerJobs: { ...base.workerJobs, queryResources: readings } };
    viewTicket = Math.max(viewTicket, ticket);
    publish(view);
  };
  return {
    start() { active = true; generation += 1; },
    stop() { active = false; generation += 1; },
    async read() {
      const owner = generation;
      const ticket = ++clock;
      adopt(await transport.read(), owner, ticket, true);
    },
    async mutate(...args: Parameters<typeof applyApplicationSettingsMutation>) {
      const owner = generation;
      const ticket = ++clock;
      adopt(await transport.mutate(...args), owner, ticket, true);
    },
    connect() {
      const owner = generation;
      return transport.connect((next) => adopt(next, owner, ++clock, false));
    },
  };
}
