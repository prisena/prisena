import { useI18n, type MessageKey } from "../../i18n";
import type { OrcStream } from "../../types";
import {
  WorkbenchIcon,
  type WorkbenchIconName,
} from "../primitives/WorkbenchIcon";

type OrcStreamKindFamily = "index" | "dictionary" | "data" | "unknown";

const messageKeyByKind: Record<string, MessageKey> = {
  PRESENT: "orc.streamKindPresent",
  DATA: "orc.streamKindData",
  LENGTH: "orc.streamKindLength",
  DICTIONARY_DATA: "orc.streamKindDictionaryData",
  DICTIONARY_COUNT: "orc.streamKindDictionaryCount",
  SECONDARY: "orc.streamKindSecondary",
  ROW_INDEX: "orc.streamKindRowIndex",
  BLOOM_FILTER: "orc.streamKindBloomFilter",
  BLOOM_FILTER_UTF8: "orc.streamKindBloomFilterUtf8",
};

/**
 * One mark per Stream kind, from the registry.
 *
 * This was four icons chosen by family, and all four were Parquet Page marks.
 * That is two rules broken at once: a cross-format borrow, which ADR-0103
 * forbids because the concepts are unrelated, and a within-format collapse,
 * which it forbids because these nine stand side by side in one Stripe. The
 * vocabulary draws each of the nine and they measure clear of each other, so
 * the badge can simply ask for them.
 *
 * The family survives, because the CSS class still groups index from data and
 * that grouping is a real reading. Only the icon stops being family-shaped.
 */
const iconByKind: Record<string, WorkbenchIconName> = {
  PRESENT: "streamPresent",
  DATA: "streamData",
  LENGTH: "streamLength",
  DICTIONARY_DATA: "streamDictionaryData",
  DICTIONARY_COUNT: "streamDictionaryCount",
  SECONDARY: "streamSecondary",
  ROW_INDEX: "streamRowIndex",
  BLOOM_FILTER: "streamBloomFilter",
  BLOOM_FILTER_UTF8: "streamBloomFilterUtf8",
};

/**
 * A Stream kind this build has no drawing for.
 *
 * ORC's enum is open, so a file may carry a token this vocabulary does not
 * name. `structure.role.other` is the mark for exactly that — a node really
 * retained whose Native Kind is outside the vocabulary — and it is deliberately
 * not the Status shape a missing rendition gets.
 */
const UNNAMED_KIND: WorkbenchIconName = "pageUnknown";

/**
 * ORC writes Stream kinds as an open proto enum, so a kind this build has no
 * copy for keeps its source spelling instead of collapsing into "unknown":
 * the reader is owed the token the file actually carried.
 *
 * Separate from the badge because the label is also the reading a ledger row
 * or a context rail states in words, neither of which wants the icon.
 */
export function orcStreamKindLabel(
  kind: string,
  t: ReturnType<typeof useI18n>["t"],
): string {
  const key = messageKeyByKind[kind];
  return key ? t(key) : kind;
}

export function orcStreamSectionLabel(
  section: OrcStream["section"],
  t: ReturnType<typeof useI18n>["t"],
): string {
  return t(section === "index" ? "orc.sectionIndex" : "orc.sectionData");
}

/**
 * One icon-and-text grammar for ORC Stream kinds. The visible label remains
 * authoritative; icon and colour are redundant orientation cues only.
 *
 * The class is `evidence-kind-badge` because the grammar is shared across
 * formats, not because ORC borrows Parquet's Page model.
 *
 * The tooltip carries the source enum spelling rather than repeating the
 * visible prose: `orc-tools meta` and the ORC spec both print the token, so a
 * reader cross-referencing them needs it recoverable even once the label
 * reads as words.
 */
export function OrcStreamKindBadge({ kind }: { kind: string }) {
  const { t } = useI18n();
  const label = orcStreamKindLabel(kind, t);
  const family = streamKindFamily(kind);
  return (
    <span className={`evidence-kind-badge is-${family}`} title={kind}>
      <WorkbenchIcon name={iconByKind[kind] ?? UNNAMED_KIND} />
      <span>{label}</span>
    </span>
  );
}

function streamKindFamily(kind: string): OrcStreamKindFamily {
  if (kind === "ROW_INDEX" || kind.startsWith("BLOOM_FILTER")) return "index";
  if (kind.startsWith("DICTIONARY")) return "dictionary";
  return messageKeyByKind[kind] ? "data" : "unknown";
}
