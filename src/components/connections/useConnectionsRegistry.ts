import { useCallback, useEffect, useReducer, useRef, useState } from "react";
import { applyConnectionMutation, connectConnectionRegistryChanges, readConnectionRegistry, recoverConnectionRegistry, saveFtpsCredential, saveHdfsKeytab, saveS3Credential, saveSftpCredential, transferConnectionSettings } from "../../api/connections";
import { isTauri } from "../../api/realm";
import type { ConnectionMutation, PortableSettingsTransferResponse } from "../../generated/wire/types";
import type { MessageKey } from "../../i18n";
import { errorMessage } from "../../shared/errors";
import { connectionsReducer, initialConnectionsState, type ConnectionsRoute } from "./connectionsState";
import { credentialVaultFailure } from "../../shared/credentialVaultFailure";

export function useConnectionsRegistry(visible: boolean) {
  const [state, dispatch] = useReducer(connectionsReducer, initialConnectionsState);
  const [transferResult, setTransferResult] = useState<PortableSettingsTransferResponse | null>(null);
  const [announcedRevision, setAnnouncedRevision] = useState(-1);
  const refreshSequence = useRef(0);
  const latestRevision = useRef(-1);
  const writing = useRef(false);

  const refresh = useCallback(async () => {
    const request = ++refreshSequence.current;
    try {
      const runtime = await readConnectionRegistry();
      if (request !== refreshSequence.current) return;
      if (runtime.kind === "ready") {
        if (runtime.registry.documentRevision < latestRevision.current) return;
        latestRevision.current = runtime.registry.documentRevision;
      }
      dispatch({ type: "registry/loaded", runtime });
    } catch {
      if (request === refreshSequence.current) {
        dispatch({ type: "registry/loaded", runtime: { kind: "unavailable" } });
      }
    }
  }, []);

  useEffect(() => {
    let active = true;
    let unlisten: (() => void) | undefined;
    void connectConnectionRegistryChanges((revision) => {
      if (!active || revision <= latestRevision.current) return;
      latestRevision.current = revision;
      setAnnouncedRevision(revision);
      if (visible) void refresh();
    }).then((dispose) => {
      if (active) {
        unlisten = dispose;
        if (visible) void refresh();
      } else dispose();
    }).catch(() => { if (active && visible) void refresh(); });
    return () => {
      active = false;
      ++refreshSequence.current;
      unlisten?.();
    };
  }, [visible, refresh]);

  function go(route: ConnectionsRoute): void {
    if (!writing.current) {
      setTransferResult(null);
      dispatch({ type: "route/go", route });
    }
  }

  async function submit(expectedDocumentRevision: number, mutation: ConnectionMutation): Promise<void> {
    if (!isTauri() || writing.current) return;
    writing.current = true;
    dispatch({ type: "operation/started" });
    try {
      const request = { expectedDocumentRevision, mutation };
      const keytab = (mutation.kind === "createHdfsConnection" || mutation.kind === "updateHdfsConnection")
        && mutation.config.authentication.kind === "kerberos";
      const s3 = (mutation.kind === "createS3Connection" || mutation.kind === "updateS3Connection")
        && mutation.credential === "vaultStatic";
      const sftp = mutation.kind === "createSftpConnection" || mutation.kind === "updateSftpConnection";
      const ftps = mutation.kind === "createFtpsConnection" || mutation.kind === "updateFtpsConnection";
      const saved = keytab ? await saveHdfsKeytab(request) : s3 ? await saveS3Credential(request)
        : sftp ? await saveSftpCredential(request) : ftps ? await saveFtpsCredential(request) : null;
      if (saved?.kind === "canceled") {
        dispatch({ type: "operation/settled", failure: null, notice: keytab
          ? "connections.hdfsKeytabCanceled" : "connections.nativeHandoffCanceled" });
        return;
      }
      const result = saved === null ? await applyConnectionMutation(request) : saved.response;
      if (result.registry.documentRevision >= latestRevision.current) {
        latestRevision.current = result.registry.documentRevision;
      }
      const route: ConnectionsRoute = mutation.kind === "deleteConnection"
        ? { kind: "list" }
        : { kind: "detail", connectionId: result.connectionId };
      dispatch({ type: "operation/finished", registry: result.registry, route });
    } catch (error) {
      dispatch({ type: "operation/settled", failure: mutationFailure(errorMessage(error)) });
      void refresh();
    } finally {
      writing.current = false;
    }
  }

  async function recover(expectedDocumentRevision: number): Promise<void> {
    if (!isTauri() || writing.current) return;
    writing.current = true;
    dispatch({ type: "operation/started" });
    try {
      await recoverConnectionRegistry(expectedDocumentRevision);
      dispatch({ type: "operation/settled", failure: null });
    } catch (error) {
      dispatch({ type: "operation/settled", failure: mutationFailure(errorMessage(error)) });
    } finally {
      writing.current = false;
      void refresh();
    }
  }

  async function transferSettings(transfer: "export" | "import", expectedDocumentRevision: number): Promise<void> {
    if (!isTauri() || writing.current) return;
    writing.current = true;
    setTransferResult(null);
    dispatch({ type: "operation/started" });
    try {
      const result = await transferConnectionSettings(transfer, expectedDocumentRevision);
      setTransferResult(result);
      dispatch({ type: "operation/settled", failure: null });
    } catch (error) {
      dispatch({ type: "operation/settled", failure: mutationFailure(errorMessage(error)) });
    } finally {
      writing.current = false;
      if (transfer === "import") void refresh();
    }
  }

  const registry = state.runtime?.kind === "ready" ? state.runtime.registry : null;
  const latestDocumentRevision = Math.max(announcedRevision, registry?.documentRevision ?? -1);
  return { state, registry, latestDocumentRevision, go, refresh, submit, recover, transferSettings, transferResult };
}

function mutationFailure(code: string): MessageKey {
  if (code.startsWith("invalid args")) return "connections.connectionSettingsInvalid";
  switch (code) {
    case "staleSettingsDocumentRevision": return "connections.staleSettingsDocument";
    case "staleConnectionRevision": return "connections.staleConnectionRevision";
    case "unknownMountedRoot": return "connections.unknownMountedRoot";
    case "unsupportedConnectionProtocol": return "connections.unsupportedProtocol";
    case "settingsIdentityFailed": return "connections.settingsIdentityFailed";
    case "localSettingsUnavailable": return "connections.localSettingsUnavailable";
    case "invalidConnectionSettings": return "connections.connectionSettingsInvalid";
    case "connectionCommitIndeterminate": return "connections.connectionCommitIndeterminate";
    case "settingsRecoveryFailed": return "connections.settingsRecoveryFailed";
    case "settingsRecoveryNotRequired": return "connections.settingsRecoveryNotRequired";
    case "settingsRecoveryPrimaryChanged": return "connections.settingsRecoveryPrimaryChanged";
    case "settingsRecoveryCommitIndeterminate": return "connections.settingsRecoveryCommitIndeterminate";
    case "connectionOwnerUnavailable": return "connections.connectionOwnerUnavailable";
    case "s3CredentialInvalid": return "connections.s3CredentialInvalid";
    case "ftpsPasswordUnrepresentable": return "connections.ftp.error.passwordUnrepresentable";
    case "ftpsCredentialInvalid": return "connections.connectionSettingsInvalid";
    case "ftpsCredentialSheetUnavailable": return "connections.connectionMutationFailed";
    case "sftpCredentialInvalid": return "connections.connectionSettingsInvalid";
    case "sftpCredentialSheetUnavailable": return "connections.sftp.error.sheetUnavailable";
    case "sftpKeyUnreadable": return "connections.sftp.error.keyUnreadable";
    case "sftpKeyUnsupported": return "connections.sftp.error.keyUnsupported";
    case "sftpKeyChanged": return "connections.sftp.error.keyChanged";
    case "sftpPassphraseRequired": return "connections.sftp.error.passphraseRequired";
    case "sftpPassphraseIncorrect": return "connections.sftp.error.passphraseIncorrect";
    case "hdfsKeytabPickerUnavailable": return "connections.hdfsKeytabPickerUnavailable";
    case "hdfsKeytabUnreadable": return "connections.hdfsKeytabUnreadable";
    case "hdfsKeytabUnsupportedFile": return "connections.hdfsKeytabUnsupportedFile";
    case "hdfsKeytabChanged": return "connections.hdfsKeytabChanged";
    case "hdfsKeytabInvalid": return "connections.hdfsKeytabInvalid";
    case "portableSettingsHdfsV2": return "connections.portableSettingsHdfsV2";
    case "portableSettingsInvalid": return "connections.portableSettingsInvalid";
    case "portableSettingsTooLarge": return "connections.portableSettingsTooLarge";
    case "portableSettingsNotRegularFile": return "connections.portableSettingsNotRegularFile";
    case "portableSettingsPathInvalid": return "connections.portableSettingsPathInvalid";
    case "portableSettingsPickerFailed": return "connections.portableSettingsPickerFailed";
    case "portableSettingsReadFailed": return "connections.portableSettingsReadFailed";
    case "portableSettingsWriteFailed": return "connections.portableSettingsWriteFailed";
    default: return credentialVaultFailure(code) ?? "connections.connectionMutationFailed";
  }
}
