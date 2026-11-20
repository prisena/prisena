import type { HdfsCheckFailure, HdfsCheckOutcome, HdfsConnectionCheckResponse, HdfsLinkProtection } from "../../generated/wire/types";
import { useI18n, type MessageKey } from "../../i18n";

const REFUSALS = {
  canceled: "connections.hdfs.check.reason.canceled",
  deadline: "connections.hdfs.check.reason.deadline",
  endpointUnavailable: "connections.hdfs.check.endpointUnavailable",
  permissionDenied: "connections.hdfs.rootCheck.permissionDenied",
  authenticationMethod: "connections.hdfs.check.authenticationMethod",
  unauthorized: "connections.hdfs.check.unauthorized",
  notFound: "connections.hdfs.rootCheck.notFound",
  notDirectory: "connections.hdfs.rootCheck.notDirectory",
  checkRateLimit: "connections.hdfs.check.rateLimit",
  limit: "connections.hdfs.check.failure.limit",
  protectionInsufficient: "connections.hdfs.check.protectionInsufficient",
  unsupported: "connections.hdfs.rootCheck.unsupported",
  settingsChanged: "connections.hdfs.check.settingsChanged",
  protocol: "connections.hdfs.check.reason.protocol",
  unavailable: "connections.hdfs.check.failure.internal",
} satisfies Record<HdfsCheckFailure, MessageKey>;

const PROTECTIONS = {
  none: "connections.hdfs.check.noProtection",
  authentication: "connections.hdfs.check.authenticationOnly",
  integrity: "connections.hdfs.check.integrity",
  privacy: "connections.hdfs.check.privacy",
} satisfies Record<HdfsLinkProtection, MessageKey>;

export function HdfsCheckResult({ response }: { response: HdfsConnectionCheckResponse }) {
  return <HdfsCheckFacts outcome={response.outcome} verified="connections.hdfs.check.succeeded" />;
}

export function HdfsCheckFacts({ outcome, verified }: { outcome: HdfsCheckOutcome; verified: MessageKey }) {
  const { t, formats } = useI18n();
  const facts = outcome.protection;
  const unencrypted = facts && (facts.nameNode !== "privacy" || (facts.dataNode !== undefined && facts.dataNode !== "privacy"));
  const tone = outcome.kind === "refused" && outcome.reason !== "canceled" ? " is-error" : unencrypted ? " is-warning" : "";
  return <div className={`connections-sidebar__notice${tone}`} role="status">
    <strong>{t(outcome.kind === "verified" ? verified : REFUSALS[outcome.reason])}</strong>
    {unencrypted && <span>{t("connections.hdfs.check.unencrypted")}</span>}
    {facts && <dl className="connections-sidebar__definition">
      <div><dt>{t("connections.hdfs.check.authenticationLabel")}</dt><dd>{t(facts.authentication === "simple" ? "connections.hdfs.check.simple" : "connections.hdfs.check.kerberos")}</dd></div>
      {facts.servicePrincipal !== undefined && <div><dt>{t("connections.hdfsServicePrincipal")}</dt><dd>{facts.servicePrincipal}</dd></div>}
      {facts.ticketEncryptionType !== undefined && <div><dt>{t("connections.hdfs.check.enctype")}</dt><dd>{formats.number(facts.ticketEncryptionType)}</dd></div>}
      <div><dt>{t("connections.hdfsNameNode")}</dt><dd>{t(PROTECTIONS[facts.nameNode])}</dd></div>
      <div><dt>{t("connections.hdfs.check.dataNode")}</dt><dd>{t(facts.dataNode === undefined ? "connections.hdfs.check.unobserved" : PROTECTIONS[facts.dataNode])}</dd></div>
      {facts.dataNodeCipher !== undefined && <div><dt>{t("connections.hdfs.check.cipher")}</dt><dd>{t(facts.dataNodeCipher === "tripleDes" ? "connections.hdfs.check.tripleDes" : "connections.hdfs.check.aesCtr")}</dd></div>}
    </dl>}
  </div>;
}
