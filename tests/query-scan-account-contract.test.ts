import { describe, expect, test } from "bun:test";
import { inspectorApi } from "../src/api";
import { normalizeQuery } from "../src/api/decode";
import { mockQueryResult } from "../src/mockData";

function nativeRun(queryScanAccountAvailability: unknown) {
  return {
    ...mockQueryResult,
    queryScanAccountAvailability,
  };
}

describe("Query Scan Account Run contract", () => {
  test("preserves typed proof that the final plan has no Paimon scan", () => {
    const result = normalizeQuery(
      nativeRun({ status: "noPaimonScan" }),
      "SELECT 1",
    );

    expect(result.queryScanAccountAvailability).toEqual({
      status: "noPaimonScan",
    });
  });

  test("preserves the pinned same-pass observer capability gap", () => {
    const result = normalizeQuery(nativeRun({
      status: "notImplemented",
      reason: "samePassObserverUnavailable",
      dependencyRevision: "403a2b2e9bfc4ea66cd7e633619f1460efd18bc8",
    }), "SELECT * FROM data");

    expect(result.queryScanAccountAvailability).toEqual({
      status: "notImplemented",
      reason: "samePassObserverUnavailable",
      dependencyRevision: "403a2b2e9bfc4ea66cd7e633619f1460efd18bc8",
    });
  });

  test("preserves the only state that owns a Run evidence lease", () => {
    const result = normalizeQuery(nativeRun({
      status: "available",
      accountSchemaVersion: 1,
      policyVersion: "run-evidence-v1",
      paimonRunEvidenceLeaseReference: "paimon-run-evidence-lease-run7-0",
      claimDeadlineMillis: 30_000,
    }), "SELECT * FROM data");

    expect(result.queryScanAccountAvailability).toEqual({
      status: "available",
      accountSchemaVersion: 1,
      policyVersion: "run-evidence-v1",
      paimonRunEvidenceLeaseReference: "paimon-run-evidence-lease-run7-0",
      claimDeadlineMillis: 30_000,
    });
  });

  test("preserves a typed Run evidence capacity outcome without a lease", () => {
    const result = normalizeQuery(nativeRun({
      status: "notRetained",
      policyVersion: "run-evidence-v1",
      phase: "processAdmission",
      axis: "processAccountBytes",
      attempted: 268_435_457,
      limit: 268_435_456,
      unit: "bytes",
    }), "SELECT * FROM data");

    expect(result.queryScanAccountAvailability).toEqual({
      status: "notRetained",
      policyVersion: "run-evidence-v1",
      phase: "processAdmission",
      axis: "processAccountBytes",
      attempted: 268_435_457,
      limit: 268_435_456,
      unit: "bytes",
    });
  });

  test("rejects unknown states and impossible field combinations", () => {
    const invalid = [
      undefined,
      { status: "unknown" },
      {
        status: "noPaimonScan",
        paimonRunEvidenceLeaseReference: "lease-forbidden",
      },
      { status: "noPaimonScan", accountSchemaVersion: 1 },
      {
        status: "noPaimonScan",
        phase: "queryScanAccount",
        axis: "accountBytes",
      },
      {
        status: "notImplemented",
        reason: "samePassObserverUnavailable",
        dependencyRevision: "403a2b2",
        accountSchemaVersion: 1,
      },
      {
        status: "notImplemented",
        reason: "samePassObserverUnavailable",
        dependencyRevision: "403a2b2e9bfc4ea66cd7e633619f1460efd18bc8",
        paimonRunEvidenceLeaseReference: "paimon-run-evidence-lease-run7-0",
      },
      {
        status: "notImplemented",
        reason: "samePassObserverUnavailable",
        dependencyRevision: "403a2b2e9bfc4ea66cd7e633619f1460efd18bc8",
        phase: "queryScanAccount",
      },
      {
        status: "notImplemented",
        reason: "samePassObserverUnavailable",
        dependencyRevision: "403a2b2",
      },
      {
        status: "available",
        accountSchemaVersion: 1,
        policyVersion: "run-evidence-v1",
        paimonRunEvidenceLeaseReference: "paimon-run-evidence-lease-run7-0",
        claimDeadlineMillis: 29_999,
      },
      {
        status: "available",
        accountSchemaVersion: 1,
        policyVersion: "run-evidence-v1",
        paimonRunEvidenceLeaseReference: "paimon-run-evidence-lease-run7-0",
        claimDeadlineMillis: 30_000,
        account: {},
      },
      {
        status: "available",
        accountSchemaVersion: 1,
        policyVersion: "run-evidence-v1",
        claimDeadlineMillis: 30_000,
      },
      {
        status: "available",
        policyVersion: "run-evidence-v1",
        paimonRunEvidenceLeaseReference: "paimon-run-evidence-lease-run7-0",
        claimDeadlineMillis: 30_000,
      },
      {
        status: "available",
        accountSchemaVersion: 1,
        policyVersion: "run-evidence-v1",
        paimonRunEvidenceLeaseReference: "paimon-run-evidence-lease-run7-0",
        claimDeadlineMillis: 30_000,
        reason: "samePassObserverUnavailable",
      },
      {
        status: "available",
        accountSchemaVersion: 1,
        policyVersion: "run-evidence-v1",
        paimonRunEvidenceLeaseReference: "paimon-run-evidence-lease-run7-0",
        claimDeadlineMillis: 30_000,
        phase: "queryScanAccount",
      },
      {
        status: "available",
        accountSchemaVersion: 1,
        policyVersion: "run-evidence-v1",
        paimonRunEvidenceLeaseReference: "file-reference-run7-0",
        claimDeadlineMillis: 30_000,
      },
      {
        status: "available",
        accountSchemaVersion: 4_294_967_296,
        policyVersion: "run-evidence-v1",
        paimonRunEvidenceLeaseReference: "paimon-run-evidence-lease-run7-0",
        claimDeadlineMillis: 30_000,
      },
      {
        status: "notRetained",
        policyVersion: "run-evidence-v1",
        phase: "processAdmission",
        axis: "processAccountBytes",
        attempted: 2,
        limit: 1,
        unit: "bytes",
        paimonRunEvidenceLeaseReference: "lease-forbidden",
      },
      {
        status: "notRetained",
        policyVersion: "run-evidence-v1",
        phase: "processAdmission",
        axis: "processAccountBytes",
        attempted: 2,
        limit: 1,
        unit: "bytes",
        accountSchemaVersion: 1,
      },
      {
        status: "notRetained",
        policyVersion: "run-evidence-v1",
        phase: "queryScanAccount",
        axis: "processAccounts",
        attempted: 2,
        limit: 1,
        unit: "items",
      },
      {
        status: "notRetained",
        policyVersion: "run-evidence-v1",
        phase: "queryScanAccount",
        axis: "scanInstances",
        attempted: 16,
        limit: 16,
        unit: "items",
      },
    ];

    for (const availability of invalid) {
      expect(() => normalizeQuery(nativeRun(availability), "SELECT 1")).toThrow();
    }
  });

  test("browser Paimon Runs expose the same pinned terminal contract", async () => {
    const opened = await inspectorApi.pickPaimonTable("open-query-scan-browser");
    if (!opened.file) throw new Error("browser Paimon fixture did not open");

    const result = await inspectorApi.runQuery(
      opened.file.sessionId,
      "SELECT * FROM data",
    );
    if ("kind" in result) throw new Error("Paimon must retain its legacy development result");

    expect(result.targetBinding).toMatchObject({
      targetKind: "paimonTable",
      sourceRevision: opened.file.sourceRevision,
    });
    expect(result.queryScanAccountAvailability).toEqual({
      status: "notImplemented",
      reason: "samePassObserverUnavailable",
      dependencyRevision: "403a2b2e9bfc4ea66cd7e633619f1460efd18bc8",
    });
  });
});
