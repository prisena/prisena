import type { Formatters } from "../../format";
import { useI18n, type MessageKey } from "../../i18n";
import type {
  QuickLookAccount,
  QuickLookAxisKind,
  QuickLookCell,
  QuickLookHead,
  QuickLookIdentity,
  QuickLookRibbonHead,
  QuickLookState,
} from "../../types";
import {
  QuickLookPicture,
  type QuickLookCellReading,
  type QuickLookDrillContext,
} from "../quicklook/QuickLookCard";
import {
  axisPluralKey,
  type QuickLookMetric,
  type QuickLookSpan,
  type QuickLookTranslate,
} from "../quicklook/quickLookModel";
import { PaimonRevisionMap } from "./PaimonRevisionMap";

/**
 * Paimon's Partition × Bucket matrix, as a configuration of the one shared
 * picture (ADR-0128, amended by Phase 13).
 *
 * ADR-0128 bought its styling exception for one geometry a bucket coordinate
 * needs — a sticky head row and a sticky partition column, so a coordinate two
 * hundred rows down is still addressable — and then went on to grow a virtual
 * window, a roving keyboard and a pointer path of its own. The format-neutral
 * picture had none of those and reached the same bounds sooner (Parquet's 2,048
 * Row Groups × 256 Columns), so all of it moved into `QuickLookPicture` and
 * what is left here is what is Paimon's alone:
 *
 *  - the bound-Snapshot map the picture's places are arranged inside (ADR-0129);
 *  - the nested-count reading a bucket coordinate declares — how many of its
 *    LSM levels hold an active file — which is why ADR-0128 put the matrix
 *    there, and which is a reading and never a colour: a distinct-level count
 *    is non-additive, so it declares no even share and ADR-0087 makes such a
 *    reading a stated caveat rather than a ramp;
 *  - the partition label that travels with a bucket drill, because a
 *    `PaimonBucket` identity that carried it would repeat up to 128 bytes per
 *    cell across the 32,768 an un-elided account may hold;
 *  - the partition filter's input, whose text is the Tab's and whose narrowed
 *    SUBJECT is the wire's (Phase 13, V1): the filter used to be a client-side
 *    reading of the un-elided picture alone, which left a table of more than
 *    2,048 partitions with no way from the matrix to one partition at all.
 *
 * It draws no grid, no pointer handler, no keyboard handler and no tip.
 */

export interface PaimonBucketMatrixProps {
  onOpenMetadata?(nodeKey: string): boolean;
  metadataDestinations?: ReadonlyMap<string, string | null>;
  /**
   * The target's own metadata lineage, drawn between the controls and the
   * matrix exactly where the shared picture draws its ribbon (ADR-0087),
   * because the owner reads the lineage first and the matrix after it
   * (2026-09-12).
   */
  ribbon: QuickLookRibbonHead[] | null;
  account: QuickLookAccount;
  /** The elided account and the un-elided one's request, for the fold rules. */
  folded: QuickLookAccount | null;
  all: QuickLookState | null;
  expanded: boolean;
  onExpand(): void;
  /** Which load the picture is drawn by; the card owns it, the ⓘ states it. */
  metric: QuickLookMetric;
  onMetric(metric: QuickLookMetric): void;
  /** Where the ramp's ends are, on the same terms. */
  span: QuickLookSpan;
  onSpan(span: QuickLookSpan): void;
  hoverKey: string | null;
  onHover(key: string | null): void;
  /** The row's partition label travels with the identity rather than on it. */
  onDrill(identity: QuickLookIdentity, partitionLabel?: string): void;
  canDrill?(identity: QuickLookIdentity): boolean;
  identityLabel?(identity: QuickLookIdentity): string;
  /**
   * What the reader typed into the partition filter, and where a keystroke
   * goes. The text is the Tab's; the narrowed subject it names is the host's
   * ask, and the account that arrives is already narrowed (Phase 13).
   */
  rowFilter?: string;
  onRowFilter?(text: string): void;
}

export function PaimonBucketMatrix({
  account,
  folded,
  all,
  expanded,
  onExpand,
  ribbon,
  metric,
  onMetric,
  span,
  onSpan,
  hoverKey,
  onHover,
  onDrill,
  canDrill,
  identityLabel,
  onOpenMetadata,
  metadataDestinations,
  rowFilter,
  onRowFilter,
}: PaimonBucketMatrixProps) {
  const { t } = useI18n();

  return (
    <QuickLookPicture
      account={account}
      folded={folded}
      all={all}
      expanded={expanded}
      onExpand={onExpand}
      hoverKey={hoverKey}
      onHover={onHover}
      identityLabel={identityLabel}
      metric={metric}
      onMetric={onMetric}
      span={span}
      onSpan={onSpan}
      // Which partition a bucket cell's row states, for the Bucket Route that
      // has none: the picture hands over where the node sat, and the label is
      // read off the row's own identity rather than off its printed text.
      onDrill={(identity, context) => onDrill(identity, partitionLabel(context))}
      canDrill={canDrill}
      cellReadings={paimonCellReading}
      // In both states of detail, because the filter names a subject and not a
      // state of one: the narrowed subject has its own folded and `all` pair,
      // so a reader can narrow an elided picture and then ask that subject for
      // all of it (Phase 13, V5).
      controls={onRowFilter === undefined
        ? undefined
        : (
          <PaimonPartitionFilter value={rowFilter ?? ""} onChange={onRowFilter} />
        )}
      layout={(slots) => (
        <>
          <PaimonRevisionMap
            ribbon={ribbon}
            hoverKey={hoverKey}
            pinnedKey={slots.pinnedKey}
            pointer={slots.pointer}
            // The revision's own readings, not the narrowed picture's: Active
            // files and Stored bytes are facts of the bound Snapshot
            // (ADR-0129), so a filtered account states the scale it published
            // and only an unfiltered one is its own margin (Phase 13, V3).
            total={account.scale?.load ?? slots.loads.all}
            metadataDestinations={metadataDestinations}
            onOpenMetadata={onOpenMetadata}
          >
            {slots.controls}
            {slots.caption}
            {slots.grid}
            {/* A reading of the account rather than of the filter: it is what
              * answers "which bucket is a thousand small files". */}
            {slots.totals}
            {/* The table twin is the accessible whole of the picture, as it is
              * in every other format's card; the matrix carried none while it
              * drew its own grid, and the one grid brings it back (ADR-0131). */}
            {slots.twin}
          </PaimonRevisionMap>
          {slots.selection}
        </>
      )}
    />
  );
}

/**
 * The one partition filter, wherever the card puts it (Phase 13, V5).
 *
 * A component rather than two copies of an `<input>`: the control renders
 * inside the picture's controls row while there is a picture, and beside the
 * no-match line when there is not, and a reader must not meet two controls with
 * one name. Typing in it never moves the grid's roving stop, because the grid's
 * key handler answers only for targets inside its own `[role="grid"]`.
 */
export function PaimonPartitionFilter({
  value,
  onChange,
}: {
  value: string;
  onChange(text: string): void;
}) {
  const { t } = useI18n();
  return (
    <input
      type="search"
      className="paimon-picture-filter"
      aria-label={t("paimon.picture.filter")}
      placeholder={t("paimon.picture.filter")}
      value={value}
      onChange={(event) => onChange(event.target.value)}
    />
  );
}

/** Which partition a drilled node's row states, where its row states one. */
function partitionLabel(context: QuickLookDrillContext | undefined): string | undefined {
  const identity = context?.row?.identity;
  return identity?.kind === "paimonPartition" ? identity.label : undefined;
}

/**
 * What a bucket coordinate declares beyond the loads every format does: how
 * many of its LSM levels hold an active file.
 *
 * It is the reading ADR-0128 put the matrix there for — a reader who has the
 * bytes but not the file and level counts cannot tell a compacted bucket from a
 * bucket of small files — so it goes wherever a cell speaks: the tip and the
 * pinned strip as a line, the accessible name as two more phrases after the
 * value, and the cell's own second register where a track can print one.
 *
 * The active-file count is in the shared load and therefore already in the tip
 * and the twin; it is repeated in the cell's own text because the three
 * readings only answer the matrix's question together.
 *
 * A module-level function taking the catalog, rather than a closure over it:
 * the picture memoises its node index on this reference, and a fresh closure
 * per render would rebuild thousands of nodes on every pointer crossing.
 */
function paimonCellReading(
  cell: QuickLookCell,
  _row: QuickLookHead,
  _column: QuickLookHead,
  t: QuickLookTranslate,
  formats: Formatters,
): QuickLookCellReading {
  const nested = cell.nestedCount;
  const files = plural(
    cell.load.leaves,
    "paimon.picture.fileCountOne",
    "paimon.picture.fileCount",
    t,
    formats,
  );
  const levels = nested === undefined
    ? null
    : nested.kind === "level"
      ? plural(
          nested.count,
          "paimon.picture.levelCountOne",
          "paimon.picture.levelCount",
          t,
          formats,
        )
      : `${formats.number(nested.count)} ${nestedTerm(nested.kind, t)}`;
  return {
    lines: nested === undefined
      ? []
      : [{ term: nestedTerm(nested.kind, t), value: formats.number(nested.count) }],
    spoken: [files, ...(levels === null ? [] : [levels])],
    register: [files, ...(levels === null ? [] : [levels])]
      .join(t("paimon.picture.readingSeparator")),
  };
}

/**
 * What a nested count counts. Paimon's own word for a level population is the
 * one the matrix was built to state; any other axis the contract may come to
 * nest falls back to that axis's plural.
 */
function nestedTerm(kind: QuickLookAxisKind, t: QuickLookTranslate): string {
  return kind === "level" ? t("paimon.picture.levels") : t(axisPluralKey(kind));
}

/** A count in its own plural form, as the catalog declares the two of them. */
function plural(
  count: number,
  one: MessageKey,
  many: MessageKey,
  t: QuickLookTranslate,
  formats: Formatters,
): string {
  return count === 1 ? t(one) : t(many, { count: formats.number(count) });
}
