import { useI18n } from "../../i18n";
import type { FtpsRootCheckRecord } from "./connectionsState";
import { ftpsRootCheckPresentation } from "./ftpsTrust";

/**
 * One FTPS Mounted Root Check (WP11b) with the protocol's limits beside it:
 * a directory is at most what the server reported, a listing without an
 * authenticated end is never a success, nothing was read, FTP string paths
 * cannot prove an intermediate directory is not replaced, and FTP has no
 * object identity across connections.
 */
export function FtpsRootCheckResult({ record }: { record: FtpsRootCheckRecord }) {
  const { t, formats } = useI18n();
  const presentation = ftpsRootCheckPresentation(record.outcome);
  const tone = presentation.tone === "error" ? " is-error" : presentation.tone === "warning" ? " is-warning" : "";
  return (
    <div className={`connections-sidebar__notice${tone}`} role="status" data-ftps-root-check={record.outcome.kind}>
      <strong>{t(presentation.message)}</strong>
      {presentation.completeness && presentation.entries !== undefined && (
        <span>{t(presentation.completeness, { count: formats.number(presentation.entries) })}</span>
      )}
      {presentation.truncation?.map((key) => (
        <span key={key} data-ftps-truncation={key}>
          {t(key, { count: formats.number(presentation.omittedNames ?? 0) })}
        </span>
      ))}
      <small>{t("connections.ftp.check.limits")}</small>
    </div>
  );
}
