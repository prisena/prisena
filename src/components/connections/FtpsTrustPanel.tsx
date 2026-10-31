import type {
  ConnectionProjection,
  FtpsCertificateFactsV1,
  FtpsCertificateObservationProjection,
  FtpsCertificateTrustV1,
} from "../../generated/wire/types";
import { useI18n } from "../../i18n";
import {
  FTPS_TRUST_DETAILS,
  FTPS_TRUST_MESSAGES,
  ftpsEndpointLabel,
  ftpsModeKey,
  ftpsSentBeforeTrustKey,
  ftpsTrustState,
  type FtpsTrustState,
} from "./ftpsTrust";

/**
 * The FTPS certificate trust panel (WP11b; owner D7): the native facts and
 * state, never an editable certificate. Confirming opens the native sheet,
 * which shows the same facts natively and is where the certificate is
 * trusted; this panel passes only the opaque observation reference. A
 * changed certificate shows the trusted and the presented ones side by
 * side. Fingerprints and certificate fields are evidence the server chose:
 * shown verbatim, never translated or interpreted. Validity dates are shown
 * but not checked: Prisena trusts the exact certificate, so a renewal is a
 * change.
 */
export function FtpsTrustPanel({ connection, busy, onConfirm, onDismiss }: {
  connection: ConnectionProjection;
  busy: boolean;
  onConfirm(): void;
  onDismiss(): void;
}) {
  const { t } = useI18n();
  const state = ftpsTrustState(connection);
  if (!state || connection.access.protocol !== "ftps") return null;
  const { host, port, mode } = connection.access.config;
  const tone = state.kind === "changed" ? " is-error" : state.kind === "firstContact" ? " is-warning" : "";
  const headingId = `ftps-trust-${connection.connectionId}`;
  return (
    <section className="connections-sidebar__trust" aria-labelledby={headingId} data-ftps-trust={state.kind}>
      <div className="connections-sidebar__section-heading is-compact">
        <div>
          <strong id={headingId}>{t("connections.ftp.trust.title")}</strong>
          <span>{t(FTPS_TRUST_MESSAGES[state.kind])}</span>
        </div>
      </div>
      <div className={`connections-sidebar__notice${tone}`} role={tone ? "status" : undefined}>
        <span>{t(FTPS_TRUST_DETAILS[state.kind])}</span>
        {(state.kind === "firstContact" || state.kind === "changed") && (
          <span data-ftps-sent-before-trust={mode}>{t(ftpsSentBeforeTrustKey(mode))}</span>
        )}
      </div>
      <dl className="connections-sidebar__definition">
        <div><dt>{t("connections.ftp.trust.server")}</dt><dd className="connections-sidebar__long-value">{ftpsEndpointLabel(host, port)}</dd></div>
        <div><dt>{t("connections.ftp.mode")}</dt><dd>{t(ftpsModeKey(mode))}</dd></div>
        <TrustFacts state={state} />
      </dl>
      {state.kind !== "untrusted" && (
        <p className="connections-sidebar__empty-copy">{t("connections.ftp.trust.validityNotChecked")}</p>
      )}
      {(state.kind === "firstContact" || state.kind === "changed") && (
        <div className="connections-sidebar__actions">
          <button type="button" className="is-primary" disabled={busy} onClick={onConfirm}>
            {t(state.kind === "changed" ? "connections.ftp.trust.compareAndReplace" : "connections.ftp.trust.verifyAndTrust")}
          </button>
          <button type="button" disabled={busy} onClick={onDismiss}>{t("connections.ftp.trust.dismiss")}</button>
        </div>
      )}
    </section>
  );
}

function TrustFacts({ state }: { state: FtpsTrustState }) {
  const { t } = useI18n();
  switch (state.kind) {
    case "untrusted":
      return null;
    case "firstContact":
      return <PresentedCertificate observation={state.observation} />;
    case "trusted":
      return <>
        <TrustedCertificate trust={state.trust} />
        <div><dt>{t("connections.ftp.trust.lastMatched")}</dt><dd>{state.matchedAtUnixMs === undefined
          ? t("connections.ftp.trust.notMatchedYet")
          : <Instant unixMs={state.matchedAtUnixMs} />}</dd></div>
      </>;
    case "changed":
      return <>
        <TrustedCertificate trust={state.trust} />
        <PresentedCertificate observation={state.observation} />
      </>;
  }
}

function TrustedCertificate({ trust }: { trust: FtpsCertificateTrustV1 }) {
  const { t } = useI18n();
  return <>
    <div data-ftps-certificate="trusted"><dt>{t("connections.ftp.trust.trustedCertificate")}</dt><dd>
      <span>{t("connections.ftp.trust.sha256")}</span><br /><span className="connections-sidebar__long-value">{trust.fingerprint}</span>
    </dd></div>
    <CertificateFacts facts={trust.facts} />
    <div><dt>{t("connections.ftp.trust.confirmedAt")}</dt><dd><Instant unixMs={trust.confirmedAtUnixMs} /></dd></div>
  </>;
}

function PresentedCertificate({ observation }: { observation: FtpsCertificateObservationProjection }) {
  const { t } = useI18n();
  return <>
    <div data-ftps-certificate="presented"><dt>{t("connections.ftp.trust.presentedCertificate")}</dt><dd>
      <span>{t("connections.ftp.trust.sha256")}</span><br /><span className="connections-sidebar__long-value">{observation.fingerprint}</span>
    </dd></div>
    <CertificateFacts facts={observation.facts} />
    <div><dt>{t("connections.ftp.trust.observedAt")}</dt><dd><Instant unixMs={observation.observedAtUnixMs} /></dd></div>
  </>;
}

/** The certificate's own fields, as the Driver read and escaped them. */
function CertificateFacts({ facts }: { facts: FtpsCertificateFactsV1 }) {
  const { t, formats } = useI18n();
  const unreadable = t("connections.ftp.trust.notReadable");
  return <>
    <div><dt>{t("connections.ftp.trust.subject")}</dt><dd>{facts.subject ?? unreadable}</dd></div>
    <div><dt>{t("connections.ftp.trust.issuer")}</dt><dd>{facts.issuer ?? unreadable}</dd></div>
    <div><dt>{t("connections.ftp.trust.alternativeNames")}</dt><dd>
      {facts.subjectAlternativeNames.length === 0
        ? t("connections.ftp.trust.noAlternativeNames")
        : facts.subjectAlternativeNames.map((name, index) => (
          <span key={`${index}:${name}`}>{index > 0 && <br />}{name}</span>
        ))}
      {facts.unshownAlternativeNames > 0 && <>
        <br /><span>{t("connections.ftp.trust.unshownAlternativeNames", { count: formats.number(facts.unshownAlternativeNames) })}</span>
      </>}
    </dd></div>
    <div><dt>{t("connections.ftp.trust.validity")}</dt><dd>
      <span>{t("connections.ftp.trust.validFrom", { time: facts.notBefore ?? unreadable })}</span><br />
      <span>{t("connections.ftp.trust.validUntil", { time: facts.notAfter ?? unreadable })}</span>
    </dd></div>
  </>;
}

function Instant({ unixMs }: { unixMs: number }) {
  const { t, formats } = useI18n();
  const date = new Date(unixMs);
  return Number.isNaN(date.getTime()) || unixMs <= 0
    ? <>{t("storageBrowser.timeUnknown")}</>
    : <time dateTime={date.toISOString()}>{formats.sourceDateTime(date.toISOString())}</time>;
}
