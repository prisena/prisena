import {describe, expect, test} from "bun:test";

import {normalizeOverview} from "../src/api/decode";
import {
  mockHudiOverviewWire,
  mockHudiPageWire,
  mockHudiRawWire,
  mockHudiRootWire,
} from "../src/api/hudiBrowserFixtures";
import {
  normalizeHudiArenaRoot,
  normalizeHudiPage,
  normalizeHudiRaw,
} from "../src/api/hudiDecode";
import type {HudiPageKind} from "../src/types";

const pageKinds = [
  "timelineOccurrences",
  "instantMetadata",
  "partitions",
  "fileGroups",
  "fileSlices",
  "artifacts",
  "logBlocks",
  "activeBaseFiles",
  "rawValues",
] as const;

function remoteReadSummary() {
  return {
    policyVersion: 2,
    operation: "hudiOpen",
    outcome: "succeeded",
    logicalRequests: 4,
    httpAttempts: 4,
    retries: 0,
    throttlingRetries: 0,
    admittedSourceBytes: 2048,
    wireBodyBytes: 2048,
    coalescingOverreadBytes: 0,
    discardedLateBodyBytes: 0,
    listPages: 1,
    listItems: 4,
    uniqueObjects: 4,
    cacheHitRequests: 0,
    cacheHitBytes: 0,
    cacheMissRequests: 4,
    cacheJoins: 0,
    cacheInsertions: 4,
    cacheEvictions: 0,
    cacheBypasses: 0,
    byteLimited: false,
    warnings: [],
    omittedWarningCount: 0,
  };
}

function remoteSourceAccess() {
  return {
    kind: "remote",
    connectionId: "connection-1",
    connectionName: "Warehouse",
    connectionRevision: "revision-1",
    transport: "httpsSystemTrust",
    guardStrength: "versionQualified",
    revisionFingerprint: `version·${"a".repeat(12)}`,
    httpWarning: false,
    targetRevisionId: "target-revision-1",
  };
}

describe("Hudi strict native decoder", () => {
  test("keeps exact Instant, query and numeric resource evidence", () => {
    const root = normalizeHudiArenaRoot(mockHudiRootWire());
    expect(root.boundInstant.requestedTime).toBe("20260830010101");
    expect(root.query).toMatchObject({
      status : "available",
      readerVersion : "2",
      exactInstant : true,
      morExecution : false,
    });
    expect(root.resourceAccount.numeric.retainedBytes).toBe(4096);
    expect(normalizeOverview(mockHudiOverviewWire())).toMatchObject({
      targetKind : "hudiTable",
      arenaId : "a".repeat(64),
    });
  });

  test("deep-decodes all nine page variants", () => {
    const expectedKinds = [
      "timelineOccurrence",
      "instantMetadata",
      "partition",
      "fileGroup",
      "fileSlice",
      "artifact",
      "logBlock",
      "activeBaseFile",
      "rawValue",
    ] as const;
    pageKinds.forEach((kind, index) => {
      const request = {
        kind : kind as HudiPageKind,
        parentRef : null,
        offset : 0,
        limit : 100,
      };
      expect(
          normalizeHudiPage(mockHudiPageWire(request), request).items[0]?.kind)
          .toBe(expectedKinds[index]);
    });
  });

  test("admits only the exact remote Hudi Open envelope", () => {
    const local = mockHudiOverviewWire();
    expect("remoteReadSummary" in local).toBe(false);

    const remote = normalizeOverview({
      ...local,
      sourceAccess: remoteSourceAccess(),
      remoteReadSummary: remoteReadSummary(),
    });
    expect(remote?.sourceAccess).toMatchObject({
      kind: "remote",
      guardStrength: "versionQualified",
      httpWarning: false,
    });
    expect(remote?.remoteReadSummary).toMatchObject({
      operation: "hudiOpen",
      admittedSourceBytes: 2048,
    });

    expect(() => normalizeOverview({
      ...local,
      remoteReadSummary: remoteReadSummary(),
    })).toThrow("Local Hudi Overview must omit");
    const {sourceAccess: _sourceAccess, ...missingAccess} = local;
    expect(() => normalizeOverview(missingAccess)).toThrow("access kind");
    expect(() => normalizeOverview({
      ...local,
      sourceAccess: {...remoteSourceAccess(), extra: true},
      remoteReadSummary: remoteReadSummary(),
    })).toThrow("sourceAccess has unknown or missing field");
    expect(() => normalizeOverview({
      ...local,
      sourceAccess: remoteSourceAccess(),
      remoteReadSummary: {...remoteReadSummary(), extra: true},
    })).toThrow("remoteReadSummary has unknown or missing field");
    expect(() => normalizeOverview({
      ...local,
      sourceAccess: remoteSourceAccess(),
      remoteReadSummary: {...remoteReadSummary(), operation: "deltaOpen"},
    })).toThrow("requires a hudiOpen");
    expect(() => normalizeOverview({
      ...local,
      sourceAccess: remoteSourceAccess(),
      remoteReadSummary: {...remoteReadSummary(), admittedSourceBytes: "2048"},
    })).toThrow("malformed evidence");
  });

  test("rejects malformed query, item, decimal and raw identities", () => {
    expect(() => normalizeHudiArenaRoot({
             ...mockHudiRootWire(),
             query : {
               status : "available",
               providerRevision : "wrong",
               workspaceDatafusion : "54.1.0",
               tableType : "COPY_ON_WRITE",
               readerVersion : "2",
               exactInstant : true,
               morExecution : false,
             },
           }))
        .toThrow("query contract");

    const root = mockHudiRootWire();
    for (const malformed of [
      {
        ...root,
        query: { ...root.query, tableType: "MERGE_ON_READ", morExecution: true },
      },
      {
        ...root,
        boundInstant: { ...root.boundInstant, tableVersion: "9" },
      },
      {
        ...root,
        providerInventory: { ...root.providerInventory, closureSha256: "a".repeat(64) },
      },
      {
        ...root,
        resourceAccount: { ...root.resourceAccount, agrees: false },
      },
      {
        ...root,
        sections: [...root.sections.slice(0, -1), root.sections[0]],
      },
    ]) expect(() => normalizeHudiArenaRoot(malformed)).toThrow();

    const pageRequest = {
      kind : "artifacts" as const,
      parentRef : null,
      offset : 0,
      limit : 100,
    };
    const page = mockHudiPageWire(pageRequest);
    const item = page.items[0] as Record<string, unknown>;
    expect(() => normalizeHudiPage({
             ...page,
             items : [ {...item, extra : true} ],
           },
                                   pageRequest))
        .toThrow("unknown");

    const rawRequest = {
      valueRef : `hudi·${"c".repeat(64)}`,
      offset : 0,
      length : 64,
    };
    expect(() => normalizeHudiRaw({
             ...mockHudiRawWire(rawRequest),
             valueRef : "forged",
           },
                                  rawRequest))
        .toThrow();
    expect(() => normalizeHudiRaw({
             ...mockHudiRawWire(rawRequest),
             returnedBytes : "25",
           }, rawRequest))
        .toThrow("impossible bounds");
    const beyond = {...rawRequest, offset : 1_000};
    expect(normalizeHudiRaw(mockHudiRawWire(beyond), beyond).returnedBytes)
        .toBe("0");
    const shortRequest = {...pageRequest, limit : 1};
    expect(() => normalizeHudiPage({
             ...page,
             nextOffset : "2",
             total : "2",
           }, shortRequest))
        .toThrow("impossible bounds");
  });
});
