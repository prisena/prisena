import { describe, expect, test } from "bun:test";
import type { ConnectionProjection, ConnectionRegistrySnapshot } from "../src/api";
import { decodeSftpMountedRootCheckResponse, decodeWorkspaceRoot } from "../src/api/decode";
import type { SftpHostKeyObservationProjection, SftpHostKeyTrustV1 } from "../src/generated/wire/types";
import {
  connectionsReducer,
  currentSftpRootCheck,
  initialConnectionsState,
  type SftpRootCheckRecord,
} from "../src/components/connections/connectionsState";
import {
  confirmableObservation,
  sftpEndpointLabel,
  sftpLocationLabel,
  sftpRootCheckPresentation,
  sftpTrustBlocksConnections,
  sftpTrustState,
} from "../src/components/connections/sftpTrust";

const FINGERPRINT_A = `SHA256:${"A".repeat(43)}`;
const FINGERPRINT_B = `SHA256:${"B".repeat(43)}`;

function sftp(overrides: Partial<ConnectionProjection> = {}): ConnectionProjection {
  return {
    connectionId: "connection.sftp",
    connectionRevision: "revision.sftp.1",
    displayName: "Archive",
    presentationOrder: 0,
    access: { protocol: "sftp", config: {
      schemaVersion: 1, host: "sftp.example.test", port: 22, username: "browse", authentication: "openSshPrivateKey",
    } },
    credentialBindingId: "binding.sftp.1",
    credentialSource: { kind: "vaultStatic" },
    availability: "unchecked",
    ...overrides,
  };
}

function observation(
  kind: SftpHostKeyObservationProjection["kind"],
  trustEpoch: number,
  overrides: Partial<SftpHostKeyObservationProjection> = {},
): SftpHostKeyObservationProjection {
  return {
    observationId: `sftp-host-key-observation-${"0".repeat(31)}1`,
    kind,
    host: "sftp.example.test",
    port: 22,
    algorithm: "ssh-ed25519",
    fingerprint: FINGERPRINT_B,
    trustEpoch,
    observedAtUnixMs: 1_790_000_000_000,
    ...overrides,
  };
}

const trust: SftpHostKeyTrustV1 = {
  host: "sftp.example.test", port: 22, algorithm: "ssh-ed25519", fingerprint: FINGERPRINT_A,
  trustEpoch: 1, confirmedAtUnixMs: 1_789_000_000_000,
};

describe("SFTP trust state", () => {
  test("a Connection with nothing observed or trusted is untrusted, and S3 has no trust state", () => {
    expect(sftpTrustState(sftp())).toEqual({ kind: "untrusted" });
    expect(sftpTrustBlocksConnections(sftpTrustState(sftp()))).toBe(false);
    const s3: ConnectionProjection = { ...sftp(), access: { protocol: "s3", config: {
      endpoint: { kind: "awsRegional", region: "us-east-1" }, addressing: "virtualHostedStyle", transport: "httpsSystemTrust",
    } } };
    expect(sftpTrustState(s3)).toBeNull();
  });

  test("first contact offers its observation for native confirmation and blocks connections", () => {
    const first = observation("firstContact", 0);
    const state = sftpTrustState(sftp({ hostKeyObservation: first }));
    expect(state).toEqual({ kind: "firstContact", observation: first });
    expect(sftpTrustBlocksConnections(state)).toBe(true);
    expect(confirmableObservation(state)).toBe(first);
  });

  test("a trusted key reports when it last matched", () => {
    expect(sftpTrustState(sftp({ hostKeyTrust: trust }))).toEqual({ kind: "trusted", trust });
    expect(sftpTrustState(sftp({ hostKeyTrust: trust, hostKeyMatchedAtUnixMs: 5 })))
      .toEqual({ kind: "trusted", trust, matchedAtUnixMs: 5 });
  });

  test("a changed key keeps both keys and stays confirmable only through its reference", () => {
    const changed = observation("changed", 1);
    const state = sftpTrustState(sftp({ hostKeyTrust: trust, hostKeyObservation: changed }));
    expect(state).toEqual({ kind: "changed", trust, observation: changed });
    expect(sftpTrustBlocksConnections(state)).toBe(true);
    expect(confirmableObservation(state)?.observationId).toBe(changed.observationId);
  });

  test("a certificate blocks connections but is never confirmable", () => {
    const certificate = observation("certificateRefused", 1);
    const state = sftpTrustState(sftp({ hostKeyTrust: trust, hostKeyObservation: certificate }));
    expect(state).toEqual({ kind: "certificateRefused", trust, observation: certificate });
    expect(sftpTrustBlocksConnections(state)).toBe(true);
    expect(confirmableObservation(state)).toBeNull();
  });

  test("an observation of another epoch or endpoint is stale and ignored", () => {
    expect(sftpTrustState(sftp({ hostKeyTrust: trust, hostKeyObservation: observation("changed", 0) })))
      .toEqual({ kind: "trusted", trust });
    expect(sftpTrustState(sftp({ hostKeyObservation: observation("firstContact", 0, { port: 2222 }) })))
      .toEqual({ kind: "untrusted" });
    expect(sftpTrustState(sftp({ hostKeyObservation: observation("firstContact", 0, { host: "other.test" }) })))
      .toEqual({ kind: "untrusted" });
  });

  test("labels bracket IPv6 literals and keep the literal path", () => {
    expect(sftpEndpointLabel("fd00::1", 22)).toBe("[fd00::1]:22");
    expect(sftpLocationLabel(sftp(), "/srv/%2e%2e/exports")).toBe("sftp://browse@sftp.example.test:22/srv/%2e%2e/exports");
  });
});

describe("SFTP Mounted Root Check presentation", () => {
  test("each outcome has a distinct, honest message", () => {
    expect(sftpRootCheckPresentation({ kind: "directory", proof: "lstat" })).toEqual({
      tone: "success", message: "connections.sftp.check.directory", proof: "connections.sftp.check.proofLstat",
    });
    expect(sftpRootCheckPresentation({ kind: "directory", proof: "opendir" }).proof).toBe("connections.sftp.check.proofOpendir");
    expect(sftpRootCheckPresentation({ kind: "notDirectory", proof: "lstat", entryKind: "file" }).tone).toBe("error");
    expect(sftpRootCheckPresentation({
      kind: "indeterminate", proof: "lstat",
      issue: { code: "unknownCause", recovery: "budgetedPermissionRecheck", message: "UnknownCause" },
    }).message).toBe("connections.sftp.check.indeterminate");
    expect(sftpRootCheckPresentation({
      kind: "indeterminate", proof: "lstat",
      issue: { code: "permissionDenied", recovery: "budgetedPermissionRecheck", message: "PermissionDenied" },
    }).message).toBe("connections.sftp.check.permissionDenied");
    for (const [code, message] of [
      ["trustChanged", "connections.sftp.check.refusedTrust"],
      ["credentialUnavailable", "connections.sftp.check.refusedCredential"],
      ["unauthorized", "connections.sftp.check.refusedLogin"],
      ["endpointUnavailable", "connections.sftp.check.refusedEndpoint"],
      ["limit", "connections.sftp.check.refusedBudget"],
      ["protocol", "connections.sftp.check.refused"],
    ] as const) {
      const presentation = sftpRootCheckPresentation({
        kind: "refused", issue: { code, recovery: "boundedBackoff", message: code },
      });
      expect(presentation.message).toBe(message);
      expect(presentation.proof).toBeUndefined();
    }
  });

  test("a check describes only the Revision and trust epoch it used", () => {
    const record: SftpRootCheckRecord = {
      connectionRevision: "revision.sftp.1", trustEpoch: 1, outcome: { kind: "directory", proof: "lstat" },
    };
    expect(currentSftpRootCheck(record, sftp({ hostKeyTrust: trust }))).toBe(record);
    expect(currentSftpRootCheck(record, sftp())).toBeNull();
    expect(currentSftpRootCheck(record, sftp({ hostKeyTrust: { ...trust, trustEpoch: 2 } }))).toBeNull();
    expect(currentSftpRootCheck(record, sftp({ hostKeyTrust: trust, connectionRevision: "revision.sftp.2" }))).toBeNull();
    expect(currentSftpRootCheck(undefined, sftp())).toBeNull();
  });

  test("the reducer records checks and forgets them with credentials or a replaced registry", () => {
    const record: SftpRootCheckRecord = {
      connectionRevision: "revision.sftp.1", trustEpoch: 0,
      outcome: { kind: "refused", issue: { code: "trustChanged", recovery: "awaitTrustRepair", message: "TrustChanged" } },
    };
    const recorded = connectionsReducer(initialConnectionsState, {
      type: "sftp-root-check/recorded", mountId: "mount.sftp", record,
    });
    expect(recorded.sftpRootChecks).toEqual({ "mount.sftp": record });
    expect(connectionsReducer(recorded, { type: "credentials/changed" }).sftpRootChecks).toEqual({});
    expect(connectionsReducer(recorded, { type: "credentials/changed", invalidateChecks: false }).sftpRootChecks)
      .toEqual({ "mount.sftp": record });
    const registry: ConnectionRegistrySnapshot = {
      documentRevision: 2, connections: [], mountedRoots: [],
      connectionDeletionTombstoneCount: 0, credentialCleanupTombstoneCount: 0,
    };
    expect(connectionsReducer(recorded, { type: "registry/replaced", registry, route: { kind: "list" } }).sftpRootChecks)
      .toEqual({});
  });
});


describe("SFTP wire decoding", () => {
  const facts = {
    mountId: "mount.sftp", connectionId: "connection.sftp", connectionName: "Archive",
    connectionRevision: "revision.sftp.1", transport: "sshPinnedHostKey",
  } as const;

  test("an SFTP Root is a remote directory with a pinned SSH host key, and nothing else is", () => {
    const root = {
      kind: "remoteDirectory", rootId: "root.sftp", displayName: "Exports",
      displayPath: "sftp://browse@sftp.example.test:22/srv/exports", remote: facts,
    } as const;
    expect(decodeWorkspaceRoot(root)).toEqual(root);
    expect(() => decodeWorkspaceRoot({ ...root, kind: "objectStore" })).toThrow();
    expect(() => decodeWorkspaceRoot({ ...root, remote: { ...facts, transport: "httpsSystemTrust" } })).toThrow();
    expect(() => decodeWorkspaceRoot({ ...root, remote: undefined })).toThrow();
  });

  test("a Mounted Root Check reply must answer its own request", () => {
    const request = { mountId: "mount.sftp", connectionRevision: "revision.sftp.1", requestId: "sftp-check.1" };
    const reply = { ...request, trustEpoch: 1, outcome: { kind: "directory", proof: "lstat" } };
    expect(decodeSftpMountedRootCheckResponse(reply, request).outcome).toEqual({ kind: "directory", proof: "lstat" });
    expect(() => decodeSftpMountedRootCheckResponse({ ...reply, requestId: "other" }, request)).toThrow();
    expect(() => decodeSftpMountedRootCheckResponse({ ...reply, connectionRevision: "revision.sftp.2" }, request)).toThrow();
    expect(() => decodeSftpMountedRootCheckResponse({ ...reply, outcome: { kind: "directory", proof: "stat" } }, request)).toThrow();
  });
});
