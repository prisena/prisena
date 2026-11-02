import { expect, spyOn, test } from "bun:test";
import { act } from "react";
import { HdfsCheckResult, currentHdfsCheck, useHdfsCheckRetryPending } from "../src/components/connections/HdfsCheckResult";
import { ConnectionDetail } from "../src/components/connections/ConnectionsSidebar";
import { HDFS_CHECK_FAILURE_CLASSES, HDFS_CHECK_FAILURE_REASONS } from "../src/components/connections/connectionCheckNotice";
import { hdfsConnectionCheckFixture } from "../src/api/browserFixtures";
import { decodeHdfsConnectionCheckResponse } from "../src/api/decode";
import { inspectorApi } from "../src/api";
import type { ConnectionProjection, HdfsConnectionCheckResponse, HdfsConnectionSettingsV1 } from "../src/api/types";
import { I18nProvider, messages } from "../src/i18n";
import { englishMarkup as render } from "./markupQueries";
import { buttonNamed, mountReactDom } from "./reactDomFixture";
import { useConnectionsRegistry } from "../src/components/connections/useConnectionsRegistry";

const config: HdfsConnectionSettingsV1 = {
  schemaVersion: 1, realm: "EXAMPLE.TEST", clientPrincipal: "viewer@EXAMPLE.TEST",
  kdcEndpoints: [{ host: "192.0.2.88", port: 88 }],
  nameNode: { endpoint: { host: "192.0.2.20", port: 8020 }, servicePrincipal: "nn/explicit@EXAMPLE.TEST" },
  dataNodeMappings: [{ advertisedEndpoint: { host: "192.0.2.66", port: 9866 },
    connectEndpoint: { host: "192.0.2.66", port: 9868 }, servicePrincipal: "dn/explicit@EXAMPLE.TEST" }],
  protection: "aes256Sha2GssapiPrivacyV1",
};
const request = { connectionId: "connection.hdfs", connectionRevision: "revision.hdfs.1", requestId: "check.hdfs" };
const connection: ConnectionProjection = { ...request, displayName: "Fictitious HDFS", presentationOrder: 0,
  credentialBindingId: "binding.hdfs", credentialSource: { kind: "vaultStatic" }, availability: "unchecked",
  access: { protocol: "hdfs", config } };

test("HDFS Check renders only non-secret protocol observations and their scope", () => {
  const response = decodeHdfsConnectionCheckResponse(hdfsConnectionCheckFixture("success", request, config), request, config);
  const markup = render(<HdfsCheckResult response={response} />);
  for (const fact of [config.realm, config.clientPrincipal, config.nameNode.servicePrincipal, "20", "32 B", "auth-conf selected", "AP-REP verified", "Connection Revision", request.connectionRevision]) {
    expect(markup).toContain(fact);
  }
  expect(markup).toContain('role="status"');
  expect(markup).toContain("does not prove directory access, DataNode access or availability of the whole cluster");
  expect(markup).not.toContain("requested flags");
  for (const field of ["keytabBytes", "ticketBytes", "credentialBindingId", "sessionKey:", "password", "copyPath"]) {
    expect(markup).not.toContain(field);
  }
});

test("AuthPaused explains lockout risk, 60-second limiting and the Host retry time", () => {
  const response = decodeHdfsConnectionCheckResponse(hdfsConnectionCheckFixture("authPaused", request, config), request, config);
  const markup = render(<HdfsCheckResult response={response} />);
  expect(markup).toContain("Authentication paused");
  expect(markup).toContain("lock the account");
  expect(markup).toContain("at most once every 60 seconds");
  expect(markup).toContain("Next allowed Check:");
  expect(markup).toContain("No retry runs automatically");
  expect(markup).not.toContain("NameNode authentication and protection verified");
  const repeated: HdfsConnectionCheckResponse = { ...response, outcome: { kind: "authPaused", failure: null } };
  expect(render(<HdfsCheckResult response={repeated} />)).toContain("Authentication paused");
});

test("numeric-only and enctype policy failures have distinct recovery copy", () => {
  for (const [scenario, expected] of [["dnsNotImplemented", "Configure numeric IP addresses"], ["enctypePolicy", "required enctype 20 policy"]] as const) {
    const response = decodeHdfsConnectionCheckResponse(hdfsConnectionCheckFixture(scenario, request, config), request, config);
    expect(render(<HdfsCheckResult response={response} />)).toContain(expected);
  }
  // `satisfies Record<generated union, MessageKey>` also checks exhaustiveness
  // at typecheck time. Every generated value has real catalog copy at runtime.
  for (const key of [...Object.values(HDFS_CHECK_FAILURE_CLASSES), ...Object.values(HDFS_CHECK_FAILURE_REASONS)]) {
    expect(key.startsWith("connections.hdfs.")).toBe(true);
    expect(messages[key]).not.toBe(key);
  }
});

test("HDFS decoder refuses mismatched authority, absent pause time and incoherent proof", () => {
  const success = hdfsConnectionCheckFixture("success", request, config);
  expect(() => decodeHdfsConnectionCheckResponse({ ...success, requestId: "check.other" }, request, config)).toThrow();
  expect(() => decodeHdfsConnectionCheckResponse({ ...success, connectionRevision: "revision.other" }, request, config)).toThrow();
  const paused = hdfsConnectionCheckFixture("authPaused", request, config);
  expect(() => decodeHdfsConnectionCheckResponse({ ...paused, nextCheckAtUnixMs: null }, request, config)).toThrow();
  if (success.outcome.kind !== "succeeded") throw new Error("missing proof fixture");
  const facts = success.outcome.facts;
  for (const changed of [{ ...facts, answeredKdcEndpointOrdinal: 2 }, { ...facts, apRepVerified: false },
    { ...facts, authConfSelected: false }, { ...facts, sessionKeyEnctype: 18 },
    { ...facts, ticketExpiresAtUnixMs: success.observedAtUnixMs }, { ...facts, realm: "FOREIGN.TEST" },
    { ...facts, clientPrincipal: "other@EXAMPLE.TEST" }]) {
    expect(() => decodeHdfsConnectionCheckResponse({ ...success, outcome: { kind: "succeeded", facts: changed } }, request, config)).toThrow();
  }
  expect(decodeHdfsConnectionCheckResponse({ ...success,
    outcome: { kind: "succeeded", facts: { ...facts, acceptorSubkey: false } } }, request, config).outcome.kind).toBe("succeeded");
  for (const added of [{ keytab: "fictitious-secret" }, { ticket: "fictitious-secret" }, { sessionKey: "fictitious-secret" }]) {
    expect(() => decodeHdfsConnectionCheckResponse({ ...success, ...added }, request, config)).toThrow();
    expect(() => decodeHdfsConnectionCheckResponse({ ...success,
      outcome: { kind: "succeeded", facts: { ...facts, ...added } } }, request, config)).toThrow();
  }
});

test("an older HDFS Check never describes a replacement Revision or another Connection", () => {
  const hdfs = hdfsConnectionCheckFixture("success", request, config);
  const record = { revision: connection.connectionRevision, availability: "ready" as const, hdfs };
  expect(currentHdfsCheck(record, connection)).toBe(hdfs);
  expect(currentHdfsCheck(record, { ...connection, connectionRevision: "revision.hdfs.2" })).toBeUndefined();
  expect(currentHdfsCheck(record, { ...connection, connectionId: "connection.other" })).toBeUndefined();
});

for (const replaceBeforeReply of [true, false]) test(`HDFS Check and registry replacement remain fenced (replacement first: ${replaceBeforeReply})`, async () => {
  let currentConnection = connection;
  let revision = 1;
  const registry = spyOn(inspectorApi, "getConnectionRegistry").mockImplementation(async () => ({
    status: "ready", registry: { documentRevision: revision, connections: [currentConnection], mountedRoots: [],
      connectionDeletionTombstoneCount: 0, credentialCleanupTombstoneCount: 0 },
  }));
  const pending = Promise.withResolvers<HdfsConnectionCheckResponse>();
  let checkRequest = request;
  const check = spyOn(inspectorApi, "checkHdfsConnection").mockImplementation((incoming) => {
    checkRequest = incoming;
    return pending.promise;
  });
  let latest: ReturnType<typeof useConnectionsRegistry> | undefined;
  function Harness() {
    latest = useConnectionsRegistry({ canBindRootHere: true, onOpenMountedRoot: async () => {} });
    return null;
  }
  const view = () => {
    if (!latest) throw new Error("Connections have not mounted");
    return latest;
  };
  const dom = await mountReactDom(<I18nProvider><Harness /></I18nProvider>);
  try {
    await act(async () => { view().actions.go({ kind: "detail", connectionId: connection.connectionId }); });
    let task: Promise<void> = Promise.resolve();
    await act(async () => { task = view().actions.checkConnection(connection); });
    expect(view().state.busy).toBe(`check:${connection.connectionId}`);
    const replace = async () => {
      currentConnection = { ...connection, connectionRevision: "revision.hdfs.2" };
      revision = 2;
      await act(async () => { await view().actions.refresh(2); });
      expect(view().connection?.connectionRevision).toBe("revision.hdfs.2");
    };
    if (replaceBeforeReply) await replace();
    await act(async () => {
      pending.resolve(hdfsConnectionCheckFixture("success", checkRequest, config));
      await task;
    });
    if (!replaceBeforeReply) {
      expect(currentHdfsCheck(view().state.checks[connection.connectionId], connection)?.outcome.kind).toBe("succeeded");
      await replace();
    }
    expect(view().state.busy).toBeNull();
    expect(currentHdfsCheck(view().state.checks[connection.connectionId], currentConnection)).toBeUndefined();
    expect(view().state.notice).toBeNull();
  } finally {
    await dom.dispose();
    registry.mockRestore();
    check.mockRestore();
  }
});

function detail(hdfsAvailable: boolean, response?: HdfsConnectionCheckResponse) {
  const noop = () => {};
  return <ConnectionDetail registry={{ documentRevision: 1, connections: [connection], mountedRoots: [],
    connectionDeletionTombstoneCount: 0, credentialCleanupTombstoneCount: 0 }} connection={connection}
    checks={response ? { [connection.connectionId]: { revision: connection.connectionRevision, availability: "ready", hdfs: response } } : {}}
    hdfsAvailable={hdfsAvailable} vault={null} rootChecks={{}} sftpRootChecks={{}} ftpsRootChecks={{}}
    sftpAvailable={false} ftpsAvailable={false} busy={null} canBindRootHere rootSelectionInFlight={false}
    onBack={noop} onRename={noop} onEditAccess={noop} onDelete={noop} onMount={noop} onEditMount={noop}
    onForgetMount={noop} onCheck={noop} onRevoke={noop} onCheckRoot={noop} onOpenRoot={noop}
    onConfirmHostKey={noop} onDismissHostKey={noop} onConfirmCertificate={noop} onDismissCertificate={noop} />;
}

test("only opt-in enables HDFS Check and shows the authentication result", async () => {
  const success = hdfsConnectionCheckFixture("success", request, config);
  const dom = await mountReactDom(<I18nProvider>{detail(false, success)}</I18nProvider>);
  try {
    expect(buttonNamed(dom.container, "Check Connection").disabled).toBe(true);
    expect(dom.container.querySelector("[data-hdfs-check]")).toBeNull();
    await dom.update(<I18nProvider>{detail(true, success)}</I18nProvider>);
    expect(buttonNamed(dom.container, "Check Connection").disabled).toBe(false);
    expect(dom.container.querySelector('[data-hdfs-check="succeeded"]')).not.toBeNull();
    const paused = hdfsConnectionCheckFixture("authPaused", request, config);
    await dom.update(<I18nProvider>{detail(true, paused)}</I18nProvider>);
    expect(buttonNamed(dom.container, "Check Connection").disabled).toBe(true);
  } finally { await dom.dispose(); }
});

test("the retry display timer enables Check without starting a request", async () => {
  const response = hdfsConnectionCheckFixture("authPaused", request, config);
  function Harness({ result }: { result?: HdfsConnectionCheckResponse }) {
    return <button type="button" disabled={useHdfsCheckRetryPending(result)}>Check</button>;
  }
  const dom = await mountReactDom(<Harness result={response} />);
  try {
    expect(buttonNamed(dom.container, "Check").disabled).toBe(true);
    await act(async () => {
      await dom.update(<Harness result={{ ...response, nextCheckAtUnixMs: Date.now() - 1 }} />);
    });
    expect(buttonNamed(dom.container, "Check").disabled).toBe(false);
  } finally { await dom.dispose(); }
});

test("the Browser Mock refuses HDFS Check on the legacy path", async () => {
  // This test has no browser preview flag, and performs no network work.
  await expect(inspectorApi.checkHdfsConnection(request, config)).rejects.toThrow("unsupportedConnectionProtocol");
});
