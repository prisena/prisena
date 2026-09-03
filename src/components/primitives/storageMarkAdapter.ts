import { SEMANTIC_MARK_BY_ID, STORAGE_MARK_BINDINGS } from "../../generated/semanticMarks";

/**
 * The Format Adapter seam for storage semantics.
 *
 * ADR-0087 is explicit that adapters "classify typed native facts into Semantic
 * Mark IDs before presentation" and that "the mark module never regex-classifies
 * arbitrary evidence strings". What this replaces did exactly that: it matched
 * `/TIMESTAMP|DATE|TIME|INTERVAL/` against whatever text was on screen and chose
 * a glyph from the result, so a column literally called `interval_notes` picked
 * the temporal mark.
 *
 * The replacement is a table lookup on the exact token the decoder reported,
 * built from `design/icon-system/bindings/storage.json`. A token the vocabulary
 * does not name resolves to the namespace's `other` mark, which is a real mark
 * with a real drawing rather than a guess — the same rule `structure.role.other`
 * follows.
 *
 * Only the two namespaces whose source vocabulary is a closed set of exact
 * tokens go through here. Data Type does not: a Parquet physical type arrives
 * with its parameter concatenated into the display string,
 * `FIXED_LEN_BYTE_ARRAY(5)`, and a logical type is parameterised by nature,
 * `Timestamp(Microsecond, UTC)`. Splitting either back apart is the string
 * parsing this exists to remove, so Data Type keeps its current path until the
 * Adapter reports a typed fact instead of a rendered label.
 */
export type StorageNamespace = "value-encoding" | "compression-codec";

const BY_TOKEN: Record<StorageNamespace, Map<string, string>> = {
  "value-encoding": new Map(),
  "compression-codec": new Map(),
};
for (const binding of STORAGE_MARK_BINDINGS) {
  const table = BY_TOKEN[binding.namespace as StorageNamespace];
  if (table) table.set(binding.sourceIdentity, binding.mark);
}

/** The mark for an exact source token, or the namespace's `other`. */
export function storageMarkFor(namespace: StorageNamespace, sourceToken: string): string {
  return BY_TOKEN[namespace].get(sourceToken) ?? `storage.${namespace}.other`;
}

/** Whether the vocabulary names this token at all, which the tooltip states. */
export function storageTokenIsNamed(namespace: StorageNamespace, sourceToken: string): boolean {
  return BY_TOKEN[namespace].has(sourceToken);
}

/** The inner markup of a mark's rendition at a profile, ready to inject. */
export function storageMarkSvg(markId: string, profile = "compact-16"): string | null {
  const rendition = SEMANTIC_MARK_BY_ID[markId]?.renditions[profile];
  if (rendition?.kind !== "authored") return null;
  return rendition.svg.replace(/^<svg[^>]*>/, "").replace(/<\/svg>$/, "");
}

/** The CSS custom property carrying this mark's namespace colour. */
export function storageMarkToken(markId: string): string | null {
  const owner = SEMANTIC_MARK_BY_ID[markId]?.colorOwner;
  return owner ? `--mark-${owner.replace(/\./g, "-")}` : null;
}
