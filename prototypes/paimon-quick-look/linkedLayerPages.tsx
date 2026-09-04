// PROTOTYPE / THROWAWAY. What each layer page holds when the picture is the
// address: the subject's claims, its facts, and one ledger of its children —
// the same children the picture's next row draws, hover-linked to it, each
// row a drill to its own page. Composed for any target; demonstrated on
// Parquet. Browser Mock only.

import type { Formatters } from "../../src/format";
import type { AccountClaim, AccountCoverage } from "../../src/components/primitives/accountEvidence";
import type { EvidenceRow } from "../../src/components/primitives/structureEvidence";
import type { WorkbenchIconName } from "../../src/components/primitives/WorkbenchIcon";
import { cx } from "../../src/shared/classNames";
import { loadOf } from "./quickLookModel";
import type { LakeNode, LakeTable } from "./lakeModel";
import { plural } from "./LakeIcicle";
import type { LakeControls } from "./LakeIcicle";
import { crumbLabel, pathTo, subjectIcon, subjectTone, type RoutePath, type SubjectTone } from "./linkedRoute";

export interface LayerPage {
  claims: AccountClaim[];
  /** Null on the root page, whose subject is the identity band. */
  subject: { kind: string; name: string; address: string; tone: SubjectTone; icon: WorkbenchIconName } | null;
  quickLookTitle: string;
  quickLookCoverage: AccountCoverage;
  factsTitle: string;
  factsRows: EvidenceRow[];
  shapeTitle: string | null;
  shapeRows: EvidenceRow[];
  childrenTitle: string | null;
  boundaryScope: string;
}

/**
 * Facts as ledger rows, first-stated wins. A node's own facts may already
 * carry a reading the page appends after them — a Row group declares "Rows"
 * itself — and the ledger keys its rows by term, so a repeat would render
 * twice and warn.
 */
function textRows(facts: ReadonlyArray<[string, string]>): EvidenceRow[] {
  const seen = new Set<string>();
  const unique = facts.filter(([term]) => {
    if (seen.has(term)) return false;
    seen.add(term);
    return true;
  });
  return unique.map(([term, value], index) => ({
    term,
    value: { kind: "text", value },
    rank: index < 2 ? "lead" : index === unique.length - 1 ? "trace" : "support",
  }));
}

export function layerPage(table: LakeTable, nodes: LakeNode[], formats: Formatters): LayerPage {
  const depth = nodes.length - 1;
  const node = nodes[depth];
  const leafWord = plural(table.leafKind);
  const childKind = node.children[0]?.kind ?? null;
  const address = nodes.slice(1).map(crumbLabel).join(" › ");

  if (depth === 0) {
    return {
      claims: [
        {
          id: "records",
          icon: "results",
          tone: "data",
          label: table.recordWord,
          value: formats.compact(node.records),
          of: `${formats.number(node.records)} declared by this file`,
        },
        {
          id: "revision",
          icon: "snapshot",
          tone: "snapshot",
          label: table.revisionKind,
          value: table.revisionValue,
          of: table.revision,
        },
        {
          id: "leaves",
          icon: "dataFile",
          tone: "data-file",
          label: leafWord,
          value: formats.compact(node.fileCount),
          of: `${formats.bytes(node.bytes)} in ${formats.number(node.fileCount)} ${leafWord.toLowerCase()}`,
        },
        {
          id: "metadata",
          icon: "manifest",
          tone: "manifest",
          label: "Metadata artifacts",
          value: formats.compact(table.metadata.load.fileCount),
          of: `${formats.bytes(table.metadata.load.bytes)} across ${formats.number(table.metadata.load.fileCount)} artifacts`,
        },
      ],
      subject: null,
      quickLookTitle: "Quick look",
      quickLookCoverage: { kind: "complete", retained: node.fileCount },
      factsTitle: table.identityTitle,
      factsRows: textRows(table.facts),
      shapeTitle: "File shape",
      shapeRows: textRows(table.shape),
      childrenTitle: childKind ? plural(childKind) : null,
      boundaryScope: `${table.name} · ${table.revision}`,
    };
  }

  const parent = nodes[depth - 1];
  const share = parent.bytes > 0 ? (node.bytes / parent.bytes) * 100 : 0;
  const parentWord = depth === 1 ? "file" : parent.kind.toLowerCase();
  return {
    claims: [
      {
        id: "records",
        icon: "results",
        tone: "data",
        label: table.recordWord,
        value: node.records > 0 ? formats.compact(node.records) : "—",
        of: node.records > 0
          ? `${formats.number(node.records)} declared by this ${node.kind.toLowerCase()}`
          : `a ${node.kind.toLowerCase()} declares no ${table.recordWord.toLowerCase()} of its own`,
      },
      {
        id: "bytes",
        icon: "evidence",
        tone: "file",
        label: "Bytes",
        value: formats.bytes(node.bytes),
        of: `${formats.decimal(share, 1)}% of the ${parentWord}'s ${formats.bytes(parent.bytes)}`,
      },
      {
        id: "leaves",
        icon: subjectIcon(childKind ?? table.leafKind),
        tone: "data-file",
        label: childKind ? plural(childKind) : leafWord,
        value: childKind ? formats.compact(node.children.length) : formats.compact(node.fileCount),
        of: childKind
          ? `${formats.number(node.children.length)} ${plural(childKind).toLowerCase()} · ${formats.number(node.fileCount)} ${leafWord.toLowerCase()} beneath`
          : "the deepest addressable unit",
      },
      {
        id: "where",
        icon: subjectIcon(parent.kind),
        tone: "row-group",
        label: "Inside",
        value: depth === 1 ? table.name : crumbLabel(parent),
        of: address,
      },
    ],
    subject: {
      kind: node.kind,
      name: crumbLabel(node),
      address: `${table.name} › ${address}`,
      tone: subjectTone(node.kind),
      icon: subjectIcon(node.kind),
    },
    quickLookTitle: `Quick look · ${crumbLabel(node)}`,
    quickLookCoverage: { kind: "complete", retained: node.fileCount },
    factsTitle: node.kind,
    factsRows: textRows([
      ...node.facts,
      ["Bytes", formats.bytes(node.bytes)],
      [table.recordWord, node.records > 0 ? formats.number(node.records) : "not declared at this layer"],
      ["Share of parent", `${formats.decimal(share, 1)}%`],
      ...(node.marks.length ? [["Marks", node.marks.join(" · ")] as [string, string]] : []),
    ]),
    shapeTitle: null,
    shapeRows: [],
    childrenTitle: childKind ? plural(childKind) : null,
    boundaryScope: `${table.name} › ${address}`,
  };
}

/**
 * The page's own listing of what the picture's next row draws. Its rows and
 * the picture's nodes share ids, so a hover on either lights both.
 */
export function ChildrenLedger({
  table,
  parent,
  controls,
  formats,
  hoverId,
  onHover,
  onNavigate,
}: {
  table: LakeTable;
  parent: LakeNode;
  controls: LakeControls;
  formats: Formatters;
  hoverId: string | null;
  onHover(id: string | null): void;
  onNavigate(path: RoutePath): void;
}) {
  const { metric } = controls;
  const whole = loadOf(parent, metric);
  const leafWord = plural(table.leafKind);
  return (
    <div className="pql-ledger-scroll">
      <table className="pql-ledger">
        <colgroup>
          <col />
          <col className="pql-ledger__col-number" />
          <col className="pql-ledger__col-number" />
          <col className="pql-ledger__col-number" />
          <col className="pql-ledger__col-share" />
          <col className="pql-ledger__col-drill" />
        </colgroup>
        <thead>
          <tr>
            <th scope="col">Node</th>
            <th scope="col" className="is-number">Bytes</th>
            <th scope="col" className="is-number">{table.recordWord}</th>
            <th scope="col" className="is-number">{leafWord}</th>
            <th scope="col" className="pql-ledger__share">Share of parent</th>
            <th scope="col" />
          </tr>
        </thead>
        <tbody>
          {parent.children.map((child) => {
            const share = whole > 0 ? loadOf(child, metric) / whole : null;
            return (
              <tr
                key={child.id}
                className={cx("pql-ledger__row", "is-live", hoverId === child.id && "is-hover")}
                data-node={child.id}
                onMouseEnter={() => onHover(child.id)}
                onMouseLeave={() => onHover(null)}
                onClick={() => {
                  const path = pathTo(table.root, child.id);
                  if (path) onNavigate(path);
                }}
              >
                <td>
                  <div className="pql-ledger__name">
                    <button type="button" className="pql-ledger__title" title={child.name}>
                      {crumbLabel(child)}
                    </button>
                    <span className="pql-ledger__kind">
                      {child.facts.slice(0, 2).map(([, value]) => value).join(" · ")}
                      {child.marks.length ? ` · ${child.marks.join(" · ")}` : ""}
                    </span>
                  </div>
                </td>
                <td className="is-number">{formats.bytes(child.bytes)}</td>
                <td className="is-number">{child.records > 0 ? formats.number(child.records) : "—"}</td>
                <td className="is-number">{formats.number(child.fileCount)}</td>
                <td className="pql-ledger__share">
                  {share !== null && (
                    <>
                      <span className="pql-share" style={{ "--share": `${Math.min(100, share * 100)}%` } as React.CSSProperties} aria-hidden="true">
                        <i />
                      </span>
                      <small>{formats.decimal(share * 100, 1)}%</small>
                    </>
                  )}
                </td>
                <td className="pql-ledger__drill" aria-hidden="true">›</td>
              </tr>
            );
          })}
        </tbody>
      </table>
    </div>
  );
}
