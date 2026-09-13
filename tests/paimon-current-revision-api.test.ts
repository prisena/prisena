import { describe, expect, test } from "bun:test";
import { inspectorApi } from "../src/api";
import {
  browserPaimonAccountPage,
  browserPaimonAccountPageWire,
  browserPaimonCurrentRevisionRoot,
  browserPaimonCurrentRevisionWire,
} from "../src/api/paimonBrowserFixtures";
import { mockPaimonOverview } from "../src/mockData";
import type { PaimonAccountPageRequest } from "../src/types";

const request: PaimonAccountPageRequest = {
  kind: "dataFileIdentities",
  parent: null,
  offset: 0,
  limit: 100,
};

describe("Paimon Current Revision inspector API", () => {
  test("serves explicit browserMock root and bounded pages", async () => {
    const picked = await inspectorApi.pickPaimonTable("open-current-browser");
    if (picked.file?.targetKind !== "paimonTable") throw new Error("expected Paimon");
    const root = await inspectorApi.getPaimonCurrentRevisionAccount(
      picked.file.sessionId,
    );
    expect(root.origin).toBe("browserMock");
    expect(root.targetRevision.sourceRevision).toBe(picked.file.sourceRevision);

    const page = await inspectorApi.getPaimonAccountPage(
      picked.file.sessionId,
      request,
    );
    expect(page.origin).toBe("browserMock");
    expect(page.kind).toBe("dataFileIdentities");
    expect(page.items.length).toBeGreaterThan(0);

    const snapshot = root.targetRevision.snapshotValue;
    if (!snapshot) throw new Error("mock Snapshot value missing");
    const retained = await inspectorApi.getPaimonRetainedValue(
      picked.file.sessionId,
      snapshot.retainedValueReference,
    );
    expect(retained.kind).toBe("snapshotJson");
    expect(retained.total).toBe(snapshot.totalBytes);
  });

  test("opens the Current Revision walk-minted data identity as a fresh target", async () => {
    const picked = await inspectorApi.pickPaimonTable("open-current-data-file");
    if (picked.file?.targetKind !== "paimonTable") throw new Error("expected Paimon");
    const page = await inspectorApi.getPaimonAccountPage(
      picked.file.sessionId,
      request,
    );
    if (page.kind !== "dataFileIdentities") throw new Error("identity page");
    const identity = page.items.find((item) => item.fileReference !== null);
    if (!identity?.fileReference) throw new Error("authorized identity");

    const opened = await inspectorApi.openPaimonDataFileAsTarget(
      picked.file.sessionId,
      identity.fileReference,
      "open-current-data-file-child",
    );
    expect(opened.targetKind).toBe("parquetFile");
    expect(opened.sessionId).not.toBe(picked.file.sessionId);
    await expect(inspectorApi.openPaimonDataFileAsTarget(
      picked.file.sessionId,
      "paimon-file-forged-0",
      "open-current-data-file-forged",
    )).rejects.toThrow("validated walk");
  });

  test("invokes native commands with closed requests and forces native origin", async () => {
    const previous = Object.getOwnPropertyDescriptor(globalThis, "window");
    const calls: Array<{ command: string; args: unknown }> = [];
    Object.defineProperty(globalThis, "window", {
      configurable: true,
      value: {
        __TAURI_INTERNALS__: {
          invoke: async (command: string, args: unknown) => {
            calls.push({ command, args });
            if (command === "get_paimon_current_revision_account") {
              return {
                ...(browserPaimonCurrentRevisionWire(mockPaimonOverview) as object),
                origin: { kind: "native" },
              };
            }
            if (command === "get_paimon_account_page") {
              return browserPaimonAccountPageWire(mockPaimonOverview, request);
            }
            throw new Error(`unexpected ${command}`);
          },
        },
      },
    });

    try {
      const root = await inspectorApi.getPaimonCurrentRevisionAccount("session-native");
      const page = await inspectorApi.getPaimonAccountPage("session-native", request);
      expect(root.origin).toBe("native");
      expect(page.origin).toBe("native");
      expect(calls).toEqual([{
        command: "get_paimon_current_revision_account",
        args: { sessionId: "session-native" },
      }, {
        command: "get_paimon_account_page",
        args: { sessionId: "session-native", request },
      }]);
    } finally {
      if (previous) Object.defineProperty(globalThis, "window", previous);
      else Reflect.deleteProperty(globalThis, "window");
    }
  });

  test("rejects an invalid request before native dispatch", async () => {
    await expect(inspectorApi.getPaimonAccountPage("session", {
      ...request,
      limit: 501,
    })).rejects.toThrow("between 1 and 500");
    await expect(inspectorApi.getPaimonRetainedValue(
      "session",
      "../../not-a-reference",
    )).rejects.toThrow("reference");
  });

  test("rejects an impossible native retained-value window", async () => {
    const previous = Object.getOwnPropertyDescriptor(globalThis, "window");
    Object.defineProperty(globalThis, "window", {
      configurable: true,
      value: {
        __TAURI_INTERNALS__: {
          invoke: async () => ({
            reference: "paimon-retained-value-arena7-0",
            kind: "manifestEntryJson",
            offset: -1,
            limit: 64,
            total: 1,
            bytesBase64: "eA==",
          }),
        },
      },
    });
    try {
      await expect(inspectorApi.getPaimonRetainedValue(
        "session",
        "paimon-retained-value-arena7-0",
        0,
        64,
      )).rejects.toThrow("retained-value offset");
    } finally {
      if (previous) Object.defineProperty(globalThis, "window", previous);
      else Reflect.deleteProperty(globalThis, "window");
    }
  });

  test("walks every Phase 1 Browser Mock collection through opaque parents", async () => {
    const picked = await inspectorApi.pickPaimonTable("open-current-matrix");
    if (picked.file?.targetKind !== "paimonTable") throw new Error("expected Paimon");
    const sessionId = picked.file.sessionId;
    const root = null;
    const get = (
      kind: PaimonAccountPageRequest["kind"],
      parent: PaimonAccountPageRequest["parent"] = root,
    ) =>
      inspectorApi.getPaimonAccountPage(sessionId, {
        kind,
        parent,
        offset: 0,
        limit: 100,
      });

    const occurrences = await get("manifestOccurrences");
    if (occurrences.kind !== "manifestOccurrences") throw new Error("wrong page");
    const occurrence = occurrences.items[0]!;
    const artifacts = await get("manifestArtifacts");
    if (artifacts.kind !== "manifestArtifacts") throw new Error("wrong page");
    await get("manifestEntries", {
      kind: "manifestArtifact",
      manifestArtifactReference: artifacts.items[0]!.manifestArtifactReference,
    });
    await get("dataFileIdentities");
    const partitions = await get("partitions");
    if (partitions.kind !== "partitions") throw new Error("wrong page");
    const buckets = await get("bucketCoordinates", {
      kind: "partition",
      partitionReference: partitions.items[0]!.partitionReference,
    });
    if (buckets.kind !== "bucketCoordinates") throw new Error("wrong page");
    const bucket = buckets.items[0]!;
    const bucketIdentities = await get("dataFileIdentities", {
      kind: "bucketCoordinate",
      bucketCoordinateReference: bucket.bucketCoordinateReference,
    });
    if (bucketIdentities.kind !== "dataFileIdentities") throw new Error("wrong page");
    expect(bucketIdentities.items.length).toBeGreaterThan(0);
    expect(bucketIdentities.items.every((item) => (
      item.bucketCoordinateReference === bucket.bucketCoordinateReference
    ))).toBe(true);
    await get("changelogEntries");
    const indexes = await get("indexEntries");
    if (indexes.kind !== "indexEntries") throw new Error("wrong page");
    expect(indexes.items[0]!.indexManifestObservedBytes).toBe("512");
    const deletionVectors = await get("deletionVectors", {
      kind: "indexEntry",
      indexEntryReference: indexes.items[0]!.indexEntryReference,
    });
    if (deletionVectors.kind !== "deletionVectors") throw new Error("wrong page");
    expect(deletionVectors.items[0]!.rangeOrdinal).toBe(0);

    expect([
      occurrences,
      artifacts,
      partitions,
      bucketIdentities,
      indexes,
    ].every((page) => page.origin === "browserMock")).toBe(true);
  });

  test("a Browser Mock bucket's file window walks the LSM in level order", async () => {
    // The mock mirrors the native page projection (ADR-0128): one bucket's own
    // file window is ordered by level, so a reader paging through it meets
    // level 0 before level 1 rather than one level's files scattered across
    // every window. The revision's whole inventory keeps the retained order.
    const picked = await inspectorApi.pickPaimonTable("open-current-lsm-order");
    if (picked.file?.targetKind !== "paimonTable") throw new Error("expected Paimon");
    const sessionId = picked.file.sessionId;
    const inventory = await inspectorApi.getPaimonAccountPage(sessionId, request);
    if (inventory.kind !== "dataFileIdentities") throw new Error("wrong page");

    const buckets = new Set(
      inventory.items
        .flatMap((item) => item.bucketCoordinateReference === null
          ? []
          : [item.bucketCoordinateReference]),
    );
    expect(buckets.size).toBeGreaterThan(0);
    for (const bucketCoordinateReference of buckets) {
      const parent = { kind: "bucketCoordinate" as const, bucketCoordinateReference };
      const expected = inventory.items
        .filter((item) => item.bucketCoordinateReference === bucketCoordinateReference);
      const window = await inspectorApi.getPaimonAccountPage(sessionId, {
        kind: "dataFileIdentities",
        parent,
        offset: 0,
        limit: 100,
      });
      if (window.kind !== "dataFileIdentities") throw new Error("wrong page");

      // Same files, same total; only their order in the window is the LSM's.
      expect(window.total).toBe(expected.length);
      expect(new Set(window.items.map((item) => item.dataFileIdentityReference)))
        .toEqual(new Set(expected.map((item) => item.dataFileIdentityReference)));
      expect(window.items.map((item) => item.level))
        .toEqual([...expected].sort((left, right) => left.level - right.level)
          .map((item) => item.level));

      // Level-monotonic across every window of the whole range, one at a time.
      const walked: number[] = [];
      for (let offset = 0; offset < window.total; offset += 1) {
        const one = await inspectorApi.getPaimonAccountPage(sessionId, {
          kind: "dataFileIdentities",
          parent,
          offset,
          limit: 1,
        });
        if (one.kind !== "dataFileIdentities") throw new Error("wrong page");
        expect(one.total).toBe(window.total);
        walked.push(...one.items.map((item) => item.level));
      }
      expect(walked).toEqual(window.items.map((item) => item.level));
      expect(walked.every((level, at) => at === 0 || walked[at - 1]! <= level)).toBe(true);
    }
  });

  test("locates a reference in the window the page command would have served", async () => {
    // The mock mirrors the native command (Phase 13): the located window is the
    // page command's own window at the aligned offset, over the same order —
    // including a bucket's LSM-ordered file window, where the retained order is
    // not the published one.
    const picked = await inspectorApi.pickPaimonTable("open-current-locate");
    if (picked.file?.targetKind !== "paimonTable") throw new Error("expected Paimon");
    const sessionId = picked.file.sessionId;
    const inventory = await inspectorApi.getPaimonAccountPage(sessionId, request);
    if (inventory.kind !== "dataFileIdentities") throw new Error("wrong page");
    const bucketCoordinateReference = inventory.items
      .find((item) => item.bucketCoordinateReference !== null)!
      .bucketCoordinateReference!;

    for (
      const parent of [null, { kind: "bucketCoordinate" as const, bucketCoordinateReference }]
    ) {
      for (const limit of [1, 2, 100]) {
        const whole = await inspectorApi.getPaimonAccountPage(sessionId, {
          kind: "dataFileIdentities", parent, offset: 0, limit: 100,
        });
        if (whole.kind !== "dataFileIdentities") throw new Error("wrong page");
        for (const [ordinal, item] of whole.items.entries()) {
          const expected = await inspectorApi.getPaimonAccountPage(sessionId, {
            kind: "dataFileIdentities", parent, offset: ordinal - ordinal % limit, limit,
          });
          const located = await inspectorApi.locatePaimonAccountItem(sessionId, {
            kind: "dataFileIdentities", parent,
            reference: item.dataFileIdentityReference, limit,
          });
          expect(located).toEqual(expected);
          expect(located.offset).toBe(ordinal - ordinal % limit);
          if (located.kind !== "dataFileIdentities") throw new Error("wrong page");
          expect(located.items.map((held) => held.dataFileIdentityReference))
            .toContain(item.dataFileIdentityReference);
        }
      }
    }

    // A well-formed reference this collection does not hold is refused rather
    // than answered with an empty window.
    await expect(inspectorApi.locatePaimonAccountItem(sessionId, {
      kind: "indexEntries", parent: null,
      reference: "paimon-index-entry-absent-0", limit: 100,
    })).rejects.toThrow("not part of this Paimon Session's retained");
  });

  test("refuses a location request before it can reach a native command", async () => {
    // The reference belongs to the collection's own namespace, so a parent
    // reference or another collection's reference never crosses the boundary.
    await expect(inspectorApi.locatePaimonAccountItem("session", {
      kind: "manifestOccurrences", parent: null,
      reference: "paimon-manifest-artifact-arena-0", limit: 100,
    })).rejects.toThrow("manifest-occurrence reference has the wrong namespace");
    await expect(inspectorApi.locatePaimonAccountItem("session", {
      kind: "manifestOccurrences", parent: null,
      reference: "paimon-manifest-occurrence-arena-0", limit: 501,
    })).rejects.toThrow("between 1 and 500");
    // A collection that takes no parent cannot be asked for one.
    await expect(inspectorApi.locatePaimonAccountItem("session", {
      kind: "manifestOccurrences",
      parent: { kind: "partition", partitionReference: "paimon-partition-arena-0" as never },
      reference: "paimon-manifest-occurrence-arena-0", limit: 100,
    })).rejects.toThrow("parent is invalid for its collection kind");
  });

  test("invokes the native location command with a closed request", async () => {
    const previous = Object.getOwnPropertyDescriptor(globalThis, "window");
    const calls: Array<{ command: string; args: unknown }> = [];
    const wire = browserPaimonAccountPageWire(mockPaimonOverview, request) as {
      items: Array<{ dataFileIdentityReference: string }>;
    };
    const locationRequest = {
      kind: "dataFileIdentities" as const,
      parent: null,
      reference: wire.items[0]!.dataFileIdentityReference,
      limit: 100,
    };
    Object.defineProperty(globalThis, "window", {
      configurable: true,
      value: {
        __TAURI_INTERNALS__: {
          invoke: async (command: string, args: unknown) => {
            calls.push({ command, args });
            return browserPaimonAccountPageWire(mockPaimonOverview, request);
          },
        },
      },
    });
    try {
      const located = await inspectorApi.locatePaimonAccountItem(
        "session-native",
        locationRequest,
      );
      expect(located.origin).toBe("native");
      expect(calls).toEqual([{
        command: "locate_paimon_account_item",
        args: { sessionId: "session-native", request: locationRequest },
      }]);
    } finally {
      if (previous) Object.defineProperty(globalThis, "window", previous);
      else Reflect.deleteProperty(globalThis, "window");
    }
  });

  test("refuses a native located window that is not aligned to its own length", async () => {
    const previous = Object.getOwnPropertyDescriptor(globalThis, "window");
    const wire = browserPaimonAccountPageWire(mockPaimonOverview, {
      ...request, limit: 2,
    }) as Record<string, unknown> & { items: Array<{ dataFileIdentityReference: string }> };
    Object.defineProperty(globalThis, "window", {
      configurable: true,
      value: {
        __TAURI_INTERNALS__: {
          // An offset that is not a multiple of the window length is not a
          // window this collection could have been paged in.
          invoke: async () => ({ ...wire, offset: 1, total: 3 }),
        },
      },
    });
    try {
      await expect(inspectorApi.locatePaimonAccountItem("session-native", {
        kind: "dataFileIdentities", parent: null,
        reference: wire.items[0]!.dataFileIdentityReference, limit: 2,
      })).rejects.toThrow("not an aligned window");
    } finally {
      if (previous) Object.defineProperty(globalThis, "window", previous);
      else Reflect.deleteProperty(globalThis, "window");
    }
  });
});
