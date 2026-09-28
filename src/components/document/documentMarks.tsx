import type { ReactNode } from "react";
import { useI18n, type MessageKey } from "../../i18n";
import { cx } from "../../shared/classNames";
import type { DataTypeFamily, DocumentTypeLayer } from "../../types";
import { StorageMark } from "../primitives/Glyphs";
import { MarkIcon, WorkbenchIcon } from "../primitives/WorkbenchIcon";
import { boundIcon, boundMark } from "./documentIcons";

/**
 * The glyphs an Inspection Document draws beside its words.
 *
 * Every glyph here is `aria-hidden`: the words it stands beside stay the
 * accessible name, so a glyph is orientation, never the only signal. A name
 * or id this build does not bind draws nothing rather than something wrong.
 * The drawings themselves come from the two registry seams — `WorkbenchIcon`
 * and `MarkIcon` for `standard` renditions, `StorageMark` for a Storage
 * mark's `compact-16` profile — so no geometry lives in this module.
 */

/** A document's Workbench icon, when this build binds the name. */
export function DocumentIconGlyph({ name }: { name: string | undefined }) {
  const icon = boundIcon(name);
  if (icon === null) return null;
  return (
    <span className="document-glyph" aria-hidden="true">
      <WorkbenchIcon name={icon} />
    </span>
  );
}

/** One classified Semantic Mark, when the registry holds it. */
export function DocumentMarkGlyph({ id }: { id: string | undefined }) {
  const mark = boundMark(id);
  if (mark === null) return null;
  return (
    <span
      className="document-glyph"
      data-mark={mark.id}
      data-mark-namespace={mark.namespace}
      data-color-owner={mark.colorOwner ?? undefined}
      aria-hidden="true"
    >
      {mark.namespace === "storage" ? <StorageMark markId={mark.id} /> : <MarkIcon id={mark.id} />}
    </span>
  );
}

/**
 * The Storage marks a token lands on when the vocabulary names no drawing
 * for it: a codec or an encoding the registry does not know. Such a tag says
 * so, rather than looking like a token the vocabulary classified.
 */
const UNNAMED_STORAGE_MARKS: ReadonlySet<string> = new Set([
  "storage.compression-codec.other",
  "storage.value-encoding.other",
]);

/**
 * What a field's cardinality companion means, offered with its token: the
 * words the repetition badge carried as its tooltip.
 */
const CARDINALITY_MEANING: Readonly<Record<string, MessageKey>> = {
  "workbench.field-required": "document.cardinalityRequired",
  "workbench.field-optional": "document.cardinalityOptional",
  "workbench.field-repeated": "document.cardinalityRepeated",
};

/**
 * Words after the glyph of the mark they were classified into: a Storage
 * mark (Data Type family, Value Encoding, Compression Codec) as a tag in its
 * registry colour, any other mark as a quiet companion. The words are drawn
 * exactly as the plugin wrote them; without a bound mark they stand alone. A
 * codec or encoding the vocabulary does not name is drawn subdued and says so.
 */
export function MarkedWords({ text, mark, className }: {
  text: string;
  mark: string | undefined;
  className?: string;
}): ReactNode {
  const { t } = useI18n();
  const resolved = boundMark(mark);
  if (resolved === null) return <span className={className} title={text}>{text}</span>;
  const unnamed = UNNAMED_STORAGE_MARKS.has(resolved.id);
  const meaning = CARDINALITY_MEANING[resolved.id];
  const title = unnamed
    ? t("document.markUnnamed", { token: text })
    : meaning === undefined ? text : t("document.markMeaning", { token: text, meaning: t(meaning) });
  return (
    <span
      className={cx("document-marked", resolved.namespace === "storage" && "is-tag", unnamed && "is-unnamed", className)}
      data-mark={resolved.id}
      data-mark-namespace={resolved.namespace}
      data-color-owner={resolved.colorOwner ?? undefined}
      title={title}
    >
      <DocumentMarkGlyph id={resolved.id} />
      <span className="document-marked__text">{text}</span>
    </span>
  );
}

/** A link's glyph: its Workbench icon, else its mark. */
export function DocumentLinkGlyph({ icon, mark }: { icon?: string; mark?: string }) {
  return boundIcon(icon) !== null ? <DocumentIconGlyph name={icon} /> : <DocumentMarkGlyph id={mark} />;
}

/**
 * A data type as the Adapter classified it: the type label after its Data
 * Type family's mark, in the family's colour, and shaped by its layer — a
 * physical type square-cornered, a logical type rounder — so the two layers
 * of one column read apart without reclassifying a word of the label.
 */
export function DocumentTypeTag({ value, family, layer }: {
  value: string;
  family: DataTypeFamily;
  layer: DocumentTypeLayer;
}) {
  return (
    <MarkedWords text={value} mark={`storage.data-type.${family}`}
      className={cx("is-type", `is-${layer}`)} />
  );
}
