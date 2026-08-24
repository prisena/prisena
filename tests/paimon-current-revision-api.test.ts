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
    await get("bucketCoordinates", {
      kind: "partition",
      partitionReference: partitions.items[0]!.partitionReference,
    });
    await get("changelogEntries");
    const indexes = await get("indexEntries");
    if (indexes.kind !== "indexEntries") throw new Error("wrong page");
    await get("deletionVectors", {
      kind: "indexEntry",
      indexEntryReference: indexes.items[0]!.indexEntryReference,
    });

    expect([
      occurrences,
      artifacts,
      partitions,
      indexes,
    ].every((page) => page.origin === "browserMock")).toBe(true);
  });
});
