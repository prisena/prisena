import { useI18n } from "../../i18n";
import type { ParquetPageKind } from "../../types";
import {
  WorkbenchIcon,
  type WorkbenchIconName,
} from "../primitives/WorkbenchIcon";
import { parquetPageKindMessageKey } from "./parquetModel";

const iconByKind: Record<ParquetPageKind, WorkbenchIconName> = {
  dictionary: "pageDictionary",
  dataPageV1: "pageData",
  dataPageV2: "pageData",
  index: "pageIndex",
  unknown: "pageUnknown",
};

/**
 * One icon-and-text grammar for physical Page kinds. The visible label remains
 * authoritative; icon and colour are redundant orientation cues only.
 */
export function ParquetPageKindBadge({ kind }: { kind: ParquetPageKind }) {
  const { t } = useI18n();
  const label = t(parquetPageKindMessageKey(kind));
  return (
    <span className={`parquet-page-kind-badge is-${kind}`} title={label}>
      <WorkbenchIcon name={iconByKind[kind]} />
      <span>{label}</span>
    </span>
  );
}
