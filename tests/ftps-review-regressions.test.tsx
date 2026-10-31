/**
 * WP11b review fixes (frontend, wire, UX and documentation): permanent
 * regressions for the findings that live in the WebView. Each test names
 * the `review_*` reproduction it replaces (ported from
 * `tests/review-wp11b-ftps.test.tsx`, which failed on 8c3875cc); the native
 * facts behind them are locked by the Rust tests in `ftps_source/tests.rs`.
 */
import { describe, expect, test } from "bun:test";
import { act } from "react";
import { I18nProvider, messages as en } from "../src/i18n";
import { inspectorApi } from "../src/api";
import type { ConnectionProjection } from "../src/api";
import { cloneBrowserConnectionRegistry, replaceBrowserConnectionRegistry } from "../src/api/browserFixtures";
import { useConnectionsRegistry } from "../src/components/connections/useConnectionsRegistry";
import { validFtpsDisplayName, FtpsConnectionForm, FtpsMountForm } from "../src/components/connections/FtpsConnectionForm";
import { SftpConnectionForm, SftpMountForm, validSftpDisplayName } from "../src/components/connections/SftpConnectionForm";
import { isUnsafeDisplayCharacter, validMountDisplayName, validSheetDisplayName } from "../src/components/connections/displayText";
import {
  connectionFailureMessageKey,
  connectionMutationFailureKey,
  sftpCheckFailureKey,
} from "../src/components/connections/connectionMutations";
import { FTPS_REFUSAL_MESSAGES, ftpsRootCheckPresentation, ftpsSentBeforeTrustKey } from "../src/components/connections/ftpsTrust";
import { ftpsFact, pausedFact, rootSummaryFacts, sftpFact } from "../src/components/explorer/storageBrowserRows";
import type { MessageKey } from "../src/i18n";
import { mountReactDom } from "./reactDomFixture";
import { createStorageBrowserMockPort } from "../src/workbench/storageBrowserMock";
import { createStorageBrowserController, STORAGE_BROWSER_ROOT } from "../src/workbench/useStorageBrowser";
import { projectionRows } from "../src/workbench/workspaceBrowserReducer";
import { settle } from "./workspace-browser-port";

const sleep = (milliseconds: number) => new Promise((resolve) => setTimeout(resolve, milliseconds));

const submit = async (container: ParentNode) => {
  const form = container.querySelector("form");
  if (!form) throw new Error("Missing form");
  await act(async () => { form.dispatchEvent(new Event("submit", { bubbles: true, cancelable: true })); });
};

function reasonText(fact: ReturnType<typeof pausedFact>): string {
  const reason = fact.params?.reason;
  if (reason?.kind !== "message") throw new Error("missing reason");
  return en[reason.key];
}

describe("FTPS words match what native can mean", () => {
  // Was review_ftps_unknown_cause_is_not_always_a_550 (F3).
  test("an FTPS unknown cause never claims the server answered 550", () => {
    // Native pauses an FTPS Root with UnknownCause when the registry lost its
    // Mount (host.rs registry listener -> registry_unavailable), with no FTP
    // reply involved: the Explorer must not assert that the server answered 550.
    const fact = ftpsFact(pausedFact("unknownCause", "budgetedPermissionRecheck", undefined, "budgetedWhileActivated"));
    expect(reasonText(fact)).not.toMatch(/answered 550/);
    expect(reasonText(fact)).toMatch(/the cause is not known/);
    // 550's ambiguity is still named, as one possible cause among others.
    expect(reasonText(fact)).toMatch(/550/);
    expect(reasonText(fact)).toMatch(/mounted path or Connection was removed/);
  });

  // Was review_check_path_credential_refusal_names_the_missing_password_remedy (F9).
  test("a Check Path without a usable password names Edit Access, a locked vault the unlock", () => {
    const missing = ftpsRootCheckPresentation({
      kind: "refused", cause: "passwordUnavailable",
      issue: { code: "credentialUnavailable", recovery: "awaitCredentialAvailability", message: "CredentialUnavailable" },
    });
    expect(en[missing.message]).toMatch(/Edit Access|enter the password/i);
    expect(en[missing.message]).not.toMatch(/Unlock/);
    const locked = ftpsRootCheckPresentation({
      kind: "refused", cause: "vaultLocked",
      issue: { code: "credentialUnavailable", recovery: "awaitCredentialAvailability", message: "CredentialUnavailable" },
    });
    expect(en[locked.message]).toMatch(/Unlock it/);
  });

  // Was review_check_path_limit_refusal_does_not_assert_the_attempt_budget_alone (F4).
  test("only an attempt-budget refusal names the 4 connection attempts", () => {
    for (const cause of ["capacity", "requestRate", "protocolLimit", "observationCapacity", "timedOut"] as const) {
      const presentation = ftpsRootCheckPresentation({
        kind: "refused", cause,
        issue: { code: "limit", recovery: "awaitCapacityOrScopeChange", message: "Limit" },
      });
      expect(en[presentation.message]).not.toMatch(/has used its 4 connection attempts/);
    }
    expect(en[FTPS_REFUSAL_MESSAGES.attemptBudget]).toMatch(/has used its 4 connection attempts/);
  });

  // Was review_first_contact_copy_does_not_say_only_the_client_hello_was_sent (F5).
  test("first-contact copy never says only the ClientHello was sent", () => {
    // rustls (TLS 1.3) sends a compatibility ChangeCipherSpec right after the
    // ServerHello, before the certificate is checked; no alert is guaranteed.
    for (const key of [
      "connections.ftp.trust.firstContactDetail",
      "connections.ftp.sentBeforeTrustExplicit",
      "connections.ftp.sentBeforeTrustImplicit",
      "connections.ftp.sentBeforeTrustFormExplicit",
      "connections.ftp.sentBeforeTrustFormImplicit",
    ] as const) {
      expect(en[key]).not.toMatch(/(sent|sends) only (AUTH TLS and )?the TLS ClientHello/);
    }
    expect(en[ftpsSentBeforeTrustKey("explicit")]).toMatch(/possibly a compatibility ChangeCipherSpec/);
    expect(en[ftpsSentBeforeTrustKey("explicit")]).toMatch(/without guaranteeing a TLS alert/);
  });

  test("the Explorer's certificate pause holds for a first contact, a change, an unproven key and an unusable certificate", () => {
    const fact = ftpsFact(pausedFact("trustChanged", "awaitTrustRepair", undefined, "budgetedWhileActivated"));
    const reason = reasonText(fact);
    expect(reason).toBe("the server's certificate could not be verified; review it in Connections");
    expect(reason).not.toMatch(/changed/);
    expect(fact.detail?.message).toBe("storageBrowser.recovery.ftpsCertificateReview");
    expect(en["storageBrowser.recovery.ftpsCertificateReview"]).toMatch(/why the certificate cannot be used/);
  });

  test("the Explorer's TLS reason lists the data certificate too, and Check Path tells which", () => {
    const fact = ftpsFact(pausedFact("unsupportedPath", "explicitRetry", "tlsListingNotQualified", "budgetedWhileActivated"));
    expect(reasonText(fact)).toMatch(/AUTH TLS/);
    expect(reasonText(fact)).toMatch(/PBSZ\/PROT P/);
    expect(reasonText(fact)).toMatch(/a data connection presented another certificate than the trusted one/);
    expect(reasonText(fact)).toMatch(/Check Path in Connections tells which/);
  });
});

describe("the forms refuse what native refuses, in their own words", () => {
  // Was review_ftps_form_refuses_a_name_native_refuses (F11).
  test("the FTPS form refuses a name native refuses", () => {
    // application_settings.rs is_valid_bounded_text: value.trim() == value.
    expect(validFtpsDisplayName("Exports ")).toBe(false);
    expect(validFtpsDisplayName(" Exports")).toBe(false);
    expect(validFtpsDisplayName("Exports")).toBe(true);
  });

  test("SFTP and FTPS names refuse non-ordinary spaces and invisible characters, but keep real marks", () => {
    for (const character of [
      " ", " ", " ", " ", "　", "͏", "ᅟ", "ㅤ", "️", "ﾠ",
      "឴", "᠋", "\u{E0100}", " ", "‮", "​", "﻿", "\u0085", "\u0007",
    ]) {
      expect(validFtpsDisplayName(`Prod${character}Files`)).toBe(false);
      expect(validSftpDisplayName(`Prod${character}Files`)).toBe(false);
    }
    for (const name of ["Café", "Café", "नमस्ते", "Prod files", "東京"]) {
      expect(validSheetDisplayName(name)).toBe(true);
    }
    expect(validSheetDisplayName("x".repeat(256))).toBe(true);
    expect(validSheetDisplayName("é".repeat(129))).toBe(false);
    expect(validSheetDisplayName("")).toBe(false);
    expect(isUnsafeDisplayCharacter(0x20)).toBe(false);
    expect(isUnsafeDisplayCharacter(0x0301)).toBe(false);
  });

  test("a mounted path's name follows native's common rule: trimmed, bounded, no C0 control", () => {
    expect(validMountDisplayName("Outbox")).toBe(true);
    expect(validMountDisplayName("Outbox ")).toBe(false);
    expect(validMountDisplayName("\u0085Outbox")).toBe(false);
    expect(validMountDisplayName("Out\u0001box")).toBe(false);
    // Native's mount rule refuses C0 and DEL only; Rust's trim keeps U+FEFF.
    expect(validMountDisplayName("Out\u0085box")).toBe(true);
    expect(validMountDisplayName("Outbox﻿")).toBe(true);
    expect(validMountDisplayName("x".repeat(257))).toBe(false);
  });

  test("each form names the rule it refused", async () => {
    const shown: string[] = [];
    const dom = await mountReactDom(<I18nProvider>
      <FtpsConnectionForm mode="create" busy={false}
        basis={{ kind: "createFtpsConnection", expectedDocumentRevision: 1, presentationOrder: 0 }}
        onCancel={() => {}} onSubmit={() => { shown.push("submitted"); }} />
    </I18nProvider>);
    try {
      const input = (label: string) => {
        const field = [...dom.container.querySelectorAll("label")].find((item) => item.textContent?.startsWith(label));
        const element = field?.querySelector("input");
        if (!element) throw new Error(`no ${label} input`);
        return element;
      };
      await dom.input(input("Name"), "Exports ");
      await dom.input(input("Server host or IP address"), "ftp.example.test");
      await dom.input(input("FTP user name"), "partner");
      await submit(dom.container);
      expect(dom.container.querySelector('[role="alert"]')?.textContent).toBe(en["connections.form.nameRefused"]);
      expect(shown).toEqual([]);
    } finally { await dom.dispose(); }
    const mount = await mountReactDom(<I18nProvider>
      <FtpsMountForm busy={false}
        basis={{ expectedDocumentRevision: 1, connectionId: "connection.ftps", expectedConnectionRevision: "revision.1" }}
        onCancel={() => {}} onSubmit={() => { shown.push("submitted"); }} />
    </I18nProvider>);
    try {
      const name = mount.container.querySelector("input")!;
      await mount.input(name, " Outbox");
      await submit(mount.container);
      expect(mount.container.querySelector('[role="alert"]')?.textContent).toBe(en["connections.form.mountNameRefused"]);
      expect(shown).toEqual([]);
    } finally { await mount.dispose(); }
  });
});

describe("the SFTP forms mirror native the same way (F11, SFTP benefits)", () => {
  test("an SFTP name or mount name native refuses is refused in the form's own words", async () => {
    const submitted: string[] = [];
    const dom = await mountReactDom(<I18nProvider>
      <SftpConnectionForm mode="create" busy={false}
        basis={{ kind: "createSftpConnection", expectedDocumentRevision: 1, presentationOrder: 0 }}
        onCancel={() => {}} onSubmit={() => { submitted.push("connection"); }} />
    </I18nProvider>);
    try {
      const field = (label: string) => [...dom.container.querySelectorAll("label")]
        .find((item) => item.textContent?.startsWith(label))?.querySelector("input");
      await dom.input(field("Name")!, "Archive\u00A0Server");
      await dom.input(field("Server host or IP address")!, "sftp.example.test");
      await dom.input(field("SSH user name")!, "browse");
      await submit(dom.container);
      expect(dom.container.querySelector('[role="alert"]')?.textContent).toBe(en["connections.form.nameRefused"]);
    } finally { await dom.dispose(); }
    const mount = await mountReactDom(<I18nProvider>
      <SftpMountForm busy={false}
        basis={{ expectedDocumentRevision: 1, connectionId: "connection.sftp", expectedConnectionRevision: "revision.1" }}
        onCancel={() => {}} onSubmit={() => { submitted.push("mount"); }} />
    </I18nProvider>);
    try {
      await mount.input(mount.container.querySelector("input")!, "Exports ");
      await submit(mount.container);
      expect(mount.container.querySelector('[role="alert"]')?.textContent).toBe(en["connections.form.mountNameRefused"]);
    } finally { await mount.dispose(); }
    expect(submitted).toEqual([]);
    expect(en["connections.sftp.bounds"]).not.toMatch(/^Enter a name/);
  });
});

describe("no raw wire code on any Connections path (F10)", () => {
  // Was review_ftps_create_with_a_stale_settings_document_reads_as_words (F10).
  test("an FTPS create with a stale settings document reads as words", async () => {
    const base = cloneBrowserConnectionRegistry();
    const original = inspectorApi.applyConnectionMutation;
    // What native returns when the settings document moved before the commit
    // (safe_registry_mutation_error: StaleDocumentRevision).
    inspectorApi.applyConnectionMutation = async () => { throw new Error("staleSettingsDocumentRevision"); };
    let latest: ReturnType<typeof useConnectionsRegistry> | null = null;
    function Harness() {
      latest = useConnectionsRegistry({ canBindRootHere: true, onOpenMountedRoot: async () => {} });
      return null;
    }
    const dom = await mountReactDom(<I18nProvider><Harness /></I18nProvider>);
    try {
      await act(async () => { await sleep(250); });
      const view = () => {
        if (!latest?.registry) throw new Error("the registry did not load");
        return latest;
      };
      const registry = view().registry!;
      await act(async () => {
        await view().actions.applyMutation({
          kind: "createFtpsConnection",
          expectedDocumentRevision: registry.documentRevision,
          displayName: "Partner two",
          presentationOrder: registry.connections.length,
          config: { schemaVersion: 1, host: "ftp.example.test", port: 21, mode: "explicit", username: "partner" },
        }, () => ({ kind: "list" }));
        await sleep(20);
      });
      const failure = view().state.failure ?? "";
      expect(failure).not.toContain("staleSettingsDocumentRevision");
      expect(failure).toBe(en["connections.staleSettingsDocument"]);
    } finally {
      inspectorApi.applyConnectionMutation = original;
      replaceBrowserConnectionRegistry(base);
      await dom.dispose();
    }
  });

  test("every settings, portable and registry code maps to words, and anything unknown to one generic sentence", () => {
    for (const code of [
      "staleSettingsDocumentRevision", "portableSettingsInvalid", "portableSettingsTooLarge",
      "portableSettingsNotRegularFile", "portableSettingsPathInvalid", "portableSettingsPickerFailed",
      "portableSettingsReadFailed", "portableSettingsWriteFailed", "settingsIdentityGenerationFailed",
      "Connection registry is unavailable", "connectionCheckFailed", "connectionRevocationFailed",
      "credentialCleanupFailed", "localSettingsUnavailable", "settingsRecoveryFailed",
      "settingsRecoveryNotRequired", "settingsRecoveryPrimaryChanged", "settingsRecoveryCommitIndeterminate",
      "invalid request ID", "connectionMutationFailed", "staleConnectionRevision", "unknownConnection",
      "vaultLocked", "hdfsKeytabInvalid", "sftpKeyChanged", "ftpsPasswordUnrepresentable",
    ]) {
      const key = connectionMutationFailureKey(code);
      expect({ code, key }).not.toEqual({ code, key: null });
      expect(en[key as MessageKey]).not.toContain(code);
    }
    expect(connectionMutationFailureKey("someFutureNativeCode")).toBeNull();
    expect(connectionFailureMessageKey("someFutureNativeCode")).toBe("connections.actionFailed");
    expect(en["connections.actionFailed"]).not.toMatch(/someFutureNativeCode/);
  });

  test("unsupportedConnectionProtocol names what is true for each protocol", () => {
    expect(connectionMutationFailureKey("unsupportedConnectionProtocol", "sftp")).toBe("connections.unsupportedProtocolSftp");
    expect(connectionMutationFailureKey("unsupportedConnectionProtocol", "ftps")).toBe("connections.unsupportedProtocolFtps");
    expect(connectionMutationFailureKey("unsupportedConnectionProtocol", "hdfs")).toBe("connections.unsupportedProtocolHdfs");
    expect(connectionMutationFailureKey("unsupportedConnectionProtocol", "s3")).toBe("connections.unsupportedProtocol");
    expect(connectionMutationFailureKey("unsupportedConnectionProtocol")).toBe("connections.unsupportedProtocol");
    expect(en["connections.unsupportedProtocolHdfs"]).not.toMatch(/SFTP|FTPS|Storage Browser/);
    expect(en["connections.unsupportedProtocol"]).not.toMatch(/SFTP|FTPS/);
    expect(en["connections.unsupportedProtocolSftp"]).toMatch(/^SFTP needs the opt-in Storage Browser/);
    expect(sftpCheckFailureKey("unsupportedConnectionProtocol")).toBe("connections.unsupportedProtocolSftp");
  });

  test("S3, SFTP and HDFS paths word their failures too", async () => {
    const base = cloneBrowserConnectionRegistry();
    const hdfs: ConnectionProjection = {
      connectionId: "connection.f10.hdfs",
      connectionRevision: "revision.f10.hdfs.1",
      displayName: "Cluster",
      presentationOrder: 7,
      access: { protocol: "hdfs", config: {
        schemaVersion: 1, nameNode: { host: "nn.example.test", port: 8020 }, clientPrincipal: "browse@EXAMPLE.TEST",
        servicePrincipal: "nn/nn.example.test@EXAMPLE.TEST", protection: "privacy",
      } },
      credentialBindingId: "binding.f10.hdfs.1",
      credentialSource: { kind: "vaultStatic" },
      availability: "unchecked",
    } as unknown as ConnectionProjection;
    const sftp: ConnectionProjection = {
      connectionId: "connection.f10.sftp",
      connectionRevision: "revision.f10.sftp.1",
      displayName: "Archive",
      presentationOrder: 8,
      access: { protocol: "sftp", config: {
        schemaVersion: 1, host: "sftp.example.test", port: 22, username: "browse", authentication: "password",
      } },
      credentialBindingId: "binding.f10.sftp.1",
      credentialSource: { kind: "vaultStatic" },
      availability: "unchecked",
    };
    replaceBrowserConnectionRegistry({ ...base, connections: [...base.connections, hdfs, sftp] });
    const original = { check: inspectorApi.checkConnection, revoke: inspectorApi.revokePreviousConnectionRevisions };
    let latest: ReturnType<typeof useConnectionsRegistry> | null = null;
    function Harness() {
      latest = useConnectionsRegistry({ canBindRootHere: true, onOpenMountedRoot: async () => {} });
      return null;
    }
    const dom = await mountReactDom(<I18nProvider><Harness /></I18nProvider>);
    try {
      await act(async () => { await sleep(250); });
      const view = () => {
        if (!latest?.registry) throw new Error("the registry did not load");
        return latest;
      };
      const find = (id: string) => view().registry!.connections.find((item) => item.connectionId === id)!;
      const run = async (subject: ConnectionProjection, code: string) => {
        inspectorApi.checkConnection = async () => { throw new Error(code); };
        await act(async () => { await view().actions.checkConnection(subject); await sleep(20); });
        return view().state.failure ?? "";
      };
      expect(await run(find("connection.f10.hdfs"), "unsupportedConnectionProtocol"))
        .toBe(en["connections.unsupportedProtocolHdfs"]);
      expect(await run(find("connection.f10.sftp"), "unsupportedConnectionProtocol"))
        .toBe(en["connections.unsupportedProtocolSftp"]);
      const s3 = view().registry!.connections.find((item) => item.access.protocol === "s3")!;
      expect(await run(s3, "Connection registry is unavailable")).toBe(en["connections.registryUnavailable"]);
      expect(await run(s3, "someFutureNativeCode")).toBe(en["connections.actionFailed"]);
      inspectorApi.revokePreviousConnectionRevisions = async () => { throw new Error("staleSettingsDocumentRevision"); };
      await act(async () => { await view().actions.revokePrevious(s3); await sleep(20); });
      expect(view().state.failure).toBe(en["connections.staleSettingsDocument"]);
    } finally {
      inspectorApi.checkConnection = original.check;
      inspectorApi.revokePreviousConnectionRevisions = original.revoke;
      replaceBrowserConnectionRegistry(base);
      await dom.dispose();
    }
  });
});

describe("the Explorer words truncation and omitted names truthfully (F2)", () => {
  const status = (traversal: unknown, coverage: Record<string, unknown> = {}) => ({
    projection: {
      view: { lease: "lease-1", epoch: 1, order: ["n1", "n2"] },
      status: {
        root: { kind: "active" },
        coverage: {
          scope: { kind: "queriedDirectory" }, traversal, progress: { kind: "available" },
          observedEntries: 2, unrepresentableEntries: 0, clientSkippedEntries: 0, ...coverage,
        },
        freshness: {
          state: { kind: "observed" }, leaseAcquisition: "freshPerOperation", calibrationMode: "budgetedWhileActivated",
        },
        navigation: {
          mode: "residentWindow", relocation: "retainedOnly", comparator: "noGlobalOrder", capabilityEpoch: 1,
          qualification: { client: "supported", server: "unknown", configuration: "supported", application: "notQualified" },
        },
      },
    },
  });

  test("an FTPS server-reported Root mirrors the server and never claims completeness", () => {
    const facts = rootSummaryFacts(status({ kind: "completedTraversal", basis: { kind: "serverReported" } }) as never, "ftps");
    expect(facts.map((fact) => fact.message)).toContain("storageBrowser.summary.ftpsServerReported");
  });

  test("a server notice and a client omission are different endings", () => {
    const serverNotice = ftpsFact({
      tone: "warning", message: "storageBrowser.partialRestart",
      params: { count: { kind: "count", value: 2 }, reason: { kind: "message", key: "storageBrowser.limit.serverTruncation" } },
    });
    expect(serverNotice.message).toBe("storageBrowser.issue.ftpsServerTruncated");
    expect(en["storageBrowser.issue.ftpsServerTruncated"]).toMatch(/ended normally \(226\)/);
    const omitted = ftpsFact({ tone: "warning", message: "storageBrowser.namesOmitted", params: { count: { kind: "count", value: 2 } } });
    expect(omitted.message).toBe("storageBrowser.issue.ftpsNamesOmitted");
    expect(en["storageBrowser.issue.ftpsNamesOmitted"]).toMatch(/Prisena omitted names it cannot represent/);
    expect(en["storageBrowser.issue.ftpsNamesOmitted"]).not.toMatch(/server (said it )?truncated/);
    // SFTP and the other sources keep the generic, equally truthful words.
    expect(sftpFact({ tone: "warning", message: "storageBrowser.namesOmitted", params: { count: { kind: "count", value: 2 } } }).message)
      .toBe("storageBrowser.namesOmitted");
    expect(en["storageBrowser.namesOmitted"]).not.toMatch(/stopped early|truncated/);
  });
});

describe("the Browser Mock's FTPS Root matches native (review: mock fidelity)", () => {
  const MOUNT = "mount.mock.ftps.outbox";
  const ROOT = "mock-ftps-root-mount-mock-ftps-outbox";
  const ftpsConnection = (trusted: boolean): ConnectionProjection => ({
    connectionId: "connection.mock.ftps",
    connectionRevision: "revision.mock.ftps.1",
    displayName: "Partner FTPS",
    presentationOrder: 3,
    access: { protocol: "ftps", config: {
      schemaVersion: 1, host: "ftp.example.test", port: 990, mode: "implicit", username: "partner",
    } },
    credentialBindingId: "binding.mock.ftps.1",
    credentialSource: { kind: "vaultStatic" },
    availability: "unchecked",
    ...(trusted
      ? { certificateTrust: {
          host: "ftp.example.test", port: 990, fingerprint: Array.from({ length: 32 }, () => "AB").join(":"),
          facts: { subjectAlternativeNames: [], unshownAlternativeNames: 0 }, trustEpoch: 1, confirmedAtUnixMs: 1_789_000_000_000,
        } }
      : { certificateObservation: {
          observationId: `ftps-certificate-observation-${"0".repeat(31)}1`, kind: "firstContact", host: "ftp.example.test",
          port: 990, fingerprint: Array.from({ length: 32 }, () => "CD").join(":"),
          facts: { subjectAlternativeNames: [], unshownAlternativeNames: 0 }, trustEpoch: 0, observedAtUnixMs: 1_790_000_000_000,
        } }),
  });

  async function rootStatus(trusted: boolean) {
    const base = cloneBrowserConnectionRegistry();
    replaceBrowserConnectionRegistry({
      ...base,
      connections: [...base.connections, ftpsConnection(trusted)],
      mountedRoots: [...base.mountedRoots, {
        mountId: MOUNT, connectionId: "connection.mock.ftps", displayName: "Outbox",
        root: { protocol: "ftps", config: { absolutePath: "/pub/outbox" } },
      }],
    });
    const queue: (() => void)[] = [];
    const mock = createStorageBrowserMockPort({ schedule: (run) => { queue.push(run); }, now: () => 1_700_000_000_000 });
    const controller = createStorageBrowserController({ port: mock, rootId: ROOT, windowRows: 50 });
    try {
      controller.start();
      await settle();
      for (let step = 0; step < 200 && queue.length > 0; step += 1) {
        queue.shift()!();
        await settle();
      }
      const projection = controller.getSnapshot().directories.get(STORAGE_BROWSER_ROOT)?.projection;
      return {
        names: projection ? projectionRows(projection).map((row) => row.name.display) : [],
        status: projection?.status,
      };
    } finally {
      controller.dispose();
      replaceBrowserConnectionRegistry(base);
    }
  }

  test("nothing is listed before the certificate is confirmed", async () => {
    const { names, status } = await rootStatus(false);
    expect(names).toEqual([]);
    expect(status?.freshness.state).toEqual({
      kind: "paused", issue: { code: "trustChanged", recovery: "awaitTrustRepair", message: "TrustChanged" },
    });
  });

  test("a trusted Root lists at most what the server reported, per operation", async () => {
    const { names, status } = await rootStatus(true);
    expect(names.length).toBeGreaterThan(0);
    expect(status?.coverage.traversal).toEqual({ kind: "completedTraversal", basis: { kind: "serverReported" } });
    expect(status?.freshness.leaseAcquisition).toBe("freshPerOperation");
  });
});
