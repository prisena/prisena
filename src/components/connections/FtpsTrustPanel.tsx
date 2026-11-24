import { useEffect, useState } from "react";
import { changeFtpsTrust, checkFtpsConnection, checkFtpsRoot, connectFtpsTrustChanges, readFtpsTrust } from "../../api/connections";
import type { FtpsCertificateFactsV1, FtpsModeV1, FtpsPathCheck, FtpsPathCheckStatus, FtpsTrustView } from "../../generated/wire/types";
import { useI18n, type MessageKey } from "../../i18n";
import { errorMessage } from "../../shared/errors";

const trustIssue: Record<string, MessageKey> = {
  ftpsCertificateObservationChanged: "connections.ftp.error.observationStale",
  ftpsCertificateSheetUnavailable: "connections.ftp.error.sheetUnavailable",
  connectionCommitIndeterminate: "connections.connectionCommitIndeterminate",
  connectionOwnerUnavailable: "connections.connectionOwnerUnavailable",
  staleSettingsDocumentRevision: "connections.staleSettingsDocument",
};

export function FtpsConnectionCheckControl({ connectionId, connectionRevision, revision, disabled }: {
  connectionId: string;
  connectionRevision: string;
  revision: number;
  disabled: boolean;
}) {
  const { t } = useI18n();
  const [busy, setBusy] = useState(false);
  const [notice, setNotice] = useState<MessageKey>();
  const [failure, setFailure] = useState<MessageKey>();

  async function check() {
    if (busy || disabled) return;
    setBusy(true);
    setNotice(undefined);
    setFailure(undefined);
    try {
      const result = await checkFtpsConnection(connectionId, revision, connectionRevision);
      setNotice(result.credentialReadable ? "connections.ftp.checkLocalOnly" : "connections.ftp.check.refused.passwordUnavailable");
    } catch (error) {
      setFailure(trustIssue[errorMessage(error)] ?? "connections.ftp.error.checkUnavailable");
    } finally {
      setBusy(false);
    }
  }

  return <div className="connections-sidebar__section">
    <button type="button" disabled={disabled || busy} aria-busy={busy} onClick={() => void check()}>
      {t("connections.check")}
    </button>
    {notice && <p className="connections-sidebar__notice" role="status">{t(notice)}</p>}
    {failure && <p className="connections-sidebar__notice is-error" role="alert">{t(failure)}</p>}
  </div>;
}

export function FtpsTrustPanel({ connectionId, host, port, mode, revision, disabled }: {
  connectionId: string;
  host: string;
  port: number;
  mode: FtpsModeV1;
  revision: number;
  disabled: boolean;
}) {
  const { t } = useI18n();
  const [view, setView] = useState<FtpsTrustView>();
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
        const current = await readFtpsTrust(connectionId, host, port, mode);
        if (live && requested === sequence) {
          setView(current);
          setFailure(undefined);
        }
      } catch (error) {
        if (live && requested === sequence) {
          setFailure(trustIssue[errorMessage(error)] ?? "connections.ftp.error.checkUnavailable");
        }
      }
    }
    void connectFtpsTrustChanges(() => void refresh()).then((cleanup) => {
      if (!live) cleanup();
      else {
        disconnect = cleanup;
        void refresh();
      }
    }, () => void refresh());
    return () => { live = false; disconnect?.(); };
  }, [connectionId, host, port, mode, revision]);

  const pending = view?.pending;
  const trusted = view?.trusted;
  const status = pending?.kind === "changed" ? "connections.ftp.trust.changed"
    : pending ? "connections.ftp.trust.firstContact"
    : trusted ? "connections.ftp.trust.trusted" : "connections.ftp.trust.untrusted";

  async function apply(action: "confirm" | "dismiss") {
    if (!pending || disabled || busy) return;
    setBusy(true);
    setFailure(undefined);
    setNotice(undefined);
    try {
      const reply = await changeFtpsTrust(action, {
        connectionId, observationId: pending.observationId, expectedDocumentRevision: revision,
      });
      if (reply.kind === "canceled") setNotice("connections.ftp.trust.canceledNotice");
      else if (action === "dismiss") setNotice("connections.ftp.trust.clearedNotice");
    } catch (error) {
      setFailure(trustIssue[errorMessage(error)] ?? "connections.ftp.error.trustActionFailed");
    } finally {
      setBusy(false);
    }
  }

  if (!view && !failure) return null;
  return <section className="connections-sidebar__section" aria-busy={busy}>
    <h4>{t("connections.ftp.trust.title")}</h4>
    <p role="status">{t(status)}</p>
    {trusted && <CertificateFacts facts={trusted.facts} fingerprint={trusted.fingerprint}
      title="connections.ftp.trust.trustedCertificate" />}
    {pending && <>
      <CertificateFacts facts={pending.facts} fingerprint={pending.fingerprint}
        title="connections.ftp.trust.presentedCertificate" />
      <div className="connections-sidebar__actions">
        <button type="button" className="is-primary" disabled={disabled || busy} onClick={() => void apply("confirm")}>
          {t(pending.kind === "changed" ? "connections.ftp.trust.compareAndReplace" : "connections.ftp.trust.verifyAndTrust")}
        </button>
        <button type="button" disabled={disabled || busy} onClick={() => void apply("dismiss")}>
          {t("connections.ftp.trust.dismiss")}
        </button>
      </div>
    </>}
    {failure && <p className="connections-sidebar__notice is-error" role="alert">{t(failure)}</p>}
    {notice && <p className="connections-sidebar__notice" role="status">{t(notice)}</p>}
  </section>;
}

function CertificateFacts({ title, facts, fingerprint }: {
  title: MessageKey;
  facts: FtpsCertificateFactsV1;
  fingerprint: string;
}) {
  const { t, formats } = useI18n();
  const unreadable = t("connections.ftp.trust.notReadable");
  return <details className="connections-sidebar__section" open>
    <summary>{t(title)}</summary>
    <dl className="connections-sidebar__definition">
      <div><dt>{t("connections.ftp.trust.sha256")}</dt><dd className="connections-sidebar__long-value"><code>{fingerprint}</code></dd></div>
      <div><dt>{t("connections.ftp.trust.subject")}</dt><dd className="connections-sidebar__long-value">{facts.subject ?? unreadable}</dd></div>
      <div><dt>{t("connections.ftp.trust.issuer")}</dt><dd className="connections-sidebar__long-value">{facts.issuer ?? unreadable}</dd></div>
      <div><dt>{t("connections.ftp.trust.alternativeNames")}</dt><dd className="connections-sidebar__long-value">
        {facts.subjectAlternativeNames.length > 0 ? facts.subjectAlternativeNames.join(", ") : t("connections.ftp.trust.noAlternativeNames")}
        {facts.unshownAlternativeNames > 0 && <> {t("connections.ftp.trust.unshownAlternativeNames", { count: formats.number(facts.unshownAlternativeNames) })}</>}
      </dd></div>
      <div><dt>{t("connections.ftp.trust.validity")}</dt><dd>
        {facts.notBefore && <div>{t("connections.ftp.trust.validFrom", { time: facts.notBefore })}</div>}
        {facts.notAfter && <div>{t("connections.ftp.trust.validUntil", { time: facts.notAfter })}</div>}
        {!facts.notBefore && !facts.notAfter && unreadable}
      </dd></div>
    </dl>
  </details>;
}

const pathStatus: Record<FtpsPathCheckStatus, MessageKey> = {
  directory: "connections.ftp.check.directory",
  knownTruncated: "connections.ftp.check.directory",
  firstBatchOnly: "connections.ftp.check.directory",
  file: "connections.ftp.check.notDirectory.file",
  symlink: "connections.ftp.check.notDirectory.symlink",
  notDirectory: "connections.ftp.check.notDirectory.other",
  indeterminate: "connections.ftp.check.indeterminate",
  interrupted: "connections.ftp.check.interrupted",
  machineListingUnavailable: "connections.ftp.check.machineListingUnavailable",
  tlsRefused: "connections.ftp.check.tlsRefused",
  dataProtectionRefused: "connections.ftp.check.dataProtectionRefused",
  dataCertificateMismatch: "connections.ftp.check.dataCertificateMismatch",
  certificateKeyNotProven: "connections.ftp.check.refused.certificateKeyNotProven",
  certificateUnusable: "connections.ftp.check.refused.certificateUnusable",
  certificateAwaitingReview: "connections.ftp.check.refused.certificateAwaitingReview",
  certificateObservationCapacity: "connections.ftp.check.refused.observationCapacity",
  capacity: "connections.ftp.check.refused.capacity",
  trustChanged: "connections.ftp.check.refused.certificateObserved",
  credentialUnavailable: "connections.ftp.check.refused.passwordUnavailable",
  vaultLocked: "connections.ftp.check.refused.vaultLocked",
  unlockCanceled: "connections.ftp.check.unlockCanceled",
  permissionDenied: "connections.ftp.check.permissionDenied",
  unauthorized: "connections.ftp.check.refused.signInRefused",
  deadline: "connections.ftp.check.refused.timedOut",
  endpointUnavailable: "connections.ftp.check.refused.endpointUnavailable",
  throttled: "connections.ftp.check.refused.attemptBudget",
  protocolLimit: "connections.ftp.check.refused.protocolLimit",
  connectionChanged: "connections.ftp.check.refused.connectionChanged",
  unavailable: "connections.ftp.check.refused.other",
};

export function FtpsPathCheckControl({ mountId, path, connectionRevision, revision, disabled }: {
  mountId: string;
  path: string;
  connectionRevision: string;
  revision: number;
  disabled: boolean;
}) {
  const { t, formats } = useI18n();
  const [busy, setBusy] = useState(false);
  const [result, setResult] = useState<FtpsPathCheck>();
  const [failure, setFailure] = useState<MessageKey>();

  async function check() {
    if (busy || disabled) return;
    setBusy(true);
    setFailure(undefined);
    setResult(undefined);
    try {
      setResult(await checkFtpsRoot({ mountId, expectedDocumentRevision: revision }, connectionRevision, path));
    } catch (error) {
      setFailure(trustIssue[errorMessage(error)] ?? "connections.ftp.error.checkUnavailable");
    } finally {
      setBusy(false);
    }
  }

  const listing = result?.listing;
  const coverage = result?.status === "directory" ? "connections.ftp.check.serverReported"
    : result?.status === "knownTruncated" ? "connections.ftp.check.knownTruncated"
    : result?.status === "firstBatchOnly" ? "connections.ftp.check.firstBatchOnly" : undefined;
  return <div>
    <button type="button" disabled={disabled || busy} aria-busy={busy} onClick={() => void check()}>
      {t("connections.checkRoot")}
    </button>
    {result && <div className="connections-sidebar__notice" role="status">
      <p>{t(pathStatus[result.status])}</p>
      {coverage && listing && <p>{t(coverage, { count: formats.number(listing.observedEntries) })}</p>}
      {listing?.reportedTruncation && <p>{t("connections.ftp.check.truncatedByServer")}</p>}
      {!!listing?.omittedEntries && <p>{t("connections.ftp.check.namesOmitted", { count: formats.number(listing.omittedEntries) })}</p>}
    </div>}
    {failure && <p className="connections-sidebar__notice is-error" role="alert">{t(failure)}</p>}
  </div>;
}
