// PROTOTYPE / THROWAWAY. The metadata side as a facet with its own scale —
// the bars the owner remembered from the icicle — shared by every picture
// that draws the data side. Heads are equal width because they are structure,
// not size; members split their head by bytes and are coloured by bytes among
// all members, which has nothing to do with the data scale beneath it.

import { useMemo } from "react";
import type { Formatters } from "../../src/format";
import { cx } from "../../src/shared/classNames";
import { binChildren, type LakeNode, type LakeTable } from "./lakeModel";
import { fillAt, type FillColor } from "./lakePalettes";
import type { LoadScale } from "./quickLookModel";

export interface FacetEntry {
  head: LakeNode;
  /** Members, folded into ranges past the icicle's row limit. */
  members: LakeNode[];
}

export function metadataEntries(table: LakeTable): FacetEntry[] {
  return table.metadata.heads.map((head) => ({
    head: head.node,
    members: binChildren({ ...head.node, children: head.members }),
  }));
}

/** Every head and member by id, for whichever picture's hover map hosts them. */
export function metadataSubjects(table: LakeTable): Map<string, LakeNode> {
  const map = new Map<string, LakeNode>();
  for (const entry of metadataEntries(table)) {
    map.set(entry.head.id, entry.head);
    for (const member of entry.members) map.set(member.id, member);
  }
  return map;
}

export function MetadataFacet({
  table,
  lut,
  scale,
  selectedId,
  formats,
}: {
  table: LakeTable;
  lut: readonly FillColor[];
  scale: LoadScale;
  selectedId: string | null;
  formats: Formatters;
}) {
  const entries = useMemo(() => metadataEntries(table), [table]);
  let memberMax = 0;
  for (const entry of entries) {
    for (const member of entry.members) memberMax = Math.max(memberMax, member.bytes);
  }
  const fillOf = (node: LakeNode): FillColor | null => {
    if (node.bytes <= 0 || memberMax <= 0) return null;
    let t = Math.min(1, node.bytes / memberMax);
    if (scale === "sqrt") t = Math.sqrt(t);
    return fillAt(lut, t);
  };
  if (entries.length === 0) return null;

  return (
    <div className="pql-ic-meta">
      <p className="pql-caption">
        Metadata · {formats.bytes(table.metadata.load.bytes)} in{" "}
        {formats.number(table.metadata.load.fileCount)} artifacts. Heads are equal width
        (structure, not size); members split their head by bytes and are coloured by
        bytes among all members — a scale of its own, not the data scale.
      </p>
      <div
        className="pql-ic-meta__row"
        style={{ gridTemplateColumns: `repeat(${entries.length}, minmax(0, 1fr))` }}
      >
        {entries.map(({ head, members }) => {
          const total = members.reduce((sum, member) => sum + member.bytes, 0);
          let cursor = 0;
          return (
            <div key={head.id} className="pql-ic-meta__artifact">
              <button
                type="button"
                className={cx("pql-ic-meta__head", selectedId === head.id && "is-selected")}
                data-node={head.id}
                title={head.name}
              >
                <span>{head.label}</span>
                <small>{formats.bytes(head.bytes)}</small>
              </button>
              <div className="pql-ic-meta__members">
                {members.map((member) => {
                  const w = total > 0 ? (member.bytes / total) * 100 : 0;
                  const x = cursor;
                  cursor += w;
                  const fill = fillOf(member);
                  return (
                    <button
                      key={member.id}
                      type="button"
                      className={cx(
                        "pql-ic-node",
                        member.bin && "is-bin",
                        !fill && "is-empty",
                        selectedId === member.id && "is-selected",
                      )}
                      data-node={member.id}
                      style={{
                        left: `${x}%`,
                        width: `calc(${w}% - 1px)`,
                        top: 0,
                        background: fill?.background,
                        color: fill?.ink,
                      }}
                      title={member.name}
                    />
                  );
                })}
              </div>
            </div>
          );
        })}
      </div>
    </div>
  );
}
