import { useI18n } from "../../i18n";
import type { ParquetPageKind } from "../../types";
import {
  WorkbenchIcon,
  type WorkbenchIconName,
} from "../primitives/WorkbenchIcon";
import { parquetPageKindMessageKey } from "./parquetModel";

/**
 * One mark per Page kind, including the two Data Page revisions.
 *
 * V1 and V2 shared `pageData` here, which is the distinction the vocabulary
 * works hardest to make: they are the pair that measured 10% apart until V2 gave
 * up body height for an occupied header, and drawing them identically discards
 * that outright. Five kinds, five marks.
 */
const iconByKind: Record<ParquetPageKind, WorkbenchIconName> = {
  dictionary: "pageDictionary",
  dataPageV1: "pageDataV1",
  dataPageV2: "pageDataV2",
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
    <span className={`evidence-kind-badge is-${kind}`} title={label}>
      <WorkbenchIcon name={iconByKind[kind]} />
      <span>{label}</span>
    </span>
  );
}
