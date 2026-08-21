import { useI18n } from "../../i18n";

export function EvidenceCellValue({
  value,
  formatNumber,
}: {
  value: string | number | boolean | null | undefined;
  formatNumber(value: number): string;
}) {
  const { t } = useI18n();
  if (value === null) {
    return <span className="null-value">{t("common.nullValue")}</span>;
  }
  if (value === undefined) return <>—</>;
  if (typeof value === "number") return <>{formatNumber(value)}</>;
  return <>{String(value)}</>;
}
