import { useI18n } from "../../i18n";
import type { SftpRootCheckRecord } from "./connectionsState";
import { sftpRootCheckPresentation } from "./sftpTrust";

/**
 * One SFTP Mounted Root Check (WP10b) with the protocol's limits beside it:
 * a directory is at most what the server reported, and nothing was read.
 */
export function SftpRootCheckResult({ record }: { record: SftpRootCheckRecord }) {
  const { t } = useI18n();
  const presentation = sftpRootCheckPresentation(record.outcome);
  const tone = presentation.tone === "error" ? " is-error" : presentation.tone === "warning" ? " is-warning" : "";
  return (
    <div className={`connections-sidebar__notice${tone}`} role="status" data-sftp-root-check={record.outcome.kind}>
      <strong>{t(presentation.message)}</strong>
      {presentation.proof && <span>{t(presentation.proof)}</span>}
      <small>{t("connections.sftp.check.limits")}</small>
    </div>
  );
}
