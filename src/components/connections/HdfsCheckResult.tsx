import { useEffect, useState } from "react";
import type { ConnectionProjection, HdfsConnectionCheckResponse } from "../../api/types";
import { useI18n } from "../../i18n";
import type { ConnectionCheckRecord } from "./connectionsState";
import { HDFS_CHECK_FAILURE_REASONS, hdfsConnectionCheckNoticeKey } from "./connectionCheckNotice";

export function currentHdfsCheck(record: ConnectionCheckRecord | undefined, connection: ConnectionProjection) {
  return connection.access.protocol === "hdfs" && record?.revision === connection.connectionRevision
    && record.hdfs?.connectionRevision === connection.connectionRevision
    && record.hdfs.connectionId === connection.connectionId ? record.hdfs : undefined;
}

/** A single display timer enables the button; the Host alone admits retries. */
export function useHdfsCheckRetryPending(response: HdfsConnectionCheckResponse | undefined): boolean {
  const [elapsedFor, setElapsedFor] = useState<HdfsConnectionCheckResponse>();
  useEffect(() => {
    const retry = response?.nextCheckAtUnixMs;
    if (retry == null) return;
    const timer = window.setTimeout(() => setElapsedFor(response), Math.max(0, retry - Date.now()));
    return () => window.clearTimeout(timer);
  }, [response]);
  return response !== undefined && elapsedFor !== response
    && response.nextCheckAtUnixMs !== null && response.nextCheckAtUnixMs > Date.now();
}

/** Historical protocol observations; no credential, directory or cluster grant. */
export function HdfsCheckResult({ response }: { response: HdfsConnectionCheckResponse }) {
  const { t, formats } = useI18n();
  const outcome = response.outcome;
  const failure = outcome.kind === "succeeded" ? null : outcome.failure;
  const dateTime = (time: number) => formats.sourceDateTime(new Date(time).toISOString());
  const yesNo = (value: boolean) => t(value ? "connections.hdfs.check.yes" : "connections.hdfs.check.no");
  return <div className={`connections-sidebar__notice${outcome.kind === "authPaused" ? " is-warning"
    : outcome.kind === "failed" ? " is-error" : ""}`} role="status" data-hdfs-check={outcome.kind}>
    <strong>{t(hdfsConnectionCheckNoticeKey(outcome))}</strong>
    {failure && <span>{t(HDFS_CHECK_FAILURE_REASONS[failure.reason])}</span>}
    {outcome.kind === "authPaused" && <span>{t("connections.hdfs.check.lockoutRisk")}</span>}
    {response.nextCheckAtUnixMs !== null && <span>{t("connections.hdfs.check.nextAllowed", {
      time: dateTime(response.nextCheckAtUnixMs),
    })}</span>}
    <small>{t("connections.hdfs.check.limits")}</small>
    <dl className="connections-sidebar__definition">
      {outcome.kind === "succeeded" && <>
        <div><dt>{t("connections.hdfs.check.kdcOrdinal")}</dt><dd>{formats.number(outcome.facts.answeredKdcEndpointOrdinal)}</dd></div>
        <div><dt>{t("connections.hdfs.check.realm")}</dt><dd>{outcome.facts.realm}</dd></div>
        <div><dt>{t("connections.hdfs.check.client")}</dt><dd>{outcome.facts.clientPrincipal}</dd></div>
        <div><dt>{t("connections.hdfs.check.namenodeSpn")}</dt><dd>{outcome.facts.namenodeServicePrincipal}</dd></div>
        <div><dt>{t("connections.hdfs.check.enctype")}</dt><dd>{formats.number(outcome.facts.sessionKeyEnctype)}</dd></div>
        <div><dt>{t("connections.hdfs.check.keyLength")}</dt><dd>{formats.bytes(outcome.facts.sessionKeyBytes)}</dd></div>
        <div><dt>{t("connections.hdfs.check.acceptorSubkey")}</dt><dd>{yesNo(outcome.facts.acceptorSubkey)}</dd></div>
        <div><dt>{t("connections.hdfs.check.authConf")}</dt><dd>{yesNo(outcome.facts.authConfSelected)}</dd></div>
        <div><dt>{t("connections.hdfs.check.apRep")}</dt><dd>{yesNo(outcome.facts.apRepVerified)}</dd></div>
        <div><dt>{t("connections.hdfs.check.ticketExpiry")}</dt><dd>{dateTime(outcome.facts.ticketExpiresAtUnixMs)}</dd></div>
      </>}
      <div><dt>{t("connections.hdfs.check.observedAt")}</dt><dd>{dateTime(response.observedAtUnixMs)}</dd></div>
      <div><dt>{t("connections.hdfs.check.elapsed")}</dt><dd>{formats.duration(response.elapsedMs)}</dd></div>
      <div><dt>{t("connections.hdfs.check.revision")}</dt><dd>{response.connectionRevision}</dd></div>
    </dl>
  </div>;
}
