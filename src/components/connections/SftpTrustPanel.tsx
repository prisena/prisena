import type { ConnectionProjection, SftpHostKeyObservationProjection, SftpHostKeyTrustV1 } from "../../generated/wire/types";
import { useI18n } from "../../i18n";
import {
  SFTP_TRUST_DETAILS,
  SFTP_TRUST_MESSAGES,
  sftpEndpointLabel,
  sftpTrustState,
  type SftpTrustState,
} from "./sftpTrust";

/**
 * The SFTP host-key trust panel (WP10b; owner D6): the native facts and
 * state, never an editable key. Confirming opens the native sheet, which
 * shows the same facts natively and is where the key is trusted; this panel
 * passes only the opaque observation reference. A changed key shows the
 * trusted and the presented fingerprints side by side, and a certificate is
 * explained and can never be confirmed.
 */
export function SftpTrustPanel({ connection, busy, onConfirm, onDismiss }: {
  connection: ConnectionProjection;
  busy: boolean;
  onConfirm(): void;
  onDismiss(): void;
}) {
  const { t } = useI18n();
  const state = sftpTrustState(connection);
  if (!state || connection.access.protocol !== "sftp") return null;
  const { host, port } = connection.access.config;
  const tone = state.kind === "changed" || state.kind === "certificateRefused"
    ? " is-error"
    : state.kind === "firstContact" ? " is-warning" : "";
  const headingId = `sftp-trust-${connection.connectionId}`;
  return (
    <section className="connections-sidebar__trust" aria-labelledby={headingId} data-sftp-trust={state.kind}>
      <div className="connections-sidebar__section-heading is-compact">
        <div>
          <strong id={headingId}>{t("connections.sftp.trust.title")}</strong>
          <span>{t(SFTP_TRUST_MESSAGES[state.kind])}</span>
        </div>
      </div>
      <div className={`connections-sidebar__notice${tone}`} role={tone ? "status" : undefined}>
        <span>{t(SFTP_TRUST_DETAILS[state.kind])}</span>
      </div>
      <dl className="connections-sidebar__definition">
        <div><dt>{t("connections.sftp.trust.server")}</dt><dd className="connections-sidebar__long-value">{sftpEndpointLabel(host, port)}</dd></div>
        <TrustFacts state={state} />
      </dl>
      {(state.kind === "firstContact" || state.kind === "changed" || state.kind === "certificateRefused") && (
        <div className="connections-sidebar__actions">
          {state.kind !== "certificateRefused" && (
            <button type="button" className="is-primary" disabled={busy} onClick={onConfirm}>
              {t(state.kind === "changed" ? "connections.sftp.trust.compareAndReplace" : "connections.sftp.trust.verifyAndTrust")}
            </button>
          )}
          <button type="button" disabled={busy} onClick={onDismiss}>{t("connections.sftp.trust.dismiss")}</button>
        </div>
      )}
    </section>
  );
}

function TrustFacts({ state }: { state: SftpTrustState }) {
  const { t } = useI18n();
  switch (state.kind) {
    case "untrusted":
      return null;
    case "firstContact":
      return <PresentedKey observation={state.observation} />;
    case "trusted":
      return <>
        <TrustedKey trust={state.trust} />
        <div><dt>{t("connections.sftp.trust.lastMatched")}</dt><dd>{state.matchedAtUnixMs === undefined
          ? t("connections.sftp.trust.notMatchedYet")
          : <Instant unixMs={state.matchedAtUnixMs} />}</dd></div>
      </>;
    case "changed":
      return <>
        <TrustedKey trust={state.trust} />
        <PresentedKey observation={state.observation} />
      </>;
    case "certificateRefused":
      return <>
        {state.trust && <TrustedKey trust={state.trust} />}
        <PresentedKey observation={state.observation} />
      </>;
  }
}

function TrustedKey({ trust }: { trust: SftpHostKeyTrustV1 }) {
  const { t } = useI18n();
  return <>
    <div data-sftp-key="trusted"><dt>{t("connections.sftp.trust.trustedKey")}</dt><dd>
      <span>{trust.algorithm}</span><br /><span className="connections-sidebar__long-value">{trust.fingerprint}</span>
    </dd></div>
    <div><dt>{t("connections.sftp.trust.confirmedAt")}</dt><dd><Instant unixMs={trust.confirmedAtUnixMs} /></dd></div>
  </>;
}

function PresentedKey({ observation }: { observation: SftpHostKeyObservationProjection }) {
  const { t } = useI18n();
  return <>
    <div data-sftp-key="presented"><dt>{t("connections.sftp.trust.presentedKey")}</dt><dd>
      <span>{observation.algorithm}</span><br /><span className="connections-sidebar__long-value">{observation.fingerprint}</span>
    </dd></div>
    <div><dt>{t("connections.sftp.trust.observedAt")}</dt><dd><Instant unixMs={observation.observedAtUnixMs} /></dd></div>
  </>;
}

function Instant({ unixMs }: { unixMs: number }) {
  const { t, formats } = useI18n();
  const date = new Date(unixMs);
  return Number.isNaN(date.getTime()) || unixMs <= 0
    ? <>{t("storageBrowser.timeUnknown")}</>
    : <time dateTime={date.toISOString()}>{formats.sourceDateTime(date.toISOString())}</time>;
}
