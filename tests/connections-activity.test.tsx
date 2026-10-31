import { describe, expect, test } from "bun:test";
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
  sftpCheckFailureKey,
} from "../src/components/connections/connectionMutations";
import { connectionCheckNoticeKey } from "../src/components/connections/connectionCheckNotice";
import { messages as en } from "../src/i18n";
import type { ConnectionProjection } from "../src/api";
import {
  createWorkbenchLayout,
  projectWorkbenchLayout,
} from "../src/workbenchLayout";
import { englishMarkup as render } from "./markupQueries";

function renderActivityBar(activeActivity: "explorer" | "connections") {
  return render(
    <ActivityBar
      activeActivity={activeActivity}
      explorerVisible
      primarySidebarVisible
      onSelectActivity={() => {}}
      onToggleExplorer={() => {}}
      onTogglePrimarySidebar={() => {}}
      onOpenSettings={() => {}}
    />,
  );
}

describe("Connections Activity", () => {
  test("HDFS keytab import failures explain fixed safe recovery requirements", () => {
    const failures = [
      ["hdfsKeytabUnreadable", "connections.hdfsKeytabUnreadable", "available and readable"],
      ["hdfsKeytabUnsupportedFile", "connections.hdfsKeytabUnsupportedFile", "2 to 46,080 bytes"],
      ["hdfsKeytabChanged", "connections.hdfsKeytabChanged", "choose it again"],
      ["hdfsKeytabInvalid", "connections.hdfsKeytabInvalid", "configured client principal"],
    ] as const;
    for (const [code, expectedKey, recovery] of failures) {
      const key = connectionMutationFailureKey(code);
      expect(key).toBe(expectedKey);
      if (!key) throw new Error("Missing HDFS keytab failure copy");
      expect(en[key]).toContain(recovery);
      expect(en[key]).toContain("No Connection was saved");
      expect(en[key]).not.toContain("native credential fields are invalid");
    }
    expect(connectionMutationFailureKey("vaultCredentialInvalid")).toBe("connections.vaultCredentialInvalid");
    expect(connectionMutationFailureKey("hdfsKeytabUnreadable: /private/secret.keytab")).toBeNull();
  });

  test("a missing credential after vault reset never publishes Check success", () => {
    const message = en[connectionCheckNoticeKey("missing")];
    expect(message).toContain("No saved credential");
    expect(message).toContain("Edit Access");
    expect(message).toContain("Remote access was not tested");
    expect(message).not.toContain("succeeded");
  });

  test("only ready local Checks report successful construction", () => {
    expect(en[connectionCheckNoticeKey("ready")]).toContain("construction succeeded");
    expect(en[connectionCheckNoticeKey("ready")]).toContain("No remote authentication was claimed");
    for (const availability of ["unchecked", "missing", "locked", "expired", "unavailable", "misconfigured", "revoked"] as const) {
      const message = en[connectionCheckNoticeKey(availability)];
      expect(message).not.toContain("succeeded");
      expect(message).toContain("Remote access was not tested");
    }
  });

  test("a ready SFTP Check says it stayed on this Mac and claims no signer or transport (WP10b review F3)", () => {
    // The SFTP Check only decodes the vault envelope and a key header
    // (localConstructionOnly); it connects to no server.
    const message = en[connectionCheckNoticeKey("ready", "sftp")];
    expect(message).not.toMatch(/signer|transport construction/);
    expect(message).toContain("Checked on this Mac only");
    expect(message).toContain("did not connect to the server");
    expect(message).toContain("Check Path");
    // S3 keeps its own construction notice; every other availability is shared.
    expect(connectionCheckNoticeKey("ready", "s3")).toBe("connections.checkLocalOnly");
    expect(connectionCheckNoticeKey("locked", "sftp")).toBe("connections.checkLocked");
  });

  test("every code an SFTP Check Path returns reads as words, never as the code (WP10b review F11)", () => {
    // vaultCanceled: the explicit check's own unlock sheet was canceled.
    for (const code of ["vaultCanceled", "staleConnectionRevision", "unknownMountedRoot", "invalidRequest", "unknownConnection"]) {
      const key = connectionMutationFailureKey(code);
      expect({ code, key }).not.toEqual({ code, key: null });
      const shown = en[sftpCheckFailureKey(code)];
      expect(shown).not.toContain(code);
      expect(shown.length).toBeGreaterThan(20);
    }
    expect(sftpCheckFailureKey("vaultCanceled")).toBe("connections.sftp.check.unlockCanceled");
    // Anything else falls back to a generic failure.
    expect(sftpCheckFailureKey("someFutureNativeCode")).toBe("connections.sftp.error.checkUnavailable");
    expect(en[sftpCheckFailureKey("someFutureNativeCode")]).not.toContain("someFutureNativeCode");
  });

  test("defaults to the local vault and keeps all secret input native", () => {
    const form = render(
      <ConnectionAccessForm documentRevision={0} mode="create" busy={false} onCancel={() => {}} onSubmit={() => {}} />,
    );
    expect(form).toContain('value="vaultStatic" selected=""');
    expect(form).toContain('value="anonymous"');
    expect(form).toContain("native secure sheet");
    expect(form).not.toContain("environmentOnly");
    expect(form).not.toContain("sharedStaticProfile");
    expect(form).not.toContain("keychainStatic");
    expect(form).not.toContain('type="password"');
    expect(form).not.toContain('name="secret');
    const guidance = render(<CredentialSourceGuidance sourceKind="vaultStatic" />);
    expect(guidance).toContain("Secret fields never enter this WebView");
    expect(guidance).not.toContain("signed macOS build");
  });

  test("retains a native vault failure while refreshing the registry", async () => {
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
      credentialSource: { kind: "vaultStatic" },
    }, {
      async applyConnectionMutation() {
        throw "vaultLocked";
      },
      async getConnectionRegistry() {
        return refreshed;
      },
    });

    expect(result).toEqual({
      kind: "failed",
      message: "vaultLocked",
      runtime: refreshed,
    });
    // A completed mutation carries an outcome instead of a message, so the
    // failure branch has to be proved before its message can be read.
    if (result.kind !== "failed") throw new Error("failed mutation");
    expect(connectionMutationFailureKey(result.message))
      .toBe("connections.vaultLocked");
  });

  test("keeps AWS region resolution inline and separate from durable region bindings", () => {
    const connection = {
      connectionId: "connection.aws",
      displayName: "AWS",
      presentationOrder: 0,
      connectionRevision: "revision.aws.1",
      access: { protocol: "s3" as const, config: {
        endpoint: { kind: "awsRegional" as const, region: "us-east-1" },
        addressing: "pathStyle" as const, transport: "httpsSystemTrust" as const,
      } },
      credentialBindingId: "binding.aws.1",
      credentialSource: { kind: "anonymous" as const },
      availability: "ready" as const,
    };
    const markup = render(
      <MountRootForm
        documentRevision={0}
        connection={connection}
        discovery={{ kind: "idle" }}
        busy={false}
        onCancel={() => {}}
        onDiscover={() => {}}
        onSubmit={() => {}}
      />,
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
    const markup = render(
      <RegistryUnavailable
        runtime={{ status: "recoveryRequired", documentRevision: 7 }}
        busy={false}
        onRecover={async () => {}}
        onRetry={async () => {}}
      />,
    );

    expect(markup).toContain("Settings revision 7 requires explicit recovery");
    expect(markup).toContain(">Recover settings<");
    expect(markup).not.toContain('role="dialog"');
    expect(markup).not.toContain('aria-modal="true"');
  });

  test("keeps portable exchange and destructive reset in an inline route", () => {
    const markup = render(
      <RegistrySettings
        busy={false}
        onBack={() => {}}
        onExport={() => {}}
        onImport={() => {}}
        onReset={() => {}}
      />,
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
    const markup = renderActivityBar("connections");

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
    const markup = renderActivityBar("explorer");

    expect(markup).toContain('id="activity-settings"');
    expect(markup).toContain('aria-label="Open Settings"');
    // Settings is application-wide, so it must not join the view tablist or
    // claim a selected state alongside Explorer and Connections.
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

    const markup = render(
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
      />,
    );

    expect(markup).toContain("Connections activity content");
    expect(markup).toContain("Existing active target");
    expect(markup).not.toContain("workspaceExplorer-content");
    expect(markup).not.toContain('role="dialog"');
    expect(markup).not.toContain('aria-modal="true"');
  });
});

const savedHdfsConnection: ConnectionProjection = {
  connectionId: "connection.hdfs.saved", connectionRevision: "revision.hdfs.1",
  displayName: "HDFS", presentationOrder: 0, credentialBindingId: "binding.hdfs.saved",
  credentialSource: { kind: "vaultStatic" }, availability: "unchecked",
  access: { protocol: "hdfs", config: {
    schemaVersion: 1, realm: "EXAMPLE.COM", clientPrincipal: "viewer@EXAMPLE.COM",
    kdcEndpoints: [{ host: "kdc.example", port: 88 }],
    nameNode: { endpoint: { host: "nn.example", port: 8020 }, servicePrincipal: "nn/nn.example@EXAMPLE.COM" },
    dataNodeMappings: [{ advertisedEndpoint: { host: "dn.example", port: 9866 },
      connectEndpoint: { host: "dn.example", port: 9868 }, servicePrincipal: "dn/dn.example@EXAMPLE.COM" }],
    protection: "aes256Sha2GssapiPrivacyV1",
  } },
};

test("saved HDFS access uses native keytab and literal path forms", () => {
  const access = render(<ConnectionAccessForm documentRevision={0} mode="edit" connection={savedHdfsConnection}
    busy={false} onCancel={() => {}} onSubmit={() => { throw new Error("unexpected S3 submission"); }} />);
  const mount = render(<MountRootForm documentRevision={0} connection={savedHdfsConnection} discovery={{ kind: "idle" }}
    busy={false} onCancel={() => {}} onDiscover={() => { throw new Error("unexpected S3 discovery"); }}
    onSubmit={() => { throw new Error("unexpected S3 mount"); }} />);
  for (const markup of [access, mount]) {
    expect(markup).toContain("not available in this build");
    expect(markup).toContain("<form");
    expect(markup).not.toContain("AWS Regional");
    expect(markup).not.toContain("native secure sheet");
    expect(markup).not.toContain("Discover buckets");
  }
});
