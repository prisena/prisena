import { expect, spyOn, test } from "bun:test";
import { act } from "react";
import { inspectorApi } from "../src/api";
import { CommandCenter } from "../src/components/workbench/CommandCenter";
import { WorkbenchProjectionProvider } from "../src/components/workbench/WorkbenchProjectionContext";
import { windowCapabilities } from "../src/components/workbench/workbenchWindowRole";
import { FormatFrontendProvider, createFixedFormatCapabilityStore } from "../src/formats/frontend";
import { I18nProvider } from "../src/i18n";
import type { ConnectionRegistrySnapshot } from "../src/generated/wire/types";
import { completeFormatFrontends } from "./workspaceFixtures";
import { noopWorkspaceActions } from "./sessionFixtures";
import { mountReactDom } from "./reactDomFixture";
import { settle } from "./workspace-browser-port";

const registry: ConnectionRegistrySnapshot = {
  documentRevision: 1, connectionDeletionTombstoneCount: 0, credentialCleanupTombstoneCount: 0,
  connections: [{
    connectionId: "sftp", connectionRevision: "revision.sftp", displayName: "Archive SFTP", presentationOrder: 1,
    credentialBindingId: "binding.sftp", credentialSource: { kind: "vaultStatic" }, availability: "unchecked",
    access: { protocol: "sftp", config: { schemaVersion: 1, host: "sftp.example.test", port: 22, username: "browse", authentication: "openSshPrivateKey" } },
  }, {
    connectionId: "ftps", connectionRevision: "revision.ftps", displayName: "Partner FTPS", presentationOrder: 2,
    credentialBindingId: "binding.ftps", credentialSource: { kind: "vaultStatic" }, availability: "unchecked",
    access: { protocol: "ftps", config: { schemaVersion: 1, host: "ftp.example.test", port: 21, username: "partner", mode: "explicit" } },
  }],
  mountedRoots: [
    { mountId: "exports", connectionId: "sftp", displayName: "Exports", root: { protocol: "sftp", config: { absolutePath: "/srv/exports" } } },
    { mountId: "outbox", connectionId: "ftps", displayName: "Outbox", root: { protocol: "ftps", config: { absolutePath: "/pub/outbox" } } },
  ],
};

test("Open from Connection lists SFTP and FTPS mounted paths and opens the selected Root", async () => {
  const read = spyOn(inspectorApi, "getConnectionRegistry").mockResolvedValue({ status: "ready", registry });
  const opened: string[] = [];
  let dom: Awaited<ReturnType<typeof mountReactDom>> | undefined;
  try {
    dom = await mountReactDom(<I18nProvider><FormatFrontendProvider store={createFixedFormatCapabilityStore(completeFormatFrontends)}>
      <WorkbenchProjectionProvider panes={[{ id: "pane-1", tabs: [], activeTabId: null, activeSession: null, activeGeneration: null }]}
        activePaneId="pane-1" rootSelectionInFlight={false} runningSessionIds={[]} scrollMemory={{ read: () => 0, write() {} }}
        actions={noopWorkspaceActions({ openMountedRoot: async (id) => { opened.push(id); } })}>
        <CommandCenter capabilities={windowCapabilities("workspace")} workspaceRoot={null} layout={{ kind: "pane", paneId: "pane-1" }}
          explorerVisible connectionPickerRequest={1} onToggleExplorer={() => {}} />
      </WorkbenchProjectionProvider>
    </FormatFrontendProvider></I18nProvider>);
    await act(settle);
    const options = [...document.querySelectorAll<HTMLElement>('[role="option"]')];
    expect(options.map((option) => option.textContent).join("\n")).toContain("sftp.example.test:22/srv/exports");
    expect(options.map((option) => option.textContent).join("\n")).toContain("ftp.example.test:21/pub/outbox");
    const sftp = options.find((option) => option.textContent?.includes("Archive SFTP"))!;
    await dom.click(sftp);
    await act(async () => { await new Promise((resolve) => setTimeout(resolve, 0)); });
    expect(opened).toEqual(["exports"]);
  } finally {
    await dom?.dispose();
    read.mockRestore();
  }
});
