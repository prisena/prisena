import { describe, expect, test } from "bun:test";
import { renderToStaticMarkup } from "react-dom/server";
import { inspectorApi, type CredentialVaultAction, type CredentialVaultProjection } from "../src/api";
import { decodeCredentialVault, decodeCredentialVaultOutcome } from "../src/api/decode";
import { manageBrowserCredentialVault } from "../src/api/browserFixtures";
import { CredentialVaultControls } from "../src/components/connections/CredentialVaultControls";
import { connectionsReducer, initialConnectionsState } from "../src/components/connections/connectionsState";
import { CREDENTIAL_VAULT_CHANGED_EVENT, connectCredentialVaultChanges } from "../src/credentialVaultEvents";
import type { ConnectionRegistryListen } from "../src/connectionRegistryEvents";
import { I18nProvider } from "../src/i18n";

const master: CredentialVaultProjection = { state: "unlocked", mode: "masterPassword", cleanupRequired: false };
function renderVault(vault: CredentialVaultProjection | null, failure: string | null = null) {
  return renderToStaticMarkup(<I18nProvider><CredentialVaultControls
    vault={vault} busy={false} failure={failure} notice={null}
    onManage={async () => {}} onRefresh={async () => {}}
  /></I18nProvider>);
}

describe("Credential vault projection", () => {
  test("accepts only the small non-secret state contract", () => {
    for (const projection of [
      master,
      { state: "uninitialized", mode: null, cleanupRequired: false },
      { state: "locked", mode: "masterPassword", cleanupRequired: false },
      { state: "unlocked", mode: "defaultKey", cleanupRequired: false },
      { state: "unavailable", mode: null, cleanupRequired: true },
    ] as const) expect(decodeCredentialVault(projection)).toEqual(projection);
    for (const invalid of [
      null, {}, { state: "locked", mode: "defaultKey", cleanupRequired: false },
      { state: "uninitialized", mode: "masterPassword", cleanupRequired: false },
      { state: "unlocked", mode: null, cleanupRequired: false },
      { state: "unlocked", mode: "masterPassword" },
      { ...master, cleanupRequired: 0 },
      { ...master, password: "must-never-cross-ipc" },
      { ...master, state: "typo" },
    ]) expect(() => decodeCredentialVault(invalid)).toThrow();
    expect(decodeCredentialVaultOutcome({ canceled: true, vault: master }))
      .toEqual({ canceled: true, vault: master });
    expect(() => decodeCredentialVaultOutcome({ canceled: "false", vault: master })).toThrow();
    expect(() => decodeCredentialVaultOutcome({ canceled: false, vault: master, secret: "bad" })).toThrow();
  });

  test("sends only a native action, without password or credential fields", async () => {
    const previous = Object.getOwnPropertyDescriptor(globalThis, "window");
    const calls: Array<{ command: string; args: unknown }> = [];
    Object.defineProperty(globalThis, "window", {
      configurable: true,
      value: { __TAURI_INTERNALS__: { invoke: async (command: string, args: unknown) => {
        calls.push({ command, args });
        return command === "get_credential_vault" ? master : { canceled: true, vault: master };
      } } },
    });
    try {
      expect(await inspectorApi.getCredentialVault()).toEqual(master);
      expect(await inspectorApi.manageCredentialVault("changePassword"))
        .toEqual({ canceled: true, vault: master });
      expect(calls).toEqual([
        { command: "get_credential_vault", args: {} },
        { command: "manage_credential_vault", args: { action: "changePassword" } },
      ]);
    } finally {
      if (previous) Object.defineProperty(globalThis, "window", previous);
      else Reflect.deleteProperty(globalThis, "window");
    }
  });

  test("invalidates each Window only for a valid native safe status", async () => {
    const emitter: { send?: (payload: unknown) => void } = {};
    const changes: boolean[] = [];
    let disconnected = 0;
    const listen: ConnectionRegistryListen = async (event, handler) => {
      expect(event).toBe(CREDENTIAL_VAULT_CHANGED_EVENT);
      emitter.send = (payload) => handler({ event, id: 1, payload });
      return () => { disconnected++; };
    };
    const disconnect = await connectCredentialVaultChanges((change) => { changes.push(change.invalidateChecks); }, listen);
    // The Host always states whether the change invalidates Checks.
    emitter.send?.(master);
    emitter.send?.({ ...master, invalidateChecks: false });
    emitter.send?.({ ...master, invalidateChecks: true });
    emitter.send?.({ ...master, invalidateChecks: "false" });
    emitter.send?.({ ...master, invalidateChecks: true, password: "rejected" });
    emitter.send?.({ state: "locked", invalidateChecks: true });
    emitter.send?.({ state: "locked", mode: "defaultKey", cleanupRequired: false, invalidateChecks: true });
    emitter.send?.(null);
    expect(changes).toEqual([false, true]);
    disconnect();
    expect(disconnected).toBe(1);
  });
});

describe("Credential protection presentation", () => {
  test("defaults to master-password setup and keeps secret inputs outside the WebView", () => {
    const markup = renderVault({ state: "uninitialized", mode: null, cleanupRequired: false });
    expect(markup).toContain("Set up protection…");
    expect(markup).toContain("Vault not set up");
    expect(markup).toContain('aria-label="Protection settings:');
    expect(markup).toContain('aria-expanded="false"');
    expect(markup).not.toContain("Browser Mock");
    expect(markup).not.toContain('type="password"');
    expect(markup).not.toContain("Reset credential vault");
    expect(markup.match(/<button /g)).toHaveLength(2);
  });

  test("warns anyone with the database can decrypt the public-key mode", () => {
    const markup = renderVault({ state: "unlocked", mode: "defaultKey", cleanupRequired: false });
    expect(markup).toContain("Default key · weak protection");
    expect(markup).toContain("Anyone with this database can decrypt its credentials using the public default key");
    expect(markup).toContain("Enable master password…");
    expect(markup).not.toContain("Lock new credential use");
    expect(markup).not.toContain("Master password · protected");
    expect(markup).toContain('aria-expanded="false"');
    expect(markup.match(/<button /g)).toHaveLength(2);
  });

  test("keeps lock status visible while collapsing infrequent protection controls", () => {
    const unlocked = renderVault(master);
    expect(unlocked).toContain("Master password · protected");
    expect(unlocked).toContain(">Unlocked</span>");
    expect(unlocked).not.toContain("Lock new credential use");
    expect(unlocked).not.toContain("Change master password…");
    expect(unlocked).not.toContain("Use public default key…");
    expect(unlocked.match(/<button /g)).toHaveLength(1);
    const locked = renderVault({ state: "locked", mode: "masterPassword", cleanupRequired: false });
    expect(locked).toContain(">Locked</span>");
    expect(locked).toContain("Unlock…");
    expect(locked).not.toContain("Reset credential vault…");
    expect(locked).not.toContain("Change master password…");
    expect(locked).not.toContain("Use public default key…");
    expect(locked.match(/<button /g)).toHaveLength(2);
  });

  test("never claims completed protection when cleanup or status is uncertain", () => {
    const cleanup = renderVault({ ...master, cleanupRequired: true });
    expect(cleanup).toContain("cleanup required");
    expect(cleanup).toContain("old credential copy");
    expect(cleanup).toContain("Retry old-copy cleanup");
    const lockedCleanup = renderVault({ state: "locked", mode: "masterPassword", cleanupRequired: true });
    expect(lockedCleanup).toContain("Unlock…");
    expect(lockedCleanup).not.toContain("Retry old-copy cleanup");
    expect(cleanup).not.toContain("Master password · protected");
    const unavailable = renderVault({ state: "unavailable", mode: "masterPassword", cleanupRequired: false }, "Vault retained");
    expect(unavailable).toContain("Protection status unavailable");
    expect(unavailable).not.toContain("Master password · protected");
    expect(unavailable).toContain('role="alert" tabindex="-1"');
  });

  test("credential changes clear old check presentation while keeping in-flight discovery", () => {
    const discovery = { kind: "loading", taskId: "task.1", connectionId: "c.1", connectionRevision: "r.1", buckets: [] } as const;
    const current = { ...initialConnectionsState, notice: "Local configuration and credential construction succeeded", checks: { "c.1": { revision: "r.1", availability: "ready" as const } }, discovery: { ...discovery, buckets: [] } };
    const next = connectionsReducer(current, { type: "credentials/changed" });
    expect(next.checks).toEqual({});
    expect(next.notice).toBeNull();
    expect(next.discovery).toBe(current.discovery);
  });

  test("a late automatic unlock event preserves the Check that requested it", () => {
    const checked = connectionsReducer(initialConnectionsState, {
      type: "check/recorded", connectionId: "c.1", record: { revision: "r.1", availability: "missing" },
    });
    const completed = connectionsReducer(checked, {
      type: "notice/shown", message: "No saved credential is available. Edit Access to enter credentials again.",
    });
    const afterUnlock = connectionsReducer(completed, { type: "credentials/changed", invalidateChecks: false });
    expect(afterUnlock).toBe(completed);
    expect(afterUnlock.checks["c.1"].availability).toBe("missing");
    expect(afterUnlock.notice).toContain("No saved credential");
    const afterManagedLock = connectionsReducer(afterUnlock, { type: "credentials/changed", invalidateChecks: true });
    expect(afterManagedLock.checks).toEqual({});
    expect(afterManagedLock.notice).toBeNull();
  });

  test("browser state simulation exercises both modes and refuses securityless locking", () => {
    expect(manageBrowserCredentialVault("reset").vault).toEqual(master);
    const actions: CredentialVaultAction[] = ["changePassword", "lock", "unlock", "useDefaultKey"];
    for (const action of actions) expect(manageBrowserCredentialVault(action).canceled).toBe(false);
    expect(() => manageBrowserCredentialVault("lock")).toThrow("Only a master-password");
    expect(manageBrowserCredentialVault("enableMasterPassword").vault).toEqual(master);
    expect(manageBrowserCredentialVault("retryCleanup").vault.cleanupRequired).toBe(false);
    manageBrowserCredentialVault("reset");
  });
});
