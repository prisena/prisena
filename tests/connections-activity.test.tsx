import { describe, expect, test } from "bun:test";
import { renderToStaticMarkup } from "react-dom/server";
import { ActivityBar } from "../src/components/workbench/ActivityBar";
import { WorkbenchDockHost } from "../src/components/workbench/WorkbenchDockHost";
import {
  ConnectionAccessForm,
  CredentialSourceGuidance,
  MountRootForm,
  RegistrySettings,
  RegistryUnavailable,
} from "../src/components/connections/ConnectionsSidebar";
import {
  applyConnectionMutationAndRefresh,
  connectionMutationFailureKey,
} from "../src/components/connections/connectionMutations";
import { I18nProvider } from "../src/i18n";
import {
  createWorkbenchLayout,
  projectWorkbenchLayout,
} from "../src/workbenchLayout";

describe("Connections Activity", () => {
  test("makes portable credential sources actionable without WebView secrets", () => {
    const form = renderToStaticMarkup(
      <I18nProvider>
        <ConnectionAccessForm
          mode="create"
          busy={false}
          onCancel={() => {}}
          onSubmit={() => {}}
        />
      </I18nProvider>,
    );
    const environmentIndex = form.indexOf('value="environmentOnly"');
    const profileIndex = form.indexOf('value="sharedStaticProfile"');
    const keychainIndex = form.indexOf('value="keychainStatic"');

    expect(environmentIndex).toBeGreaterThan(-1);
    expect(environmentIndex).toBeLessThan(profileIndex);
    expect(profileIndex).toBeLessThan(keychainIndex);
    expect(form).toContain('value="environmentOnly" selected=""');
    expect(form).toContain("AWS_ACCESS_KEY_ID");
    expect(form).toContain("AWS_SECRET_ACCESS_KEY");
    expect(form).toContain("AWS_SESSION_TOKEN");
    expect(form).not.toContain('type="password"');
    expect(form).not.toContain('name="secret');

    const profile = renderToStaticMarkup(
      <I18nProvider>
        <CredentialSourceGuidance sourceKind="sharedStaticProfile" />
      </I18nProvider>,
    );
    expect(profile).toContain("~/.aws/credentials");
    expect(profile).toContain("~/.aws/config");
    expect(profile).toContain("exact profile name");
    expect(profile).toContain("path override variables are ignored");

    const keychain = renderToStaticMarkup(
      <I18nProvider>
        <CredentialSourceGuidance sourceKind="keychainStatic" />
      </I18nProvider>,
    );
    expect(keychain).toContain("signed macOS build");
  });

  test("retains a native Keychain failure while refreshing the registry", async () => {
    const refreshed = {
      status: "ready" as const,
      registry: {
        documentRevision: 10,
        connections: [],
        mountedRoots: [],
        connectionDeletionTombstoneCount: 0,
        credentialCleanupTombstoneCount: 0,
      },
    };
    const result = await applyConnectionMutationAndRefresh({
      kind: "createConnection",
      expectedDocumentRevision: 10,
      displayName: "Private",
      presentationOrder: 0,
      endpoint: { kind: "awsRegional", region: "us-east-1" },
      addressing: "pathStyle",
      transport: "httpsSystemTrust",
      credentialSource: { kind: "keychainStatic" },
    }, {
      async applyConnectionMutation() {
        throw "keychainSigningRequired";
      },
      async getConnectionRegistry() {
        return refreshed;
      },
    });

    expect(result).toEqual({
      kind: "failed",
      message: "keychainSigningRequired",
      runtime: refreshed,
    });
    // A completed mutation carries an outcome instead of a message, so the
    // failure branch has to be proved before its message can be read.
    if (result.kind !== "failed") throw new Error("failed mutation");
    expect(connectionMutationFailureKey(result.message))
      .toBe("connections.keychainSigningRequired");
  });

  test("keeps AWS region resolution inline and separate from durable region bindings", () => {
    const connection = {
      connectionId: "connection.aws",
      displayName: "AWS",
      presentationOrder: 0,
      connectionRevision: "revision.aws.1",
      endpoint: { kind: "awsRegional" as const, region: "us-east-1" },
      addressing: "pathStyle" as const,
      transport: "httpsSystemTrust" as const,
      credentialBindingId: "binding.aws.1",
      credentialSource: { kind: "anonymous" as const },
      availability: "ready" as const,
    };
    const markup = renderToStaticMarkup(
      <I18nProvider>
        <MountRootForm
          connection={connection}
          discovery={{ kind: "idle" }}
          busy={false}
          onCancel={() => {}}
          onDiscover={() => {}}
          onSubmit={() => {}}
        />
      </I18nProvider>,
    );

    expect(markup).toContain("Resolve AWS region");
    expect(markup).toContain("does not prove bucket access");
    expect(markup).toContain('<option value="connectionDefault"');
    expect(markup).toContain('<option value="fixed"');
    expect(markup).not.toContain('<option value="resolveAws"');
    expect(markup).not.toContain('role="dialog"');
    expect(markup).not.toContain('aria-modal="true"');
  });

  test("offers an explicit inline recovery action only for a recoverable registry", () => {
    const markup = renderToStaticMarkup(
      <I18nProvider>
        <RegistryUnavailable
          runtime={{ status: "recoveryRequired", documentRevision: 7 }}
          busy={false}
          onRecover={async () => {}}
          onRetry={async () => {}}
        />
      </I18nProvider>,
    );

    expect(markup).toContain("Settings revision 7 requires explicit recovery");
    expect(markup).toContain(">Recover settings<");
    expect(markup).not.toContain('role="dialog"');
    expect(markup).not.toContain('aria-modal="true"');
  });

  test("keeps portable exchange and destructive reset in an inline route", () => {
    const markup = renderToStaticMarkup(
      <I18nProvider>
        <RegistrySettings
          busy={false}
          onBack={() => {}}
          onExport={() => {}}
          onImport={() => {}}
          onReset={() => {}}
        />
      </I18nProvider>,
    );

    expect(markup).toContain("Portable settings");
    expect(markup).toContain("Export…");
    expect(markup).toContain("Import…");
    expect(markup).toContain("Reset all…");
    expect(markup).toContain("explicitly rebound");
    expect(markup).not.toContain('role="dialog"');
    expect(markup).not.toContain('aria-modal="true"');
  });

  test("is a roving Activity Bar peer instead of an Editor tab", () => {
    const markup = renderToStaticMarkup(
      <I18nProvider>
        <ActivityBar
          activeActivity="connections"
          explorerVisible
          primarySidebarVisible
          onSelectActivity={() => {}}
          onToggleExplorer={() => {}}
          onTogglePrimarySidebar={() => {}}
          onOpenSettings={() => {}}
        />
      </I18nProvider>,
    );

    expect(markup).toContain('role="tablist"');
    expect(markup).toContain('aria-orientation="vertical"');
    expect(markup).toContain('aria-label="Explorer"');
    expect(markup).toContain('aria-label="Connections"');
    expect(markup).toContain(
      'id="activity-connections" type="button" role="tab" aria-selected="true"',
    );
    expect(markup).toContain(
      'id="activity-explorer" type="button" role="tab" aria-selected="false"',
    );
    expect(markup).not.toContain('role="dialog"');
    expect(markup).not.toContain('aria-modal="true"');
  });

  test("offers Settings below the rail without making it an Activity", () => {
    const markup = renderToStaticMarkup(
      <I18nProvider>
        <ActivityBar
          activeActivity="explorer"
          explorerVisible
          primarySidebarVisible
          onSelectActivity={() => {}}
          onToggleExplorer={() => {}}
          onTogglePrimarySidebar={() => {}}
          onOpenSettings={() => {}}
        />
      </I18nProvider>,
    );

    expect(markup).toContain('id="activity-settings"');
    expect(markup).toContain('aria-label="Open Settings"');
    // Settings is application-wide, so it must not join the view tablist or
    // claim a selected state alongside Explorer and Connections.
    expect(markup).toContain('class="activity-bar__global"');
    expect(markup.match(/role="tab"/g) ?? []).toHaveLength(3);
    expect(markup).not.toContain(
      'id="activity-settings" type="button" role="tab"',
    );
  });

  test("replaces only the effective Primary Sidebar projection", () => {
    const state = createWorkbenchLayout();
    const projected = projectWorkbenchLayout(
      state,
      { width: 1440, height: 920 },
      ["workspaceExplorer"],
    );
    if (!projected.ok) throw new Error("expected projection to succeed");

    const markup = renderToStaticMarkup(
      <I18nProvider>
        <WorkbenchDockHost
          state={state}
          projection={projected.projection}
          activity={<div>Activity rail</div>}
          primaryActivity={{
            active: true,
            label: "Connections",
            content: <div>Connections activity content</div>,
          }}
          editor={<div>Existing active target</div>}
          renderView={(view) => <div>{view}-content</div>}
          onTransition={() => {}}
        />
      </I18nProvider>,
    );

    expect(markup).toContain("Connections activity content");
    expect(markup).toContain("Existing active target");
    expect(markup).not.toContain("workspaceExplorer-content");
    expect(markup).not.toContain('role="dialog"');
    expect(markup).not.toContain('aria-modal="true"');
  });
});
