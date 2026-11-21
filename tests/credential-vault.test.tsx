import { describe, expect, test } from "bun:test";
import { renderToStaticMarkup } from "react-dom/server";
import { decodeCredentialVault, manageCredentialVault, readCredentialVault } from "../src/api/credentialVault";
import { CredentialVaultControls } from "../src/components/connections/CredentialVaultControls";
import type { CredentialVaultProjection } from "../src/generated/wire/types";
import { I18nProvider } from "../src/i18n";

const master: CredentialVaultProjection = { state: "unlocked", mode: "masterPassword", cleanupRequired: false, keytabCleanupPending: false };
const uninitialized: CredentialVaultProjection = { state: "uninitialized", mode: null, cleanupRequired: false, keytabCleanupPending: false };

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
      expect(await readCredentialVault()).toEqual(master);
      expect(await manageCredentialVault("changePassword")).toEqual({ canceled: true, vault: master });
      expect(calls).toEqual([
        { command: "get_credential_vault", args: {} },
        { command: "manage_credential_vault", args: { action: "changePassword" } },
      ]);
    } finally {
      if (previous) Object.defineProperty(globalThis, "window", previous);
      else Reflect.deleteProperty(globalThis, "window");
    }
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
