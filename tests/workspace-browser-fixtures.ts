import type {
  BrowserEntry,
  BrowserEvent,
  BrowserEventBody,
  BrowserRemoval,
  BrowserViewStatus,
  BrowserViewVersion,
} from "../src/generated/wire/types";
import { utf8ByteLength } from "../src/api/wire";

/** Lowercase continuous hex of a name's UTF-8 bytes, as native sends raw names. */
export function hex(text: string): string {
  return [...new TextEncoder().encode(text)].map((byte) => byte.toString(16).padStart(2, "0")).join("");
}

export function entry(id: string, name = id, extra: Partial<BrowserEntry> = {}): BrowserEntry {
  return {
    displayId: id,
    name: { display: name, rawHex: hex(name) },
    facet: "name",
    kind: "file",
    observationGeneration: 1,
    recognition: { kind: "notTarget" },
    ...extra,
  };
}

export function directoryEntry(id: string, name: string, bindingEpoch: number, extra: Partial<BrowserEntry> = {}) {
  return entry(id, name, { kind: "directory", directoryBindingEpoch: bindingEpoch, ...extra });
}

export function status(overrides: Partial<BrowserViewStatus> = {}): BrowserViewStatus {
  return {
    root: { kind: "active" },
    coverage: {
      scope: { kind: "queriedDirectory" },
      traversal: { kind: "completedTraversal", basis: { kind: "serverReported" } },
      progress: { kind: "available" },
      observedEntries: 0,
      unrepresentableEntries: 0,
      clientSkippedEntries: 0,
    },
    freshness: {
      state: { kind: "observed" },
      leaseAcquisition: "noCredential",
      calibrationMode: "budgetedWhileActivated",
    },
    navigation: {
      mode: "residentWindow",
      relocation: "sourceKeySeek",
      comparator: "utf8UnsignedBytes",
      capabilityEpoch: 1,
      qualification: { client: "supported", server: "supported", configuration: "supported", application: "notQualified" },
    },
    ...overrides,
  };
}

export function withNavigation(base: BrowserViewStatus, navigation: Partial<BrowserViewStatus["navigation"]>): BrowserViewStatus {
  return { ...base, navigation: { ...base.navigation, ...navigation } };
}

export function event(lease: string, epoch: number, sequence: number, body: BrowserEventBody): BrowserEvent {
  return { lease, epoch, sequence, body };
}

export function complete(entries: readonly BrowserEntry[], state = status()): BrowserEventBody {
  return { kind: "snapshot", snapshot: { kind: "complete", window: { entries, status: state } } };
}

export function patch(
  baseSequence: number,
  change: { upserts?: readonly BrowserEntry[]; removals?: readonly BrowserRemoval[]; order: readonly string[] },
  state = status(),
): BrowserEventBody {
  return {
    kind: "patch",
    patch: { baseSequence, upserts: change.upserts ?? [], removals: change.removals ?? [], order: change.order, status: state },
  };
}

export function statusEvent(committedView: BrowserViewVersion | null, state = status()): BrowserEventBody {
  return { kind: "status", status: { ...(committedView ? { committedView } : {}), state } };
}

export function resetRequired(resetId = "reset-1", reason: "slowConsumer" | "sequenceGap" = "slowConsumer"): BrowserEventBody {
  return { kind: "resetRequired", reset: { resetId, reason } };
}

/** A segmented snapshot's events from `firstSequence`, with its exact encoded chunk total. */
export function segmented(
  lease: string,
  epoch: number,
  firstSequence: number,
  snapshotId: string,
  chunks: readonly (readonly BrowserEntry[])[],
  state = status(),
): BrowserEvent[] {
  const chunkEvents = chunks.map((entries, ordinal) => event(lease, epoch, firstSequence + 1 + ordinal, {
    kind: "snapshot",
    snapshot: { kind: "chunk", snapshotId, ordinal, entries },
  }));
  const totalEncodedBytes = chunkEvents.reduce((sum, item) => sum + encodedBytes(item), 0);
  return [
    event(lease, epoch, firstSequence, {
      kind: "snapshot",
      snapshot: {
        kind: "begin",
        snapshotId,
        totalRows: chunks.reduce((sum, rows) => sum + rows.length, 0),
        totalEncodedBytes,
        chunks: chunks.length,
        status: state,
      },
    }),
    ...chunkEvents,
    event(lease, epoch, firstSequence + 1 + chunks.length, { kind: "snapshot", snapshot: { kind: "end", snapshotId } }),
  ];
}

export function encodedBytes(value: BrowserEvent): number {
  return utf8ByteLength(JSON.stringify(value));
}
