import { describe, expect, test } from "bun:test";
import type { ConnectionProjection, ConnectionRegistrySnapshot, MountedRootProjection } from "../src/api";
import {
  decodeConnectionRegistryRuntime,
  decodeRegistryReplacementResult,
  decodeSftpHostKeyConfirmationOutcome,
  decodeSftpMountedRootCheckResponse,
  decodeWorkspaceRoot,
} from "../src/api/decode";
import { messages as en } from "../src/i18n";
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

/** A trust record confirmed for another endpoint (old-server:2222). */
const foreignTrust: SftpHostKeyTrustV1 = { ...trust, host: "old-server.example.test", port: 2222 };

function mount(absolutePath = "/srv/exports", connectionId = "connection.sftp"): MountedRootProjection {
  return { mountId: "mount.sftp", connectionId, displayName: "Exports", root: { protocol: "sftp", config: { absolutePath } } };
}

function registry(connections: ConnectionProjection[], mountedRoots: MountedRootProjection[] = []): ConnectionRegistrySnapshot {
  return {
    documentRevision: 4, connections, mountedRoots,
    connectionDeletionTombstoneCount: 0, credentialCleanupTombstoneCount: 0,
  };
}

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

  test("a trust record of another endpoint is never presented as this server's trusted key", () => {
    // `Server sftp.example.test:22` beside old-server:2222's fingerprint would
    // invite a wrong comparison (WP10b review F5).
    expect(sftpTrustState(sftp({ hostKeyTrust: foreignTrust }))).toEqual({ kind: "untrusted" });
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
    expect(sftpRootCheckPresentation({ kind: "notDirectory", proof: "lstat", entryKind: "file" })).toEqual({
      tone: "error", message: "connections.sftp.check.file", proof: "connections.sftp.check.proofLstat", entryKind: "file",
    });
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

  test("a symbolic link reads as one the server follows, not as an unbrowsable file (WP10b review F7)", () => {
    // LSTAT does not follow the link; OpenSSH follows it when it lists the path.
    const link = sftpRootCheckPresentation({ kind: "notDirectory", proof: "lstat", entryKind: "symlink" });
    const file = sftpRootCheckPresentation({ kind: "notDirectory", proof: "lstat", entryKind: "file" });
    expect(link).not.toEqual(file);
    expect(link).toEqual({
      tone: "warning", message: "connections.sftp.check.symlink", proof: "connections.sftp.check.proofLstat", entryKind: "symlink",
    });
    expect(en["connections.sftp.check.symlink"]).not.toMatch(/cannot be browsed/);
    expect(en["connections.sftp.check.symlink"]).toMatch(/does not check where it points/);
    for (const entryKind of ["unknown", "unsupported"] as const) {
      expect(sftpRootCheckPresentation({ kind: "notDirectory", proof: "lstat", entryKind }).message)
        .toBe("connections.sftp.check.otherKind");
    }
  });

  test("a stop at the host key says what was sent and what was not (WP10b review F9)", () => {
    // The SSH identification and KEXINIT/ECDH messages precede the key; only
    // the user name and credential (USERAUTH) are withheld.
    expect(en["connections.sftp.check.refusedTrust"]).not.toMatch(/nothing was sent/);
    expect(en["connections.sftp.check.refusedTrust"]).toMatch(/before any user name or credential was sent/);
    expect(en["connections.sftp.trust.firstContactDetail"]).not.toMatch(/before sending anything/);
    expect(en["connections.sftp.hostKeyEndpointChanged"]).not.toMatch(/before anything is sent/);
  });

  test("the SSH transport label does not claim a key was confirmed (WP10b review)", () => {
    // RemoteRootTransport::SshPinnedHostKey is set for a Root before any key
    // is trusted; the label says what the transport does, not that a pin exists.
    expect(en["connections.sftp.transportPinned"]).not.toMatch(/confirmed/i);
    expect(en["connections.sftp.transportPinned"]).toMatch(/host key checked before sign-in/);
  });

  test("a check describes only the Revision, trust epoch, Mount and path it used", () => {
    const record: SftpRootCheckRecord = {
      connectionRevision: "revision.sftp.1", trustEpoch: 1, absolutePath: "/srv/exports",
      outcome: { kind: "directory", proof: "lstat" },
    };
    expect(currentSftpRootCheck(record, sftp({ hostKeyTrust: trust }), mount())).toBe(record);
    expect(currentSftpRootCheck(record, sftp(), mount())).toBeNull();
    expect(currentSftpRootCheck(record, sftp({ hostKeyTrust: { ...trust, trustEpoch: 2 } }), mount())).toBeNull();
    expect(currentSftpRootCheck(record, sftp({ hostKeyTrust: trust, connectionRevision: "revision.sftp.2" }), mount())).toBeNull();
    expect(currentSftpRootCheck(record, sftp({ hostKeyTrust: trust }), mount("/srv/exports", "connection.other"))).toBeNull();
    expect(currentSftpRootCheck(undefined, sftp(), mount())).toBeNull();
  });

  test("a Mount path edit retires the old path's check (WP10b review P2-3/F6)", () => {
    // updateSftpMountedRoot keeps the Connection Revision and the trust
    // epoch; only the echoed path tells the old check from the new path.
    const connection = sftp({ hostKeyTrust: trust });
    const record: SftpRootCheckRecord = {
      connectionRevision: connection.connectionRevision, trustEpoch: 1, absolutePath: "/srv/exports",
      outcome: { kind: "directory", proof: "lstat" },
    };
    const loaded = connectionsReducer(initialConnectionsState, {
      type: "registry/loaded", runtime: { status: "ready", registry: registry([connection], [mount()]) },
    });
    const checked = connectionsReducer(loaded, { type: "sftp-root-check/recorded", mountId: "mount.sftp", record });
    const moved = connectionsReducer(checked, {
      type: "registry/loaded",
      runtime: { status: "ready", registry: { ...registry([connection], [mount("/srv/other")]), documentRevision: 5 } },
    });
    expect(currentSftpRootCheck(moved.sftpRootChecks["mount.sftp"], connection, mount("/srv/other"))).toBeNull();
    // Moving back to the checked path shows the check again: it still describes that path.
    expect(currentSftpRootCheck(moved.sftpRootChecks["mount.sftp"], connection, mount())).toBe(record);
  });

  test("a stop at the host key is retired once its review is gone (WP10b review F12)", () => {
    const record: SftpRootCheckRecord = {
      connectionRevision: "revision.sftp.1", trustEpoch: 0, absolutePath: "/srv/exports",
      outcome: { kind: "refused", issue: { code: "trustChanged", recovery: "awaitTrustRepair", message: "TrustChanged" } },
    };
    // While the first contact awaits a decision, the result points at it.
    const reviewing = sftp({ hostKeyObservation: observation("firstContact", 0) });
    expect(currentSftpRootCheck(record, reviewing, mount())).toBe(record);
    // Dismiss removed the observation; the Revision and epoch (0) are unchanged.
    const dismissed = sftp();
    expect(sftpTrustState(dismissed)).toEqual({ kind: "untrusted" });
    const shown = currentSftpRootCheck(record, dismissed, mount());
    const message = shown ? en[sftpRootCheckPresentation(shown.outcome).message] : "";
    expect(message).not.toMatch(/Review the key above|Review it above/);
    expect(shown).toBeNull();
  });

  test("the reducer records checks and forgets them with credentials or a replaced registry", () => {
    const record: SftpRootCheckRecord = {
      connectionRevision: "revision.sftp.1", trustEpoch: 0, absolutePath: "/srv/exports",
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
    fileOpen: { kind: "none" },
  } as const;

  test("a pinned SSH host key belongs only to a remote directory; the transport names the protocol", () => {
    const root = {
      kind: "remoteDirectory", rootId: "root.sftp", displayName: "Exports",
      displayPath: "sftp://browse@sftp.example.test:22/srv/exports", remote: facts,
    } as const;
    expect(decodeWorkspaceRoot(root)).toEqual(root);
    expect(() => decodeWorkspaceRoot({ ...root, kind: "objectStore" })).toThrow();
    expect(() => decodeWorkspaceRoot({ ...root, remote: undefined })).toThrow();
    // Another protocol's remote directory (WP11b's FTP) is not refused for
    // its kind; the Explorer reads it as not SFTP from its transport.
    const other = { ...root, remote: { ...facts, transport: "httpsSystemTrust" } } as const;
    expect(decodeWorkspaceRoot(other)).toEqual(other);
  });

  test("a registry's SFTP host-key facts belong to their own Connection (WP10b review F5)", () => {
    // Native invariant (APPLICATION_SETTINGS.md): a trust record or an
    // observation names its Connection's current endpoint.
    expect(() => decodeConnectionRegistryRuntime({ status: "ready", registry: registry([sftp({ hostKeyTrust: foreignTrust })]) }))
      .toThrow(/trust record of another endpoint/);
    expect(() => decodeConnectionRegistryRuntime({ status: "ready", registry: registry([
      sftp({ hostKeyObservation: observation("firstContact", 0, { host: "other.test" }) }),
    ]) })).toThrow(/observation of another endpoint/);
    expect(() => decodeConnectionRegistryRuntime({ status: "ready", registry: registry([sftp({ hostKeyMatchedAtUnixMs: 5 })]) }))
      .toThrow(/match without a trusted key/);
    const consistent = registry([sftp({ hostKeyTrust: trust, hostKeyMatchedAtUnixMs: 5, hostKeyObservation: observation("changed", 1) })]);
    expect(decodeConnectionRegistryRuntime({ status: "ready", registry: consistent })).toEqual({ status: "ready", registry: consistent });
    // A settings replacement's registry is held to the same rule.
    expect(decodeRegistryReplacementResult({ changed: true, registry: registry([sftp({ hostKeyTrust: trust })]) }).changed).toBe(true);
    expect(() => decodeRegistryReplacementResult({ changed: true, registry: registry([sftp({ hostKeyTrust: foreignTrust })]) }))
      .toThrow(/another endpoint/);
  });

  test("SFTP-only host-key fields never appear on another protocol's Connection (WP10b review F5)", () => {
    const s3: ConnectionProjection = {
      ...sftp(),
      access: { protocol: "s3", config: {
        endpoint: { kind: "awsRegional", region: "us-east-1" }, addressing: "virtualHostedStyle", transport: "httpsSystemTrust",
      } },
    };
    expect(decodeConnectionRegistryRuntime({ status: "ready", registry: registry([s3]) }).status).toBe("ready");
    for (const extra of [
      { hostKeyTrust: trust },
      { hostKeyObservation: observation("firstContact", 0) },
      { hostKeyMatchedAtUnixMs: 5 },
    ]) {
      expect(() => decodeConnectionRegistryRuntime({ status: "ready", registry: registry([{ ...s3, ...extra }]) }))
        .toThrow(/SFTP host-key facts on another protocol/);
    }
  });

  test("a host-key confirmation must answer the Connection it asked about (WP10b review F14)", () => {
    const request = { connectionId: "connection.sftp" };
    const confirmed = (connectionId: string) => ({
      kind: "confirmed", changed: true, documentRevision: 5,
      target: { kind: "connection", connectionId, connectionRevision: "revision.sftp.1", credentialBindingId: "binding.sftp.1" },
    });
    expect(decodeSftpHostKeyConfirmationOutcome(confirmed("connection.sftp"), request).kind).toBe("confirmed");
    expect(() => decodeSftpHostKeyConfirmationOutcome(confirmed("connection.other"), request)).toThrow(/does not answer the request/);
  });

  test("a Mounted Root Check reply must answer its own request", () => {
    const request = { mountId: "mount.sftp", connectionRevision: "revision.sftp.1", requestId: "sftp-check.1" };
    const reply = { ...request, absolutePath: "/srv/exports", trustEpoch: 1, outcome: { kind: "directory", proof: "lstat" } };
    expect(decodeSftpMountedRootCheckResponse(reply, request).outcome).toEqual({ kind: "directory", proof: "lstat" });
    expect(() => decodeSftpMountedRootCheckResponse({ ...reply, requestId: "other" }, request)).toThrow();
    expect(() => decodeSftpMountedRootCheckResponse({ ...reply, connectionRevision: "revision.sftp.2" }, request)).toThrow();
    expect(() => decodeSftpMountedRootCheckResponse({ ...reply, outcome: { kind: "directory", proof: "stat" } }, request)).toThrow();
  });
});
