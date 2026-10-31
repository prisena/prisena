/**
 * The Connections sidebar's tasks (`useConnectionsRegistry`): a task the user
 * navigated away from still releases the sidebar when it settles, and only
 * the busy state it set itself (WP10b review F1). Leaving a Connection's
 * detail while a check ran used to leave every action disabled for good.
 *
 * Browser Mock only: the mock's delayed replies stand in for native ones.
 */
import { describe, expect, test } from "bun:test";
import { act } from "react";
import { I18nProvider } from "../src/i18n";
import type { ConnectionProjection, MountedRootProjection } from "../src/api";
import { cloneBrowserConnectionRegistry, replaceBrowserConnectionRegistry } from "../src/api/browserFixtures";
import { useConnectionsRegistry } from "../src/components/connections/useConnectionsRegistry";
import { mountReactDom } from "./reactDomFixture";

type Registry = ReturnType<typeof useConnectionsRegistry>;

const S3_ID = "connection.mock";
const S3_MOUNT = "mount.mock.warehouse";
const SFTP_ID = "connection.tasks.sftp";
const SFTP_MOUNT = "mount.tasks.sftp";
const FTPS_ID = "connection.tasks.ftps";
const FTPS_MOUNT = "mount.tasks.ftps";
const sleep = (milliseconds: number) => new Promise((resolve) => setTimeout(resolve, milliseconds));

const sftpConnection: ConnectionProjection = {
  connectionId: SFTP_ID,
  connectionRevision: "revision.tasks.sftp.1",
  displayName: "Tasks SFTP",
  presentationOrder: 9,
  access: { protocol: "sftp", config: {
    schemaVersion: 1, host: "sftp.example.test", port: 22, username: "browse", authentication: "openSshPrivateKey",
  } },
  credentialBindingId: "binding.tasks.sftp.1",
  credentialSource: { kind: "vaultStatic" },
  availability: "unchecked",
  hostKeyTrust: {
    host: "sftp.example.test", port: 22, algorithm: "ssh-ed25519",
    fingerprint: `SHA256:${"A".repeat(43)}`, trustEpoch: 1, confirmedAtUnixMs: 1_789_000_000_000,
  },
};

const sftpMount: MountedRootProjection = {
  mountId: SFTP_MOUNT,
  connectionId: SFTP_ID,
  displayName: "Exports",
  root: { protocol: "sftp", config: { absolutePath: "/srv/exports" } },
};

const ftpsConnection: ConnectionProjection = {
  connectionId: FTPS_ID,
  connectionRevision: "revision.tasks.ftps.1",
  displayName: "Tasks FTPS",
  presentationOrder: 10,
  access: { protocol: "ftps", config: {
    schemaVersion: 1, host: "ftp.example.test", port: 21, mode: "explicit", username: "partner",
  } },
  credentialBindingId: "binding.tasks.ftps.1",
  credentialSource: { kind: "vaultStatic" },
  availability: "unchecked",
  certificateTrust: {
    host: "ftp.example.test", port: 21, fingerprint: Array.from({ length: 32 }, () => "AA").join(":"),
    facts: { subjectAlternativeNames: [], unshownAlternativeNames: 0 }, trustEpoch: 1, confirmedAtUnixMs: 1_789_000_000_000,
  },
};

const ftpsMount: MountedRootProjection = {
  mountId: FTPS_MOUNT,
  connectionId: FTPS_ID,
  displayName: "Outbox",
  root: { protocol: "ftps", config: { absolutePath: "/pub/outbox" } },
};

/** The hook over the Browser Mock registry plus one trusted SFTP Connection. */
async function withRegistry(run: (view: () => Registry) => Promise<void>) {
  const base = cloneBrowserConnectionRegistry();
  replaceBrowserConnectionRegistry({
    ...base,
    connections: [...base.connections, sftpConnection, ftpsConnection],
    mountedRoots: [...base.mountedRoots, sftpMount, ftpsMount],
  });
  let latest: Registry | null = null;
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
    await run(view);
  } finally {
    replaceBrowserConnectionRegistry(base);
    await dom.dispose();
  }
}

function subjects(view: () => Registry, connectionId: string, mountId: string) {
  const registry = view().registry!;
  const connection = registry.connections.find((item) => item.connectionId === connectionId);
  const mount = registry.mountedRoots.find((item) => item.mountId === mountId);
  if (!connection || !mount) throw new Error("fixture missing");
  return { connection, mount };
}

/** Starts a task from a Connection's detail, leaves with Back, and lets it settle. */
async function abandon(view: () => Registry, connectionId: string, operation: string, start: () => Promise<void>) {
  await act(async () => { view().actions.go({ kind: "detail", connectionId }); });
  let pending: Promise<void> = Promise.resolve();
  await act(async () => { pending = start(); });
  expect(view().state.busy).toBe(operation);
  // Back stays enabled while a task runs.
  await act(async () => { view().actions.go({ kind: "list" }); });
  await act(async () => { await pending; await sleep(20); });
}

describe("a task the user navigated away from", () => {
  test("an abandoned SFTP Check Path releases the sidebar", async () => {
    await withRegistry(async (view) => {
      const { connection, mount } = subjects(view, SFTP_ID, SFTP_MOUNT);
      await abandon(view, SFTP_ID, `root-check:${SFTP_MOUNT}`,
        () => view().actions.checkSftpMountedRoot(mount, connection));
      expect(view().state.busy).toBeNull();
      // Its result belonged to the detail that was left.
      expect(view().state.sftpRootChecks[SFTP_MOUNT]).toBeUndefined();
    });
  });

  test("an abandoned FTPS Check Path releases the sidebar (WP11b)", async () => {
    await withRegistry(async (view) => {
      const { connection, mount } = subjects(view, FTPS_ID, FTPS_MOUNT);
      await abandon(view, FTPS_ID, `root-check:${FTPS_MOUNT}`,
        () => view().actions.checkFtpsMountedRoot(mount, connection));
      expect(view().state.busy).toBeNull();
      expect(view().state.ftpsRootChecks[FTPS_MOUNT]).toBeUndefined();
    });
  });

  test("a current FTPS Check Path records its result for its Mount (WP11b)", async () => {
    await withRegistry(async (view) => {
      const { connection, mount } = subjects(view, FTPS_ID, FTPS_MOUNT);
      await act(async () => { view().actions.go({ kind: "detail", connectionId: FTPS_ID }); });
      await act(async () => { await view().actions.checkFtpsMountedRoot(mount, connection); await sleep(20); });
      expect(view().state.busy).toBeNull();
      expect(view().state.ftpsRootChecks[FTPS_MOUNT]).toEqual({
        connectionRevision: "revision.tasks.ftps.1", trustEpoch: 1, absolutePath: "/pub/outbox",
        outcome: { kind: "directory", completeness: "serverReported", entries: 12, omittedNames: 0, serverTruncated: false },
      });
      expect(view().state.sftpRootChecks[FTPS_MOUNT]).toBeUndefined();
    });
  });

  test("an abandoned Check Connection releases the sidebar", async () => {
    await withRegistry(async (view) => {
      const { connection } = subjects(view, S3_ID, S3_MOUNT);
      await abandon(view, S3_ID, `check:${S3_ID}`, () => view().actions.checkConnection(connection));
      expect(view().state.busy).toBeNull();
      expect(view().state.checks[S3_ID]).toBeUndefined();
    });
  });

  test("an abandoned Revoke previous releases the sidebar", async () => {
    await withRegistry(async (view) => {
      const { connection } = subjects(view, S3_ID, S3_MOUNT);
      await abandon(view, S3_ID, `revoke:${S3_ID}`, () => view().actions.revokePrevious(connection));
      expect(view().state.busy).toBeNull();
      expect(view().state.notice).toBeNull();
    });
  });

  test("an abandoned S3 Check Path releases the sidebar", async () => {
    await withRegistry(async (view) => {
      const { connection, mount } = subjects(view, S3_ID, S3_MOUNT);
      await abandon(view, S3_ID, `root-check:${S3_MOUNT}`, () => view().actions.checkMountedRoot(mount, connection));
      expect(view().state.busy).toBeNull();
      expect(view().state.rootChecks[S3_MOUNT]).toBeUndefined();
    });
  });

  test("an abandoned task never releases a newer task's busy, even one with the same operation", async () => {
    await withRegistry(async (view) => {
      const { connection, mount } = subjects(view, SFTP_ID, SFTP_MOUNT);
      await act(async () => { view().actions.go({ kind: "detail", connectionId: SFTP_ID }); });
      let first: Promise<void> = Promise.resolve();
      let second: Promise<void> = Promise.resolve();
      await act(async () => { first = view().actions.checkSftpMountedRoot(mount, connection); });
      await act(async () => {
        view().actions.go({ kind: "list" });
        view().actions.go({ kind: "detail", connectionId: SFTP_ID });
        // Half the mock's reply delay: the first settles well before the second.
        await sleep(100);
      });
      await act(async () => { second = view().actions.checkSftpMountedRoot(mount, connection); });
      // The abandoned first check settles while the second still runs.
      await act(async () => { await first; });
      expect(view().state.busy).toBe(`root-check:${SFTP_MOUNT}`);
      await act(async () => { await second; await sleep(20); });
      expect(view().state.busy).toBeNull();
      expect(view().state.sftpRootChecks[SFTP_MOUNT]?.outcome.kind).toBe("directory");
    });
  });
});
