/**
 * WP11b independent review (frontend, wire, UX and documentation):
 * reproductions of the findings that live in the WebView. Each test states
 * what a correct presentation must do and fails on the reviewed commit
 * (8c3875cc). The native facts behind them are measured by the
 * `review_*` Rust tests in `ftps_source/tests.rs` and
 * `ftps_settings_migration_tests.rs`.
 */
import { describe, expect, test } from "bun:test";
import { act } from "react";
import { I18nProvider } from "../src/i18n";
import { en } from "../src/i18n/en";
import { inspectorApi } from "../src/api";
import { cloneBrowserConnectionRegistry, replaceBrowserConnectionRegistry } from "../src/api/browserFixtures";
import { useConnectionsRegistry } from "../src/components/connections/useConnectionsRegistry";
import { validFtpsDisplayName } from "../src/components/connections/FtpsConnectionForm";
import { ftpsRootCheckPresentation } from "../src/components/connections/ftpsTrust";
import { ftpsFact, pausedFact } from "../src/components/explorer/storageBrowserRows";
import { mountReactDom } from "./reactDomFixture";

const sleep = (milliseconds: number) => new Promise((resolve) => setTimeout(resolve, milliseconds));

function reasonText(fact: ReturnType<typeof pausedFact>): string {
  const reason = fact.params?.reason;
  if (reason?.kind !== "message") throw new Error("missing reason");
  return en[reason.key];
}

describe("WP11b review: FTPS words must match what native can mean", () => {
  test("review_ftps_unknown_cause_is_not_always_a_550 (F3)", () => {
    // Native pauses an FTPS Root with UnknownCause when the registry lost its
    // Mount (host.rs registry listener -> registry_unavailable), with no FTP
    // reply involved: the Explorer must not assert that the server answered 550.
    const fact = ftpsFact(pausedFact("unknownCause", "budgetedPermissionRecheck", undefined, "budgetedWhileActivated"));
    expect(reasonText(fact)).not.toMatch(/answered 550/);
  });

  test("review_check_path_credential_refusal_names_the_missing_password_remedy (F9)", () => {
    // Check Path unlocks the vault itself (ensure_connection_credentials)
    // before it runs; credentialUnavailable then mostly means a missing or
    // undecodable password (portable import, vault reset), fixed by Edit Access.
    const presentation = ftpsRootCheckPresentation({
      kind: "refused",
      issue: { code: "credentialUnavailable", recovery: "awaitCredentialAvailability", message: "CredentialUnavailable" },
    });
    expect(en[presentation.message]).toMatch(/Edit Access|enter the password/i);
  });

  test("review_check_path_limit_refusal_does_not_assert_the_attempt_budget_alone (F4, inference)", () => {
    // `limit` also covers scheduler reservation and capacity refusals and the
    // Driver's byte/protocol-input limits; BrowserIssue carries no axis.
    const presentation = ftpsRootCheckPresentation({
      kind: "refused",
      issue: { code: "limit", recovery: "awaitCapacityOrScopeChange", message: "Limit" },
    });
    expect(en[presentation.message]).not.toMatch(/has used its 4 connection attempts/);
  });

  test("review_first_contact_copy_does_not_say_only_the_client_hello_was_sent (F5)", () => {
    // rustls 0.23.43 (TLS 1.3) sends a compatibility ChangeCipherSpec right
    // after the ServerHello, before the certificate is checked, then an alert.
    for (const key of [
      "connections.ftp.trust.firstContactDetail",
      "connections.ftp.sentBeforeTrustExplicit",
      "connections.ftp.sentBeforeTrustImplicit",
    ] as const) {
      expect(en[key]).not.toMatch(/(sent|sends) only (AUTH TLS and )?the TLS ClientHello/);
    }
  });
});

describe("WP11b review: the form must refuse what native refuses before the sheet", () => {
  test("review_ftps_form_refuses_a_name_native_refuses (F11)", () => {
    // application_settings.rs is_valid_bounded_text: value.trim() == value.
    expect(validFtpsDisplayName("Exports ")).toBe(false);
    expect(validFtpsDisplayName(" Exports")).toBe(false);
  });
});

describe("WP11b review: no raw wire code on the FTPS mutation path", () => {
  test("review_ftps_create_with_a_stale_settings_document_reads_as_words (F10)", async () => {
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
    } finally {
      inspectorApi.applyConnectionMutation = original;
      replaceBrowserConnectionRegistry(base);
      await dom.dispose();
    }
  });
});
