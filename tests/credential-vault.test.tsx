import { describe, expect, test } from "bun:test";
import { renderToStaticMarkup } from "react-dom/server";
import { saveHdfsKeytab } from "../src/api/connections";
import { decodeCredentialVault, manageCredentialVault, readCredentialVault } from "../src/api/credentialVault";
import { CredentialVaultControls } from "../src/components/connections/CredentialVaultControls";
import { HdfsConnectionForm } from "../src/components/connections/HdfsConnectionForm";
import type { ConnectionMutationRequest, ConnectionProjection, CredentialVaultProjection, HdfsConnectionSettingsV2, HdfsKeytabSaveResponse } from "../src/generated/wire/types";
import { I18nProvider } from "../src/i18n";

const master: CredentialVaultProjection = { state: "unlocked", mode: "masterPassword", cleanupRequired: false, keytabCleanupPending: false };
const uninitialized: CredentialVaultProjection = { state: "uninitialized", mode: null, cleanupRequired: false, keytabCleanupPending: false };

const kerberos: HdfsConnectionSettingsV2 = {
  schemaVersion: 2,
  authentication: {
    kind: "kerberos", realm: "EXAMPLE.TEST", clientPrincipal: "reader@EXAMPLE.TEST",
    kdcEndpoints: [{ host: "first.example.test", port: 88 }, { host: "second.example.test", port: 1088 }],
  },
  nameNodes: [{ endpoint: { host: "nn.example.test", port: 8020 }, servicePrincipal: "hdfs/nn.example.test@EXAMPLE.TEST" }],
  minimumProtection: "integrityRequired",
  dataNodeAddressMode: "ip",
};
const keyedConnection: ConnectionProjection = {
  connectionId: "connection.fixture", connectionRevision: "revision.new", displayName: "Kerberos fixture", presentationOrder: 0,
  credentialBindingId: "hdfs-keytab.fixture", credentialSource: { kind: "vaultStatic" }, availability: "unsupported",
  access: { protocol: "hdfs", config: kerberos },
};
const keytabRequest: ConnectionMutationRequest = {
  expectedDocumentRevision: 7,
  mutation: { kind: "updateHdfsConnection", connectionId: keyedConnection.connectionId,
    expectedConnectionRevision: "revision.old", displayName: keyedConnection.displayName, config: kerberos },
};

async function withNativeInvoke(invoke: (command: string, args: unknown) => unknown, run: () => Promise<void>) {
  const previous = Object.getOwnPropertyDescriptor(globalThis, "window");
  Object.defineProperty(globalThis, "window", {
    configurable: true,
    value: { __TAURI_INTERNALS__: { invoke: async (command: string, args: unknown) => invoke(command, args) } },
  });
  try { await run(); } finally {
    if (previous) Object.defineProperty(globalThis, "window", previous);
    else Reflect.deleteProperty(globalThis, "window");
  }
}

describe("Vault commands and projection", () => {
  test("only accepts coherent non-secret protection status", () => {
    expect(decodeCredentialVault(uninitialized)).toEqual(uninitialized);
    expect(decodeCredentialVault(master)).toEqual(master);
    for (const invalid of [
      { ...master, password: "native-only sentinel" },
      { ...master, mode: null },
      { ...master, mode: "defaultKey", state: "locked" },
      { ...uninitialized, mode: "masterPassword" },
      { ...master, cleanupRequired: 0 },
      { ...master, keytabCleanupPending: 0 },
    ]) expect(() => decodeCredentialVault(invalid)).toThrow();
  });

  test("the native management call sends only the selected action", async () => {
    const calls: Array<{ command: string; args: unknown }> = [];
    await withNativeInvoke((command, args) => {
      calls.push({ command, args });
      return command === "get_credential_vault" ? master : { canceled: true, vault: master };
    }, async () => {
      expect(await readCredentialVault()).toEqual(master);
      expect(await manageCredentialVault("changePassword")).toEqual({ canceled: true, vault: master });
      expect(calls).toEqual([
        { command: "get_credential_vault", args: {} },
        { command: "manage_credential_vault", args: { action: "changePassword" } },
      ]);
    });
  });
});

describe("HDFS keytab handoff", () => {
  test("native save receives one original settings request and returns cancellation", async () => {
    const calls: Array<{ command: string; args: unknown }> = [];
    await withNativeInvoke((command, args) => {
      calls.push({ command, args });
      return { kind: "canceled" };
    }, async () => {
      expect(await saveHdfsKeytab(keytabRequest)).toEqual({ kind: "canceled" });
      expect(calls).toEqual([{ command: "save_hdfs_keytab", args: { request: keytabRequest } }]);
    });
  });

  test("decodes the original commit receipt and refuses another revision or principal", async () => {
    const saved = {
      kind: "saved", response: { changed: true, connectionId: keyedConnection.connectionId,
        registry: { documentRevision: 8, connections: [keyedConnection], mountedRoots: [] } },
    } satisfies HdfsKeytabSaveResponse;
    let receipt: unknown = saved;
    await withNativeInvoke(() => receipt, async () => {
      expect(await saveHdfsKeytab(keytabRequest)).toEqual(saved);
      receipt = { ...saved, response: { ...saved.response, registry: { ...saved.response.registry, documentRevision: 9 } } };
      await expect(saveHdfsKeytab(keytabRequest)).rejects.toThrow();
      receipt = { ...saved, response: { ...saved.response, registry: { ...saved.response.registry, connections: [{
        ...keyedConnection,
        access: { protocol: "hdfs", config: { ...kerberos, authentication: { ...kerberos.authentication, clientPrincipal: "other@EXAMPLE.TEST" } } },
      }] } } };
      await expect(saveHdfsKeytab(keytabRequest)).rejects.toThrow();
      receipt = { kind: "canceled", path: "/local/file" };
      await expect(saveHdfsKeytab(keytabRequest)).rejects.toThrow();
    });
  });

  test("a keytab save receipt echoes every NameNode in configuration order", async () => {
    const first = kerberos.nameNodes[0];
    const second = {
      endpoint: { host: "standby.example.test", port: 8021 },
      servicePrincipal: "hdfs/standby.example.test@EXAMPLE.TEST",
    };
    const config: HdfsConnectionSettingsV2 = { ...kerberos, nameNodes: [first, second] };
    const request: ConnectionMutationRequest = {
      expectedDocumentRevision: 7,
      mutation: { kind: "createHdfsConnection", displayName: keyedConnection.displayName, config },
    };
    let returnedNodes = config.nameNodes;
    const receipt = (): HdfsKeytabSaveResponse => ({
      kind: "saved",
      response: {
        changed: true, connectionId: keyedConnection.connectionId,
        registry: { documentRevision: 8, mountedRoots: [], connections: [{
          ...keyedConnection, access: { protocol: "hdfs", config: { ...config, nameNodes: returnedNodes } },
        }] },
      },
    });
    await withNativeInvoke(() => receipt(), async () => {
      expect(await saveHdfsKeytab(request)).toEqual(receipt());
      const wrongGroups: HdfsConnectionSettingsV2["nameNodes"][] = [
        [first], [second, first],
        [first, { ...second, endpoint: { ...second.endpoint, port: 8022 } }],
        [first, { ...second, servicePrincipal: "hdfs/other.example.test@EXAMPLE.TEST" }],
      ];
      for (const group of wrongGroups) {
        returnedNodes = group;
        await expect(saveHdfsKeytab(request)).rejects.toThrow("does not echo the committed keytab action");
      }
    });
  });

  test("reopens the explicit Kerberos identity with both KDCs in stored order", () => {
    const form = renderToStaticMarkup(<I18nProvider><HdfsConnectionForm connection={keyedConnection}
      documentRevision={8} disabled={false} busy={false} submit={() => {}} /></I18nProvider>);
    expect(form).toContain('value="reader@EXAMPLE.TEST"');
    expect(form).toContain('value="hdfs/nn.example.test@EXAMPLE.TEST"');
    expect(form.indexOf('value="first.example.test"')).toBeLessThan(form.indexOf('value="second.example.test"'));
    expect(form).toContain("Import keytab and save");
    expect(form).not.toContain('type="file"');
    expect(form).not.toContain("SIMPLE user name");
  });
});

function renderVault(vault: CredentialVaultProjection, native = true) {
  return renderToStaticMarkup(<I18nProvider><CredentialVaultControls vault={vault} native={native}
    busy={false} failure={null} notice={null} onManage={async () => {}} onRefresh={async () => {}} />
  </I18nProvider>);
}

describe("Credential protection controls", () => {
  test("offers setup and unlock through native actions", () => {
    const setup = renderVault(uninitialized);
    expect(setup).toContain("Set up protection…");
    expect(setup).toContain('aria-expanded="false"');
    expect(setup).not.toContain('type="password"');
    const locked = renderVault({ ...master, state: "locked" });
    expect(locked).toContain(">Locked<");
    expect(locked).toContain("Unlock…");
    expect(locked).not.toContain("Change master password…");
    expect(renderVault(uninitialized, false)).toMatch(/<button[^>]* disabled=""[^>]*>Set up protection…/);
  });

  test("keeps weak protection and unfinished cleanup visible", () => {
    const weak = renderVault({ ...master, mode: "defaultKey" });
    expect(weak).toContain("Default key · weak protection");
    expect(weak).toContain("Anyone with this database can decrypt its credentials");
    expect(weak).toContain("Enable master password…");
    expect(weak).not.toContain("Lock new credential use");
    const cleanup = renderVault({ ...master, cleanupRequired: true });
    expect(cleanup).toContain("Retry old-copy cleanup");
    expect(cleanup).not.toContain("Master password · protected");
  });

  test("shows pending keytab cleanup with the current protection mode", () => {
    const pending = { ...master, keytabCleanupPending: true };
    const unlocked = renderVault(pending);
    expect(unlocked).toContain("Master password · protected");
    expect(unlocked).toContain("A revoked credential still requires cleanup in the vault.");
    expect(unlocked).toContain("Retry credential cleanup");
    expect(unlocked).not.toContain("previous protection mode");
    const locked = renderVault({ ...pending, state: "locked" });
    expect(locked).toContain("A revoked credential still requires cleanup in the vault.");
    expect(locked).toContain("Unlock…");
    expect(locked).not.toContain("Retry credential cleanup");
  });
});
