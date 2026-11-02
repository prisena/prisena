import type { HdfsMountedRootCheckResponse } from "../../api/types";
import { useI18n, type MessageKey } from "../../i18n";
import { HDFS_CHECK_FAILURE_CLASSES, HDFS_CHECK_FAILURE_REASONS } from "./connectionCheckNotice";

const OUTCOME_MESSAGES = {
  directory: "connections.hdfs.rootCheck.directory",
  notDirectory: "connections.hdfs.rootCheck.notDirectory",
  notFound: "connections.hdfs.rootCheck.notFound",
  symlinkRefused: "connections.hdfs.rootCheck.symlinkRefused",
  permissionDenied: "connections.hdfs.rootCheck.permissionDenied",
  unsupported: "connections.hdfs.rootCheck.unsupported",
} satisfies Record<Exclude<HdfsMountedRootCheckResponse["outcome"]["kind"], "refused">, MessageKey>;

/** A historical first-batch directory observation; never a file-read grant. */
export function HdfsRootCheckResult({ response }: { response: HdfsMountedRootCheckResponse }) {
  const { t, formats } = useI18n();
  const outcome = response.outcome;
  const failure = outcome.kind === "refused" ? outcome.failure : null;
  const authPaused = failure?.class === "authentication" || failure?.reason === "authPaused";
  const title = outcome.kind === "refused" ? HDFS_CHECK_FAILURE_CLASSES[outcome.failure.class] : OUTCOME_MESSAGES[outcome.kind];
  const dateTime = (time: number) => formats.sourceDateTime(new Date(time).toISOString());
  return <div className={`connections-sidebar__notice${outcome.kind === "directory" ? "" : " is-warning"}`}
    role="status" data-hdfs-root-check={outcome.kind}>
    <strong>{t(title)}</strong>
    {failure && <span>{t(HDFS_CHECK_FAILURE_REASONS[failure.reason])}</span>}
    {authPaused && <span>{t("connections.hdfs.rootCheck.authPausedRecovery")}</span>}
    {outcome.kind === "directory" && <span>{t("connections.hdfs.rootCheck.firstBatch", {
      count: formats.number(outcome.firstBatchEntries), remaining: formats.number(outcome.serverRemainingEntries),
    })}</span>}
    {response.nextCheckAtUnixMs !== null && !authPaused && <span>{t("connections.hdfs.rootCheck.nextAllowed", {
      time: dateTime(response.nextCheckAtUnixMs),
    })}</span>}
    <small>{t("connections.hdfs.rootCheck.limits")}</small>
    <dl className="connections-sidebar__definition">
      <div><dt>{t("connections.hdfsAbsolutePath")}</dt><dd>{response.absolutePath}</dd></div>
      <div><dt>{t("connections.hdfs.check.observedAt")}</dt><dd>{dateTime(response.observedAtUnixMs)}</dd></div>
      <div><dt>{t("connections.hdfs.check.elapsed")}</dt><dd>{formats.duration(response.elapsedMs)}</dd></div>
      <div><dt>{t("connections.hdfs.check.revision")}</dt><dd>{response.connectionRevision}</dd></div>
    </dl>
  </div>;
}
