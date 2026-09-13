import { memo, type ReactNode } from "react";
import { useI18n } from "../../i18n";
import { cx } from "../../shared/classNames";
import { WorkbenchIcon, type WorkbenchIconName } from "../primitives/WorkbenchIcon";
import {
  ribbonMemberNodeKey,
  ribbonNodeKey,
  share,
  withinHead,
} from "./quickLookModel";
import type { QuickLookRibbonHead, QuickLookRibbonMember } from "../../types";

/**
 * The metadata lineage ribbon, above a target's own picture (ADR-0087).
 *
 * One chip per head — a snapshot, a schema, a manifest list, a footer, a
 * timeline — leading with its own reading and its bytes; its members as small
 * chips that lead with theirs. Consecutive memberless heads marked `chain` are
 * joined by an arrow, which is what makes `snapshot → schema` read as lineage
 * rather than as a row of tags.
 *
 * The bars are bytes *within one head* and never share the picture's scale.
 * Metadata is orders of magnitude under the data it describes, so a manifest
 * measured against a Row Group would always be the ramp's first step — and a
 * structure that borrowed the load ramp would claim to be a load.
 */
export function QuickLookRibbon({
  ribbon,
  hoverKey,
}: {
  ribbon: readonly QuickLookRibbonHead[];
  /** The Tab's one hover id; a chip whose key matches rings with the rest. */
  hoverKey: string | null;
}) {
  const { t } = useI18n();
  if (ribbon.length === 0) return null;

  // A head with members is a group of its own; memberless heads that follow one
  // another and ask to be chained share a group and are drawn joined.
  const groups: QuickLookRibbonHead[][] = [];
  for (const head of ribbon) {
    const last = groups[groups.length - 1];
    const chainable = head.chain && head.members.length === 0;
    if (
      chainable
      && last
      && last.every((item) => item.chain && item.members.length === 0)
    ) {
      last.push(head);
    } else {
      groups.push([head]);
    }
  }

  return (
    <div className="quick-look-ribbon" aria-label={t("quickLook.ribbon")} role="group">
      {groups.map((group) => (
        <div className="quick-look-ribbon__group" key={group[0].key}>
          {group.map((head, index) => (
            // An arrow leads its chip and never trails one (ADR-0087,
            // Phase 11). It used to be a flex item of its own, so a chain that
            // wrapped left the arrow dangling at the end of a row with the head
            // it pointed at alone on the next. Joined to the following chip it
            // wraps with it: a wrapped row starts with "→" and no row ends
            // with one.
            //
            // Each chip is handed the active key only where it names that head
            // or one of its members, so a memoised chip re-renders on its own
            // crossing rather than on every crossing in the picture.
            index === 0
              ? <RibbonHeadChip key={head.key} head={head} hoverKey={withinHead(hoverKey, head)} />
              : (
                <span className="quick-look-ribbon__link" key={head.key}>
                  <span className="quick-look-ribbon__arrow" aria-hidden="true">
                    {t("quickLook.chainArrow")}
                  </span>
                  <RibbonHeadChip head={head} hoverKey={withinHead(hoverKey, head)} />
                </span>
              )
          ))}
        </div>
      ))}
    </div>
  );
}

/**
 * One head as its chip and, after it, its members. Exported so a picture that
 * lays the same heads out as a tree (Paimon's lineage, ADR-0128) draws the very
 * same chips, keys and bars; `between` is what such a layout puts between the
 * head and its members, and the ribbon itself puts nothing there.
 *
 * Memoised, because the lineage sits beside a matrix and subscribes to the
 * IMMEDIATE pointer (ADR-0129): without this, every cell the pointer crossed
 * re-rendered every chip of every branch. The props that make that work are the
 * caller's to keep stable — a narrowed `hoverKey` (`withinHead`) and one
 * `between` element rather than a fresh one per render.
 */
export const RibbonHeadChip = memo(function RibbonHeadChip({
  head,
  hoverKey,
  between,
  destinations,
}: {
  head: QuickLookRibbonHead;
  hoverKey: string | null;
  between?: ReactNode;
  /** Clickable keys; a custom label names a collection rather than a detail. */
  destinations?: ReadonlyMap<string, string | null>;
}) {
  const { t, formats } = useI18n();
  const key = ribbonNodeKey(head);
  // Bytes within this head, never across the ribbon: a Delta commit measured
  // against a checkpoint would draw as nothing, and the reading being made here
  // is which member of THIS head is the heavy one.
  const widest = head.members.reduce((top, member) => Math.max(top, member.bytes), 0);
  return (
    <>
      <button
        type="button"
        className={cx("quick-look-chip", hoverKey === key && "is-hover", destinations?.has(key) && "is-drill")}
        data-node={key}
        aria-label={destinations?.has(key)
          ? destinations.get(key) ?? t("quickLook.drill", { label: head.label })
          : undefined}
        title={destinations?.get(key) ?? head.label}
      >
        <span className="quick-look-chip__title">
          <WorkbenchIcon name={RIBBON_HEAD_ICON[head.kind]} />
          {/* Verbatim evidence: a manifest's own file name, never translated.
            * The kind is the translated word, and it is the chip's kind mark. */}
          {head.label}
          {destinations?.has(key) && <WorkbenchIcon name="navigate" />}
        </span>
        <span className="quick-look-chip__sub">
          {head.lead === null
            ? formats.bytes(head.bytes)
            : t("quickLook.chipSubtitle", {
                lead: head.lead,
                bytes: formats.bytes(head.bytes),
              })}
        </span>
      </button>
      {head.members.length > 0 && between}
      {head.members.length > 0 && (
        <span className="quick-look-ribbon__members">
          {head.members.map((member) => (
            <RibbonMemberChip
              key={member.key}
              head={head}
              member={member}
              widest={widest}
              // A boolean rather than the key: a member chip reads nothing else
              // out of it, and a boolean is what lets the memo hold when the
              // crossing was one of its siblings.
              hovered={hoverKey === ribbonMemberNodeKey(head, member)}
              opens={destinations?.has(ribbonMemberNodeKey(head, member))}
            />
          ))}
        </span>
      )}
    </>
  );
});

const RibbonMemberChip = memo(function RibbonMemberChip({
  head,
  member,
  widest,
  hovered,
  opens,
}: {
  head: QuickLookRibbonHead;
  member: QuickLookRibbonMember;
  widest: number;
  hovered: boolean;
  opens?: boolean;
}) {
  const { t, formats } = useI18n();
  const key = ribbonMemberNodeKey(head, member);
  const folded = member.folded;
  return (
    <button
      type="button"
      className={cx(
        "quick-look-chip",
        "is-compact",
        folded !== null && "is-range",
        hovered && "is-hover",
        opens && "is-drill",
      )}
      data-node={key}
      aria-label={opens ? t("quickLook.drill", { label: member.label }) : undefined}
      title={
        folded === null
          ? member.label
          : t("quickLook.ribbonFolded", { count: formats.number(folded) })
      }
    >
      <span className="quick-look-chip__title">
        {/* The member's own lead reading — "29 entries", "v512",
          * "deltacommit" — as the source wrote it. */}
        {member.lead}
        {opens && <WorkbenchIcon name="navigate" />}
        {folded !== null && (
          <span className="quick-look-chip__fold">
            {t("quickLook.ribbonFoldedCount", { count: formats.number(folded) })}
          </span>
        )}
      </span>
      <span className="quick-look-chip__sub">{formats.bytes(member.bytes)}</span>
      <span className="quick-look-chip__bar" aria-hidden="true">
        <i style={{ width: `${(share(member.bytes, widest) * 100).toFixed(2)}%` }} />
      </span>
    </button>
  );
});

/**
 * A head's kind as a mark. The icon is the format's own vocabulary rendered
 * through the shared adapter, so no ribbon draws a glyph of its own.
 */
const RIBBON_HEAD_ICON: Record<QuickLookRibbonHead["kind"], WorkbenchIconName> = {
  snapshot: "snapshot",
  schema: "schema",
  manifestList: "manifest",
  indexManifest: "range",
  footer: "evidence",
  columnIndex: "range",
  offsetIndex: "range",
  bloomFilters: "filter",
  postscript: "evidence",
  fileFooter: "evidence",
  stripeStatistics: "manifest",
  stripeFooters: "manifest",
  header: "manifest",
  writerSchema: "schema",
  tableMetadata: "snapshot",
  manifestGroup: "manifest",
  pointer: "navigate",
  checkpointGroup: "manifest",
  commitGroup: "manifest",
  properties: "settings",
  timeline: "snapshot",
  metadataTable: "dataFile",
};
