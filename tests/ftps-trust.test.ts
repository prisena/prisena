import { describe, expect, test } from "bun:test";
import type { ConnectionProjection, ConnectionRegistrySnapshot, MountedRootProjection } from "../src/api";
import {
  decodeConnectionRegistryRuntime,
  decodeFtpsCertificateConfirmationOutcome,
  decodeFtpsMountedRootCheckResponse,
  decodeRegistryReplacementResult,
  decodeWorkspaceRoot,
} from "../src/api/decode";
import { messages as en } from "../src/i18n";
import type {
  BrowserErrorCode,
  BrowserIssue,
  FtpsCertificateFactsV1,
  FtpsCertificateObservationProjection,
  FtpsCertificateTrustV1,
  FtpsMountedRootCheckOutcome,
} from "../src/generated/wire/types";
import {
  connectionsReducer,
  currentFtpsRootCheck,
  initialConnectionsState,
  type FtpsRootCheckRecord,
} from "../src/components/connections/connectionsState";
import { connectionCheckNoticeKey } from "../src/components/connections/connectionCheckNotice";
import { connectionMutationFailureKey, ftpsCheckFailureKey, ftpsTrustFailureKey } from "../src/components/connections/connectionMutations";
import {
  confirmableCertificate,
  FTPS_REFUSAL_MESSAGES,
  ftpsEndpointLabel,
  ftpsFormSentBeforeTrustKey,
  ftpsLocationLabel,
  ftpsModeKey,
  ftpsRootCheckPresentation,
  ftpsSentBeforeTrustKey,
  ftpsTrustBlocksConnections,
  ftpsTrustState,
} from "../src/components/connections/ftpsTrust";

const FINGERPRINT_A = Array.from({ length: 32 }, () => "AA").join(":");
const FINGERPRINT_B = Array.from({ length: 32 }, () => "BB").join(":");

const facts: FtpsCertificateFactsV1 = {
  subject: "CN=ftp.example.test",
  issuer: "CN=Example CA",
  subjectAlternativeNames: ["DNS:ftp.example.test"],
  unshownAlternativeNames: 0,
  notBefore: "2026-01-01T00:00:00Z",
  notAfter: "2027-01-01T00:00:00Z",
};

function ftps(overrides: Partial<ConnectionProjection> = {}): ConnectionProjection {
  return {
    connectionId: "connection.ftps",
    connectionRevision: "revision.ftps.1",
    displayName: "Partner",
    presentationOrder: 0,
    access: { protocol: "ftps", config: {
      schemaVersion: 1, host: "ftp.example.test", port: 21, mode: "explicit", username: "partner",
    } },
    credentialBindingId: "binding.ftps.1",
    credentialSource: { kind: "vaultStatic" },
    availability: "unchecked",
    ...overrides,
  };
}

function observation(
  kind: FtpsCertificateObservationProjection["kind"],
  trustEpoch: number,
  overrides: Partial<FtpsCertificateObservationProjection> = {},
): FtpsCertificateObservationProjection {
  return {
    observationId: `ftps-certificate-observation-${"0".repeat(31)}1`,
    kind,
    host: "ftp.example.test",
    port: 21,
    fingerprint: FINGERPRINT_B,
    facts: { ...facts, subject: "CN=renewed.example.test" },
    trustEpoch,
    observedAtUnixMs: 1_790_000_000_000,
    ...overrides,
  };
}

const trust: FtpsCertificateTrustV1 = {
  host: "ftp.example.test", port: 21, fingerprint: FINGERPRINT_A, facts,
  trustEpoch: 1, confirmedAtUnixMs: 1_789_000_000_000,
};

/** A trust record confirmed for another endpoint (old-ftp:990). */
const foreignTrust: FtpsCertificateTrustV1 = { ...trust, host: "old-ftp.example.test", port: 990 };

function mount(absolutePath = "/pub/outbox", connectionId = "connection.ftps"): MountedRootProjection {
  return { mountId: "mount.ftps", connectionId, displayName: "Outbox", root: { protocol: "ftps", config: { absolutePath } } };
}

function registry(connections: ConnectionProjection[], mountedRoots: MountedRootProjection[] = []): ConnectionRegistrySnapshot {
  return {
    documentRevision: 4, connections, mountedRoots,
    connectionDeletionTombstoneCount: 0, credentialCleanupTombstoneCount: 0,
  };
}

const issue = (code: BrowserErrorCode): BrowserIssue => ({ code, recovery: "boundedBackoff", message: code });

describe("FTPS trust state", () => {
  test("a Connection with nothing observed or trusted is untrusted, and another protocol has no FTPS state", () => {
    expect(ftpsTrustState(ftps())).toEqual({ kind: "untrusted" });
    expect(ftpsTrustBlocksConnections(ftpsTrustState(ftps()))).toBe(false);
    const sftp: ConnectionProjection = { ...ftps(), access: { protocol: "sftp", config: {
      schemaVersion: 1, host: "sftp.example.test", port: 22, username: "browse", authentication: "password",
    } } };
    expect(ftpsTrustState(sftp)).toBeNull();
  });

  test("first contact offers its observation for native confirmation and blocks connections", () => {
    const first = observation("firstContact", 0);
    const state = ftpsTrustState(ftps({ certificateObservation: first }));
    expect(state).toEqual({ kind: "firstContact", observation: first });
    expect(ftpsTrustBlocksConnections(state)).toBe(true);
    expect(confirmableCertificate(state)).toBe(first);
  });

  test("a trusted certificate reports when it last matched", () => {
    expect(ftpsTrustState(ftps({ certificateTrust: trust }))).toEqual({ kind: "trusted", trust });
    expect(ftpsTrustState(ftps({ certificateTrust: trust, certificateMatchedAtUnixMs: 5 })))
      .toEqual({ kind: "trusted", trust, matchedAtUnixMs: 5 });
    expect(confirmableCertificate(ftpsTrustState(ftps({ certificateTrust: trust })))).toBeNull();
  });

  test("a changed certificate (a renewal too) keeps both and is confirmable only through its reference", () => {
    const changed = observation("changed", 1);
    const state = ftpsTrustState(ftps({ certificateTrust: trust, certificateObservation: changed }));
    expect(state).toEqual({ kind: "changed", trust, observation: changed });
    expect(ftpsTrustBlocksConnections(state)).toBe(true);
    expect(confirmableCertificate(state)?.observationId).toBe(changed.observationId);
  });

  test("a trust record of another endpoint is never presented as this server's certificate", () => {
    expect(ftpsTrustState(ftps({ certificateTrust: foreignTrust }))).toEqual({ kind: "untrusted" });
  });

  test("an observation of another epoch, endpoint or kind is stale and ignored", () => {
    // Changed under epoch 0 while epoch 1 is trusted: an earlier Binding's.
    expect(ftpsTrustState(ftps({ certificateTrust: trust, certificateObservation: observation("changed", 0) })))
      .toEqual({ kind: "trusted", trust });
    // A first contact while a certificate is trusted does not describe this Binding.
    expect(ftpsTrustState(ftps({ certificateTrust: trust, certificateObservation: observation("firstContact", 1) })))
      .toEqual({ kind: "trusted", trust });
    // A change without any trust record cannot be compared.
    expect(ftpsTrustState(ftps({ certificateObservation: observation("changed", 0) }))).toEqual({ kind: "untrusted" });
    expect(ftpsTrustState(ftps({ certificateObservation: observation("firstContact", 0, { port: 990 }) })))
      .toEqual({ kind: "untrusted" });
    expect(ftpsTrustState(ftps({ certificateObservation: observation("firstContact", 0, { host: "other.test" }) })))
      .toEqual({ kind: "untrusted" });
  });

  test("labels bracket IPv6 literals, keep the literal path and name the mode", () => {
    expect(ftpsEndpointLabel("fd00::1", 990)).toBe("[fd00::1]:990");
    expect(ftpsLocationLabel(ftps(), "/pub/%2e%2e/outbox")).toBe("ftps://partner@ftp.example.test:21/pub/%2e%2e/outbox");
    expect(ftpsModeKey("explicit")).toBe("connections.ftp.modeExplicit");
    expect(ftpsModeKey("implicit")).toBe("connections.ftp.modeImplicit");
  });
});

describe("what reaches the server before its certificate is trusted (WP10b review rule, WP11b review F5/P2-5)", () => {
  test("explicit sent AUTH TLS and the ClientHello, implicit the ClientHello, maybe a TLS 1.3 compatibility CCS, never USER/PASS", () => {
    expect(en[ftpsSentBeforeTrustKey("explicit")]).toBe("Before checking the certificate, Prisena sent AUTH TLS and the TLS ClientHello, and with TLS 1.3 possibly a compatibility ChangeCipherSpec; it then closed the connection, without guaranteeing a TLS alert. The user name and password were never sent.");
    expect(en[ftpsSentBeforeTrustKey("implicit")]).toBe("Before checking the certificate, Prisena sent the TLS ClientHello, and with TLS 1.3 possibly a compatibility ChangeCipherSpec; it then closed the connection, without guaranteeing a TLS alert. The user name and password were never sent.");
    expect(en[ftpsSentBeforeTrustKey("implicit")]).not.toMatch(/AUTH TLS/);
    expect(en[ftpsFormSentBeforeTrustKey("explicit")]).toMatch(/AUTH TLS and the TLS ClientHello, and with TLS 1\.3 possibly a compatibility ChangeCipherSpec/);
    expect(en[ftpsFormSentBeforeTrustKey("implicit")]).not.toMatch(/AUTH TLS/);
    for (const key of [
      ftpsSentBeforeTrustKey("explicit"), ftpsSentBeforeTrustKey("implicit"),
      ftpsFormSentBeforeTrustKey("explicit"), ftpsFormSentBeforeTrustKey("implicit"),
      "connections.ftp.trust.firstContactDetail", "connections.ftp.trust.untrustedDetail",
      "connections.ftp.check.refused.certificateObserved", "connections.ftp.certificateMessage",
      "connections.ftp.certificateEndpointChanged", "connections.ftp.trust.changedDetail",
    ] as const) {
      expect(en[key]).not.toMatch(/nothing was sent|before sending anything|before anything is sent/i);
      // Never "only the ClientHello": TLS 1.3 also sends a compatibility CCS.
      expect(en[key]).not.toMatch(/(sent|sends) only (AUTH TLS and )?the TLS ClientHello/);
      // A refusal closes the connection; an alert is not guaranteed.
      expect(en[key]).not.toMatch(/then only the refusal alert/);
    }
    expect(en["connections.ftp.check.refused.certificateObserved"]).toMatch(/before the user name or password was sent/);
  });

  test("the transport label does not claim a certificate was confirmed", () => {
    expect(en["connections.ftp.transportPinned"]).not.toMatch(/confirmed/i);
    expect(en["connections.ftp.transportPinned"]).toMatch(/certificate checked before sign-in/);
  });
});

describe("FTPS Mounted Root Check presentation", () => {
  const directory = (
    completeness: "serverReported" | "knownTruncated" | "firstBatchOnly",
    entries: number,
    omittedNames = 0,
    serverTruncated = false,
  ): FtpsMountedRootCheckOutcome => ({ kind: "directory", completeness, entries, omittedNames, serverTruncated });

  test("a directory states how much of its listing was seen, never more than the server reported", () => {
    expect(ftpsRootCheckPresentation(directory("serverReported", 3))).toEqual({
      tone: "success", message: "connections.ftp.check.directory",
      completeness: "connections.ftp.check.serverReported", entries: 3,
    });
    expect(en["connections.ftp.check.serverReported"]).toMatch(/close_notify/);
    expect(en["connections.ftp.check.serverReported"]).not.toMatch(/complete\b/);
  });

  test("a known truncation says whether the server noticed it, Prisena omitted names, or both (F1)", () => {
    expect(ftpsRootCheckPresentation(directory("knownTruncated", 2000, 0, true))).toEqual({
      tone: "warning", message: "connections.ftp.check.directory",
      completeness: "connections.ftp.check.knownTruncated", entries: 2000,
      truncation: ["connections.ftp.check.truncatedByServer"], omittedNames: 0,
    });
    expect(ftpsRootCheckPresentation(directory("knownTruncated", 1, 1)).truncation)
      .toEqual(["connections.ftp.check.namesOmitted"]);
    expect(ftpsRootCheckPresentation(directory("knownTruncated", 7, 2, true)).truncation)
      .toEqual(["connections.ftp.check.truncatedByServer", "connections.ftp.check.namesOmitted"]);
    expect(en["connections.ftp.check.truncatedByServer"]).toMatch(/server's completion reply said it truncated/);
    expect(en["connections.ftp.check.namesOmitted"]).toMatch(/Prisena omitted names it cannot represent or lines it cannot read: \{count\}/);
    expect(en["connections.ftp.check.knownTruncated"]).not.toMatch(/or some names could not be represented/);
  });

  test("first-batch-only is the check's own limit, worded without batches (F1b)", () => {
    const presentation = ftpsRootCheckPresentation(directory("firstBatchOnly", 501));
    expect(presentation.completeness).toBe("connections.ftp.check.firstBatchOnly");
    expect(en["connections.ftp.check.firstBatchOnly"]).toBe("Only the first {count} names were read; more names followed them.");
    expect(ftpsRootCheckPresentation(directory("firstBatchOnly", 501, 3)).truncation)
      .toEqual(["connections.ftp.check.namesOmitted"]);
  });

  test("an interrupted listing is never a success and never 'stopped before the path' (F1b)", () => {
    const presentation = ftpsRootCheckPresentation({ kind: "interrupted", entries: 500, issue: issue("protocol") });
    expect(presentation.tone).toBe("warning");
    expect(presentation.message).toBe("connections.ftp.check.interrupted");
    expect(presentation.completeness).toBe("connections.ftp.check.interruptedCount");
    expect(presentation.entries).toBe(500);
    expect(en["connections.ftp.check.interrupted"]).toMatch(/did not end with an authenticated end/);
    expect(en["connections.ftp.check.interrupted"]).toMatch(/may be incomplete/);
    expect(en["connections.ftp.check.interrupted"]).not.toMatch(/before reaching the path/);
  });

  test("MLST keeps the entry kind of a path that is not a directory", () => {
    const shown = (entryKind: Extract<FtpsMountedRootCheckOutcome, { kind: "notDirectory" }>["entryKind"]) =>
      ftpsRootCheckPresentation({ kind: "notDirectory", entryKind }).message;
    expect(shown("file")).toBe("connections.ftp.check.notDirectory.file");
    expect(shown("symlink")).toBe("connections.ftp.check.notDirectory.symlink");
    expect(shown("unsupported")).toBe("connections.ftp.check.notDirectory.other");
    expect(shown("unknown")).toBe("connections.ftp.check.notDirectory.unknown");
    expect(en["connections.ftp.check.notDirectory.symlink"]).toMatch(/the server reports links its own way, and Prisena does not verify where it points/);
    expect(en["connections.ftp.check.notDirectory.file"]).toMatch(/MLST names this path as a file/);
  });

  test("550 proves nothing, and a refused permission says so", () => {
    expect(ftpsRootCheckPresentation({ kind: "indeterminate", issue: issue("unknownCause") }).message)
      .toBe("connections.ftp.check.indeterminate");
    expect(en["connections.ftp.check.indeterminate"]).toMatch(/550/);
    expect(en["connections.ftp.check.indeterminate"]).toMatch(/nothing is proven/);
    expect(ftpsRootCheckPresentation({ kind: "indeterminate", issue: issue("permissionDenied") }).message)
      .toBe("connections.ftp.check.permissionDenied");
  });

  test("each NotQualified finding has its own words (TLS, PROT and the data certificate are told apart here)", () => {
    const shown = (finding: Extract<FtpsMountedRootCheckOutcome, { kind: "notQualified" }>["finding"]) =>
      ftpsRootCheckPresentation({ kind: "notQualified", finding, issue: issue("unsupportedPath") });
    expect(shown("machineListingUnavailable").message).toBe("connections.ftp.check.machineListingUnavailable");
    expect(shown("tlsRefused").message).toBe("connections.ftp.check.tlsRefused");
    expect(shown("dataProtectionRefused").message).toBe("connections.ftp.check.dataProtectionRefused");
    expect(shown("dataCertificateMismatch").message).toBe("connections.ftp.check.dataCertificateMismatch");
    expect(shown("tlsRefused").tone).toBe("error");
    expect(en["connections.ftp.check.machineListingUnavailable"]).toMatch(/MLSD/);
    expect(en["connections.ftp.check.machineListingUnavailable"]).toMatch(/never parses LIST/);
    expect(en["connections.ftp.check.tlsRefused"]).toMatch(/never falls back to plaintext/);
    expect(en["connections.ftp.check.dataProtectionRefused"]).toMatch(/PBSZ 0 \/ PROT P/);
    // P1-1: USER/PASS had gone over the verified control connection.
    const data = en["connections.ftp.check.dataCertificateMismatch"];
    expect(data).toMatch(/had already gone over the verified control connection/);
    expect(data).toMatch(/nothing received on the data connection was used/);
    expect(data).not.toMatch(/before the user name or password was sent/);
  });

  test("every refusal cause reads as its own sentence; only the attempt budget names 4 per minute (F4, F5, F9, P2-1)", () => {
    const causes = Object.keys(FTPS_REFUSAL_MESSAGES) as (keyof typeof FTPS_REFUSAL_MESSAGES)[];
    expect(causes.length).toBe(17);
    const sentences = new Set<string>();
    for (const cause of causes) {
      const presentation = ftpsRootCheckPresentation({ kind: "refused", cause, issue: issue("limit") });
      expect(presentation.message).toBe(FTPS_REFUSAL_MESSAGES[cause]);
      expect(presentation.completeness).toBeUndefined();
      sentences.add(en[presentation.message]);
      if (cause !== "attemptBudget") expect(en[presentation.message]).not.toMatch(/4 connection attempts/);
    }
    expect(sentences.size).toBe(causes.length);
    expect(en[FTPS_REFUSAL_MESSAGES.attemptBudget]).toMatch(/4 connection attempts for this minute/);
    expect(en[FTPS_REFUSAL_MESSAGES.certificateAwaitingReview]).toBe("A certificate awaits review, so the server was not contacted. Review it above.");
    expect(en[FTPS_REFUSAL_MESSAGES.passwordUnavailable]).toBe("This Connection has no usable password. Use Edit Access to enter it.");
    expect(en[FTPS_REFUSAL_MESSAGES.vaultLocked]).toMatch(/Unlock it/);
    expect(en[FTPS_REFUSAL_MESSAGES.certificateKeyNotProven]).toMatch(/did not prove that it holds the certificate's private key/);
    expect(en[FTPS_REFUSAL_MESSAGES.certificateUnusable]).toMatch(/X\.509 v1/);
    expect(en[FTPS_REFUSAL_MESSAGES.endpointUnavailable]).toMatch(/temporary \(4xx\) reply/);
    expect(en[FTPS_REFUSAL_MESSAGES.certificateAwaitingReview]).not.toMatch(/stopped at the server's certificate/);
  });

  test("the limits beside every result disclose FTP's path, completeness and identity limits", () => {
    const limits = en["connections.ftp.check.limits"];
    expect(limits).toMatch(/No file content was read/);
    expect(limits).toMatch(/intermediate directory/);
    expect(limits).toMatch(/at most what the server reported/);
    expect(limits).toMatch(/no object identity/);
  });
});

describe("an FTPS Check describes only the Revision, trust epoch, Mount and path it used", () => {
  const record: FtpsRootCheckRecord = {
    connectionRevision: "revision.ftps.1", trustEpoch: 1, absolutePath: "/pub/outbox",
    outcome: { kind: "directory", completeness: "serverReported", entries: 3, omittedNames: 0, serverTruncated: false },
  };

  test("any other Revision, epoch, Connection or path retires it", () => {
    expect(currentFtpsRootCheck(record, ftps({ certificateTrust: trust }), mount())).toBe(record);
    expect(currentFtpsRootCheck(record, ftps(), mount())).toBeNull();
    expect(currentFtpsRootCheck(record, ftps({ certificateTrust: { ...trust, trustEpoch: 2 } }), mount())).toBeNull();
    expect(currentFtpsRootCheck(record, ftps({ certificateTrust: trust, connectionRevision: "revision.ftps.2" }), mount())).toBeNull();
    expect(currentFtpsRootCheck(record, ftps({ certificateTrust: trust }), mount("/pub/outbox", "connection.other"))).toBeNull();
    expect(currentFtpsRootCheck(record, ftps({ certificateTrust: trust }), mount("/pub/other"))).toBeNull();
    // A foreign endpoint's record is epoch 0 for this Connection.
    expect(currentFtpsRootCheck(record, ftps({ certificateTrust: foreignTrust }), mount())).toBeNull();
    expect(currentFtpsRootCheck(undefined, ftps(), mount())).toBeNull();
  });

  test("a stop at the certificate is retired once its review is gone", () => {
    const certificate = { code: "trustChanged", recovery: "awaitTrustRepair", message: "TrustChanged" } as const;
    for (const cause of ["certificateObserved", "certificateAwaitingReview"] as const) {
      const stopped: FtpsRootCheckRecord = {
        connectionRevision: "revision.ftps.1", trustEpoch: 0, absolutePath: "/pub/outbox",
        outcome: { kind: "refused", cause, issue: certificate },
      };
      expect(currentFtpsRootCheck(stopped, ftps({ certificateObservation: observation("firstContact", 0) }), mount())).toBe(stopped);
      expect(currentFtpsRootCheck(stopped, ftps(), mount())).toBeNull();
    }
    // A key that was not proven left nothing to review: it stays for its Binding.
    const unproven: FtpsRootCheckRecord = {
      connectionRevision: "revision.ftps.1", trustEpoch: 0, absolutePath: "/pub/outbox",
      outcome: { kind: "refused", cause: "certificateKeyNotProven", issue: certificate },
    };
    expect(currentFtpsRootCheck(unproven, ftps(), mount())).toBe(unproven);
  });

  test("the reducer records checks and forgets them with credentials or a replaced registry", () => {
    const recorded = connectionsReducer(initialConnectionsState, {
      type: "ftps-root-check/recorded", mountId: "mount.ftps", record,
    });
    expect(recorded.ftpsRootChecks).toEqual({ "mount.ftps": record });
    expect(recorded.sftpRootChecks).toEqual({});
    expect(connectionsReducer(recorded, { type: "credentials/changed" }).ftpsRootChecks).toEqual({});
    expect(connectionsReducer(recorded, { type: "credentials/changed", invalidateChecks: false }).ftpsRootChecks)
      .toEqual({ "mount.ftps": record });
    expect(connectionsReducer(recorded, { type: "registry/replaced", registry: registry([]), route: { kind: "list" } }).ftpsRootChecks)
      .toEqual({});
  });
});

describe("FTPS wire decoding", () => {
  const remote = {
    mountId: "mount.ftps", connectionId: "connection.ftps", connectionName: "Partner",
    connectionRevision: "revision.ftps.1", transport: "ftpsPinnedCertificate",
    fileOpen: { kind: "none" },
  } as const;

  test("a pinned FTPS certificate belongs only to a remote directory; the transport names the protocol", () => {
    const root = {
      kind: "remoteDirectory", rootId: "root.ftps", displayName: "Outbox",
      displayPath: "ftps://partner@ftp.example.test:21/pub/outbox", remote,
    } as const;
    expect(decodeWorkspaceRoot(root)).toEqual(root);
    expect(() => decodeWorkspaceRoot({ ...root, kind: "objectStore" })).toThrow(/kind and transport/);
    expect(() => decodeWorkspaceRoot({ ...root, kind: "localDirectory" })).toThrow();
    expect(() => decodeWorkspaceRoot({ ...root, remote: undefined })).toThrow();
  });

  test("a registry's FTPS certificate facts belong to their own Connection", () => {
    expect(() => decodeConnectionRegistryRuntime({ status: "ready", registry: registry([ftps({ certificateTrust: foreignTrust })]) }))
      .toThrow(/certificate trust record of another endpoint/);
    expect(() => decodeConnectionRegistryRuntime({ status: "ready", registry: registry([
      ftps({ certificateObservation: observation("firstContact", 0, { port: 990 }) }),
    ]) })).toThrow(/certificate observation of another endpoint/);
    expect(() => decodeConnectionRegistryRuntime({ status: "ready", registry: registry([ftps({ certificateMatchedAtUnixMs: 5 })]) }))
      .toThrow(/certificate match without a trusted certificate/);
    const consistent = registry([ftps({
      certificateTrust: trust, certificateMatchedAtUnixMs: 5, certificateObservation: observation("changed", 1),
    })]);
    expect(decodeConnectionRegistryRuntime({ status: "ready", registry: consistent })).toEqual({ status: "ready", registry: consistent });
    // A stale epoch is not a decoding error: the trust panel ignores it.
    const stale = registry([ftps({ certificateTrust: trust, certificateObservation: observation("changed", 0) })]);
    expect(decodeConnectionRegistryRuntime({ status: "ready", registry: stale }).status).toBe("ready");
    // A settings replacement's registry is held to the same rule.
    expect(decodeRegistryReplacementResult({ changed: true, registry: registry([ftps({ certificateTrust: trust })]) }).changed).toBe(true);
    expect(() => decodeRegistryReplacementResult({ changed: true, registry: registry([ftps({ certificateTrust: foreignTrust })]) }))
      .toThrow(/another endpoint/);
  });

  test("FTPS-only certificate fields never appear on another protocol's Connection, nor SFTP's on FTPS", () => {
    const s3: ConnectionProjection = {
      ...ftps(),
      access: { protocol: "s3", config: {
        endpoint: { kind: "awsRegional", region: "us-east-1" }, addressing: "virtualHostedStyle", transport: "httpsSystemTrust",
      } },
    };
    for (const extra of [
      { certificateTrust: trust },
      { certificateObservation: observation("firstContact", 0) },
      { certificateMatchedAtUnixMs: 5 },
    ]) {
      expect(() => decodeConnectionRegistryRuntime({ status: "ready", registry: registry([{ ...s3, ...extra }]) }))
        .toThrow(/FTPS certificate facts on another protocol/);
    }
    expect(() => decodeConnectionRegistryRuntime({ status: "ready", registry: registry([ftps({ hostKeyMatchedAtUnixMs: 5 })]) }))
      .toThrow(/SFTP host-key facts on another protocol/);
  });

  test("a certificate confirmation must answer the Connection it asked about", () => {
    const request = { connectionId: "connection.ftps" };
    const confirmed = (connectionId: string) => ({
      kind: "confirmed", changed: true, documentRevision: 5,
      target: { kind: "connection", connectionId, connectionRevision: "revision.ftps.1", credentialBindingId: "binding.ftps.1" },
    });
    expect(decodeFtpsCertificateConfirmationOutcome(confirmed("connection.ftps"), request).kind).toBe("confirmed");
    expect(decodeFtpsCertificateConfirmationOutcome({ kind: "canceled" }, request).kind).toBe("canceled");
    expect(() => decodeFtpsCertificateConfirmationOutcome(confirmed("connection.other"), request)).toThrow(/does not answer the request/);
  });

  test("a Mounted Root Check reply must answer its own request", () => {
    const request = { mountId: "mount.ftps", connectionRevision: "revision.ftps.1", requestId: "ftps-check.1" };
    const reply = {
      ...request, absolutePath: "/pub/outbox", trustEpoch: 1,
      outcome: { kind: "directory", completeness: "serverReported", entries: 3, omittedNames: 0, serverTruncated: false },
    };
    expect(decodeFtpsMountedRootCheckResponse(reply, request).outcome)
      .toEqual({ kind: "directory", completeness: "serverReported", entries: 3, omittedNames: 0, serverTruncated: false });
    expect(() => decodeFtpsMountedRootCheckResponse({ ...reply, requestId: "other" }, request)).toThrow(/does not answer/);
    expect(() => decodeFtpsMountedRootCheckResponse({ ...reply, mountId: "mount.other" }, request)).toThrow(/does not answer/);
    expect(() => decodeFtpsMountedRootCheckResponse({ ...reply, connectionRevision: "revision.ftps.2" }, request)).toThrow();
    expect(() => decodeFtpsMountedRootCheckResponse({ ...reply, outcome: { kind: "directory", completeness: "complete", entries: 3 } }, request))
      .toThrow();
    expect(() => decodeFtpsMountedRootCheckResponse({
      ...reply, outcome: { kind: "notQualified", finding: "listFallback", issue: issue("unsupportedPath") },
    }, request)).toThrow();
  });

  test("a check result's completeness agrees with its omissions, and a directory is never 'not a directory'", () => {
    const request = { mountId: "mount.ftps", connectionRevision: "revision.ftps.1", requestId: "ftps-check.1" };
    const reply = (outcome: unknown) => ({ ...request, absolutePath: "/pub/outbox", trustEpoch: 1, outcome });
    const directory = (completeness: string, omittedNames: number, serverTruncated: boolean) =>
      reply({ kind: "directory", completeness, entries: 3, omittedNames, serverTruncated });
    for (const [completeness, omitted, truncated] of [
      ["serverReported", 1, false], ["serverReported", 0, true],
      ["knownTruncated", 0, false], ["firstBatchOnly", 0, true],
    ] as const) {
      expect(() => decodeFtpsMountedRootCheckResponse(directory(completeness, omitted, truncated), request))
        .toThrow(/omissions contradict/);
    }
    for (const [completeness, omitted, truncated] of [
      ["serverReported", 0, false], ["knownTruncated", 1, false], ["knownTruncated", 0, true],
      ["knownTruncated", 2, true], ["firstBatchOnly", 4, false],
    ] as const) {
      expect(decodeFtpsMountedRootCheckResponse(directory(completeness, omitted, truncated), request).outcome.kind)
        .toBe("directory");
    }
    expect(() => decodeFtpsMountedRootCheckResponse(reply({ kind: "notDirectory", entryKind: "directory" }), request))
      .toThrow(/directory as not a directory/);
    expect(decodeFtpsMountedRootCheckResponse(reply({ kind: "notDirectory", entryKind: "symlink" }), request).outcome)
      .toEqual({ kind: "notDirectory", entryKind: "symlink" });
    expect(decodeFtpsMountedRootCheckResponse(reply({ kind: "interrupted", entries: 0, issue: issue("protocol") }), request).outcome.kind)
      .toBe("interrupted");
    expect(() => decodeFtpsMountedRootCheckResponse(reply({ kind: "refused", issue: issue("limit") }), request)).toThrow();
    expect(() => decodeFtpsMountedRootCheckResponse(reply({ kind: "refused", cause: "budget", issue: issue("limit") }), request)).toThrow();
  });
});

describe("FTPS failures and Checks in words", () => {
  test("every code an FTPS command returns reads as words, never as the code", () => {
    for (const code of [
      "ftpsPasswordUnrepresentable", "ftpsCertificateObservationStale", "ftpsCertificateSheetUnavailable",
      "ftpsMountedRootCheckUnavailable", "unsupportedConnectionProtocol", "staleConnectionRevision",
      "unknownMountedRoot", "unknownConnection", "invalidRequest",
    ]) {
      const key = connectionMutationFailureKey(code);
      expect({ code, key }).not.toEqual({ code, key: null });
      expect(en[ftpsCheckFailureKey(code)]).not.toContain(code);
    }
    expect(ftpsCheckFailureKey("vaultCanceled")).toBe("connections.ftp.check.unlockCanceled");
    expect(ftpsCheckFailureKey("someFutureNativeCode")).toBe("connections.ftp.error.checkUnavailable");
    expect(en["connections.ftp.error.passwordUnrepresentable"]).toMatch(/line break or NUL/);
    // An FTPS refusal for want of the opt-in path names FTPS, not SFTP too.
    expect(ftpsCheckFailureKey("unsupportedConnectionProtocol")).toBe("connections.unsupportedProtocolFtps");
    expect(en["connections.unsupportedProtocolFtps"]).toMatch(/^FTPS needs the opt-in Storage Browser/);
    expect(en["connections.unsupportedProtocolFtps"]).not.toMatch(/SFTP/);
  });

  test("a failed certificate confirmation or dismissal never shows a wire code", () => {
    for (const code of [
      "ftpsCertificateObservationStale", "ftpsCertificateSheetUnavailable", "unsupportedConnectionProtocol",
      "staleConnectionRevision", "unknownConnection", "connectionMutationFailed",
      "staleSettingsDocumentRevision", "Connection registry is unavailable", "someFutureNativeCode",
    ]) {
      const shown = en[ftpsTrustFailureKey(code)];
      expect(shown).not.toContain(code);
      expect(shown.length).toBeGreaterThan(20);
    }
    // The document changed before the commit, so this action changed nothing
    // (the shared table's words, WP11b review F10).
    expect(ftpsTrustFailureKey("staleSettingsDocumentRevision")).toBe("connections.staleSettingsDocument");
    expect(en["connections.staleSettingsDocument"]).toContain("This action changed nothing");
    // Anything unknown may follow a committed record: point at the panel, claim nothing.
    expect(ftpsTrustFailureKey("someFutureNativeCode")).toBe("connections.ftp.error.trustActionFailed");
    expect(en["connections.ftp.error.trustActionFailed"]).not.toMatch(/nothing/i);
  });

  test("a ready FTPS Check says it stayed on this Mac", () => {
    const message = en[connectionCheckNoticeKey("ready", "ftps")];
    expect(message).toContain("Checked on this Mac only");
    expect(message).toContain("did not connect to the server");
    expect(message).toContain("Check Path");
    expect(connectionCheckNoticeKey("locked", "ftps")).toBe("connections.checkLocked");
  });
});
