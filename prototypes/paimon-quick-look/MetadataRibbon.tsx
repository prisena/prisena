// PROTOTYPE / THROWAWAY. Round one's metadata lineage ribbon, generalised to
// every target kind and put back above the matrix, where the owner remembered
// it: one chip per head (snapshot, schema, a manifest list, a checkpoint
// group…), its members as small chips that lead with their own reading —
// "29 entries", "v512", "deltacommit" — and carry a bar of their bytes against
// the largest member of the same head. Memberless heads that follow each other
// are joined with an arrow, the way a snapshot points at its schema.
//
// The bar is a size reading within one head, deliberately not the data ramp:
// metadata is three orders of magnitude under the data and never shares its
// scale. Browser Mock only.

import { Fragment } from "react";
import type { Formatters } from "../../src/format";
import { WorkbenchIcon, type WorkbenchIconName } from "../../src/components/primitives/WorkbenchIcon";
import { cx } from "../../src/shared/classNames";
import { sumLoad } from "./quickLookModel";
import type { LakeNode, LakeTable } from "./lakeModel";

/** More member chips than this fold into ranges, so a Delta log of thousands of commits stays one line. */
const CHIP_LIMIT = 12;

export interface RibbonEntry {
  head: LakeNode;
  members: LakeNode[];
}

function foldMembers(head: LakeNode, members: LakeNode[]): LakeNode[] {
  if (members.length <= CHIP_LIMIT) return members;
  const size = Math.ceil(members.length / CHIP_LIMIT);
  const out: LakeNode[] = [];
  for (let start = 0; start < members.length; start += size) {
    const slice = members.slice(start, start + size);
    const first = slice[0];
    const last = slice[slice.length - 1];
    out.push({
      id: `${head.id}/chip:${start}`,
      kind: `${first.kind} range`,
      label: `×${slice.length}`,
      short: `×${slice.length}`,
      name: `${first.label} → ${last.label}`,
      facts: [
        ["Range", `${first.label} → ${last.label}`],
        ["Members", String(slice.length)],
      ],
      marks: ["range"],
      children: slice,
      bin: { count: slice.length, first: first.label, last: last.label },
      ...sumLoad(slice),
    });
  }
  return out;
}

export function ribbonEntries(table: LakeTable): RibbonEntry[] {
  return table.metadata.heads.map((head) => ({
    head: head.node,
    members: foldMembers(head.node, head.members),
  }));
}

/** Every head and chip by id, for the picture's hover map. */
export function ribbonSubjects(table: LakeTable): Map<string, LakeNode> {
  const map = new Map<string, LakeNode>();
  for (const entry of ribbonEntries(table)) {
    map.set(entry.head.id, entry.head);
    for (const member of entry.members) map.set(member.id, member);
  }
  return map;
}

function fact(node: LakeNode, term: string): string | undefined {
  return node.facts.find(([name]) => name === term)?.[1];
}

/** The one reading a member chip leads with, in the format's own terms. */
function brief(node: LakeNode): string {
  if (node.bin) return `×${node.bin.count}`;
  switch (node.kind) {
    case "Manifest":
    case "Data manifest":
    case "Delete manifest":
      return `${fact(node, "Entries") ?? "?"} entries`;
    case "Commit":
      return `v${fact(node, "Version") ?? "?"}`;
    case "Checkpoint":
      return `v${fact(node, "Version") ?? "?"} checkpoint`;
    case "Instant":
      return fact(node, "Action") ?? node.label;
    case "Index file":
      return `${fact(node, "Deleted rows") ?? "?"} rows`;
    case "Column index page":
    case "Offset index page":
    case "Bloom filter":
      return fact(node, "Column") ?? node.label;
    case "Stripe footer":
      return `stripe ${fact(node, "Stripe") ?? "?"}`;
    case "Metadata table file":
      return fact(node, "Role") ?? node.label;
    default:
      return node.label;
  }
}

/** Bytes, unless the member also deleted something — then the +added −deleted delta is the reading, as round one showed it. */
function memberSubtitle(node: LakeNode, formats: Formatters): string {
  const delta = fact(node, "Added / deleted");
  return delta && !delta.endsWith("−0") ? delta : formats.bytes(node.bytes);
}

function plural(word: string): string {
  return `${word}s`;
}

/** "base list · 6" → "base list": the count moves to the subtitle with the bytes. */
function headTitle(head: LakeNode, members: readonly LakeNode[]): string {
  return members.length ? head.label.replace(/ · [\d,]+$/, "") : head.label;
}

function headSubtitle(head: LakeNode, members: readonly LakeNode[], formats: Formatters): string {
  if (members.length) {
    const count = members.reduce((sum, member) => sum + (member.bin?.count ?? 1), 0);
    const kind = (members[0].children[0] ?? members[0]).kind;
    return `${count} ${plural(kind).toLowerCase()} · ${formats.bytes(head.bytes)}`;
  }
  // "9" alone says nothing; "9 fields" is the reading. A word ("COMPACT") stands by itself.
  const [term, value] = head.facts[0] ?? [];
  const lead = value === undefined
    ? null
    : /^[\d,]+$/.test(value) ? `${value} ${term.toLowerCase()}` : value;
  return lead ? `${lead} · ${formats.bytes(head.bytes)}` : formats.bytes(head.bytes);
}

const HEAD_ICONS: Record<string, WorkbenchIconName> = {
  Snapshot: "snapshot",
  Schema: "schema",
  "Table metadata": "snapshot",
  "Manifest list": "manifest",
  "Manifest group": "manifest",
  "Index manifest": "range",
  Pointer: "navigate",
  "Checkpoint group": "manifest",
  "Commit group": "manifest",
  Properties: "settings",
  Timeline: "snapshot",
  "Metadata table": "dataFile",
  Footer: "evidence",
  "Column index": "range",
  "Offset index": "range",
  "Bloom filters": "range",
  Postscript: "evidence",
  "File footer": "evidence",
  Metadata: "evidence",
  "Stripe footers": "manifest",
  Header: "manifest",
};

function Chip({
  node,
  icon,
  title,
  subtitle,
  bar,
  compact = false,
  selected = false,
}: {
  node: LakeNode;
  icon?: WorkbenchIconName;
  title: string;
  subtitle?: string;
  bar?: number;
  compact?: boolean;
  selected?: boolean;
}) {
  return (
    <button
      type="button"
      className={cx("pql-chip", compact && "is-compact", selected && "is-selected")}
      data-node={node.id}
      title={node.name}
    >
      <span className="pql-chip__title">
        {icon && <WorkbenchIcon name={icon} />}
        {title}
      </span>
      {subtitle && <span className="pql-chip__sub">{subtitle}</span>}
      {bar !== undefined && (
        <span className="pql-chip__bar" aria-hidden="true">
          <i style={{ width: `${Math.max(4, bar * 100)}%` }} />
        </span>
      )}
    </button>
  );
}

export function MetadataRibbon({
  table,
  selectedId,
  formats,
}: {
  table: LakeTable;
  selectedId: string | null;
  formats: Formatters;
}) {
  const entries = ribbonEntries(table);
  if (entries.length === 0) return null;
  // Memberless heads that follow each other read as a chain, so they share a
  // group joined by arrows; a head with members is a group of its own.
  const groups: RibbonEntry[][] = [];
  for (const entry of entries) {
    const last = groups[groups.length - 1];
    if (!entry.members.length && last && last.every((item) => !item.members.length)) last.push(entry);
    else groups.push([entry]);
  }
  return (
    <div className="pql-ribbon" aria-label="Metadata lineage">
      {groups.map((group, groupIndex) => (
        <div className="pql-ribbon__group" key={groupIndex}>
          {group.map((entry, index) => {
            const max = entry.members.reduce((top, member) => Math.max(top, member.bytes), 0);
            return (
              <Fragment key={entry.head.id}>
                {index > 0 && <span className="pql-ribbon__arrow" aria-hidden="true">→</span>}
                <Chip
                  node={entry.head}
                  icon={HEAD_ICONS[entry.head.kind] ?? "manifest"}
                  title={headTitle(entry.head, entry.members)}
                  subtitle={headSubtitle(entry.head, entry.members, formats)}
                  selected={selectedId === entry.head.id}
                />
                {entry.members.length > 0 && (
                  <span className="pql-ribbon__members">
                    {entry.members.map((member) => (
                      <Chip
                        key={member.id}
                        node={member}
                        compact
                        title={brief(member)}
                        subtitle={memberSubtitle(member, formats)}
                        bar={max > 0 ? member.bytes / max : 0}
                        selected={selectedId === member.id}
                      />
                    ))}
                  </span>
                )}
              </Fragment>
            );
          })}
        </div>
      ))}
    </div>
  );
}
