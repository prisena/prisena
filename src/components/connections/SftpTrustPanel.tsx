import { useEffect, useState } from "react";
import { changeSftpTrust, checkSftpConnection, checkSftpRoot, connectSftpTrustChanges, readSftpTrust } from "../../api/connections";
import { errorMessage } from "../../shared/errors";
import type { SftpPathCheck, SftpPathCheckStatus, SftpTrustView } from "../../generated/wire/types";
import { useI18n, type MessageKey } from "../../i18n";

const trustIssue: Record<string, MessageKey> = {
  sftpHostKeyObservationChanged: "connections.sftp.error.observationStale",
  sftpHostKeyNotConfirmable: "connections.sftp.error.notConfirmable",
  sftpHostKeySheetUnavailable: "connections.sftp.error.sheetUnavailable",
  connectionCommitIndeterminate: "connections.connectionCommitIndeterminate",
  connectionOwnerUnavailable: "connections.connectionOwnerUnavailable",
};

export function SftpConnectionCheckControl({ connectionId, connectionRevision, revision, disabled }: {
  connectionId: string;
  connectionRevision: string;
  revision: number;
  disabled: boolean;
}) {
  const { t } = useI18n();
  const [busy, setBusy] = useState(false);
  const [notice, setNotice] = useState<MessageKey>();
  const [failed, setFailed] = useState(false);
  async function check() {
    if (busy || disabled) return;
    setBusy(true);
    setNotice(undefined);
    setFailed(false);
    try {
      const result = await checkSftpConnection(connectionId, revision, connectionRevision);
      setNotice(result.credentialReadable ? "connections.sftp.checkLocalOnly" : "connections.sftp.check.refusedCredential");
    } catch (error) {
      setFailed(true);
      setNotice(trustIssue[errorMessage(error)] ?? "connections.sftp.error.checkUnavailable");
    } finally {
      setBusy(false);
    }
  }
  return <div className="connections-sidebar__section">
    <button type="button" disabled={disabled || busy} aria-busy={busy} onClick={() => void check()}>
      {t("connections.check")}
    </button>
    {notice && <p className={failed ? "connections-sidebar__notice is-error" : "connections-sidebar__notice"}
      role={failed ? "alert" : "status"}>{t(notice)}</p>}
  </div>;
}

export function SftpTrustPanel({ connectionId, host, port, revision, disabled }: {
  connectionId: string;
  host: string;
  port: number;
  revision: number;
  disabled: boolean;
}) {
  const { t } = useI18n();
  const [view, setView] = useState<SftpTrustView>();
  const [busy, setBusy] = useState(false);
  const [failure, setFailure] = useState<MessageKey>();
  const [notice, setNotice] = useState<MessageKey>();
  useEffect(() => {
    let live = true;
    let sequence = 0;
    let disconnect: (() => void) | undefined;
    async function refresh() {
      const requested = ++sequence;
      try {
        const next = await readSftpTrust(connectionId, host, port);
        if (live && requested === sequence) {
          setView(next);
          setFailure(undefined);
        }
      } catch (error) {
        if (live && requested === sequence) {
          setFailure(trustIssue[errorMessage(error)] ?? "connections.sftp.error.checkUnavailable");
        }
      }
    }
    void connectSftpTrustChanges(() => void refresh()).then((cleanup) => {
      if (!live) cleanup();
      else {
        disconnect = cleanup;
        void refresh();
      }
    }, () => void refresh());
    return () => { live = false; disconnect?.(); };
  }, [connectionId, host, port, revision]);

  const pending = view?.pending;
  async function apply(action: "confirm" | "dismiss") {
    if (!pending || disabled || busy) return;
    setBusy(true);
    setFailure(undefined);
    setNotice(undefined);
    try {
      const reply = await changeSftpTrust(action, {
        connectionId, observationId: pending.observationId, expectedDocumentRevision: revision,
      });
      setNotice(reply.kind === "canceled" ? "connections.sftp.trust.canceledNotice"
        : action === "confirm" ? "connections.sftp.trust.confirmedNotice" : "connections.sftp.trust.clearedNotice");
    } catch (error) {
      setFailure(trustIssue[errorMessage(error)] ?? "connections.connectionMutationFailed");
    } finally {
      setBusy(false);
    }
  }

  if (!view && !failure) return null;
  const status = pending?.kind === "changed" ? "connections.sftp.trust.changed"
    : pending?.kind === "certificateRefused" ? "connections.sftp.trust.certificateRefused"
    : pending ? "connections.sftp.trust.firstContact"
    : view?.trusted ? "connections.sftp.trust.trusted" : "connections.sftp.trust.untrusted";
  return <section className="connections-sidebar__section" aria-busy={busy}>
    <h4>{t("connections.sftp.trust.title")}</h4>
    <p role="status">{t(status)}</p>
    {view?.trusted && <dl className="connections-sidebar__definition">
      <div><dt>{t("connections.sftp.trust.trustedKey")}</dt><dd className="connections-sidebar__long-value">
        <code>{view.trusted.algorithm} {view.trusted.fingerprint}</code>
      </dd></div>
    </dl>}
    {pending && <>
      <dl className="connections-sidebar__definition">
        <div><dt>{t("connections.sftp.trust.presentedKey")}</dt><dd className="connections-sidebar__long-value">
          <code>{pending.algorithm} {pending.fingerprint}</code>
        </dd></div>
      </dl>
      <div className="connections-sidebar__actions">
        {pending.kind !== "certificateRefused" && <button type="button" className="is-primary"
          disabled={disabled || busy} onClick={() => void apply("confirm")}>
          {t(pending.kind === "changed" ? "connections.sftp.trust.compareAndReplace" : "connections.sftp.trust.verifyAndTrust")}
        </button>}
        <button type="button" disabled={disabled || busy} onClick={() => void apply("dismiss")}>
          {t("connections.sftp.trust.dismiss")}
        </button>
      </div>
    </>}
    {failure && <p className="connections-sidebar__notice is-error" role="alert">{t(failure)}</p>}
    {notice && <p className="connections-sidebar__notice" role="status">{t(notice)}</p>}
  </section>;
}

const pathStatus: Record<SftpPathCheckStatus, MessageKey> = {
  directory: "connections.sftp.check.directory",
  notDirectory: "connections.sftp.check.otherKind",
  indeterminate: "connections.sftp.check.indeterminate",
  trustChanged: "connections.sftp.check.refusedTrust",
  credentialUnavailable: "connections.sftp.check.refusedCredential",
  permissionDenied: "connections.sftp.check.permissionDenied",
  unauthorized: "connections.sftp.check.refusedLogin",
  deadline: "connections.sftp.check.refusedTimeout",
  endpointUnavailable: "connections.sftp.check.refusedEndpoint",
  throttled: "connections.sftp.check.refusedBudget",
};

export function SftpPathCheckControl({ mountId, path, connectionRevision, revision, disabled }: {
  mountId: string;
  path: string;
  connectionRevision: string;
  revision: number;
  disabled: boolean;
}) {
  const { t } = useI18n();
  const [busy, setBusy] = useState(false);
  const [result, setResult] = useState<SftpPathCheck>();
  const [failure, setFailure] = useState<MessageKey>();
  async function check() {
    if (busy || disabled) return;
    setBusy(true);
    setFailure(undefined);
    setResult(undefined);
    try {
      setResult(await checkSftpRoot({ mountId, expectedDocumentRevision: revision }, connectionRevision, path));
    } catch (error) {
      setFailure(errorMessage(error) === "staleSettingsDocumentRevision"
        ? "connections.staleSettingsDocument" : "connections.sftp.error.checkUnavailable");
    } finally {
      setBusy(false);
    }
  }

  return <div>
    <button type="button" disabled={disabled || busy} aria-busy={busy} onClick={() => void check()}>
      {t("connections.checkRoot")}
    </button>
    {result && <p className="connections-sidebar__notice" role="status">{t(pathStatus[result.status])}</p>}
    {failure && <p className="connections-sidebar__notice is-error" role="alert">{t(failure)}</p>}
  </div>;
}
