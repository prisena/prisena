// PROTOTYPE / THROWAWAY. The shared vocabulary of the unified grammar: tone
// marks, coverage and provenance chips, and the five section-body renderers.
// The three variants deliberately share THIS (it is the language under test)
// while each owns its page composition, section shell, and navigation.

import type { CSSProperties, ReactNode } from "react";
import { WorkbenchIcon } from "../../src/components/primitives/WorkbenchIcon";
import {
  coverageLabel,
  coverageState,
  PROVENANCE_LABEL,
  type Claim,
  type Coverage,
  type Fact,
  type FieldNode,
  type PageNode,
  type Provenance,
  type SectionBody,
  type Tone,
} from "./evidenceModel";

export function toneClass(tone: Tone): string {
  return `ump-tone-${tone}`;
}

export function CoverageChip({ coverage }: { coverage: Coverage }) {
  return (
    <span className={`ump-chip ump-chip--coverage is-${coverageState(coverage)}`}>
      {coverageLabel(coverage)}
    </span>
  );
}

export function ProvenanceChip({ provenance }: { provenance: Provenance }) {
  return (
    <span className="ump-chip ump-chip--provenance">
      {PROVENANCE_LABEL[provenance]}
    </span>
  );
}

export function ClaimStrip({
  claims,
  onDrill,
  compact = false,
}: {
  claims: Claim[];
  onDrill(pageId: string): void;
  compact?: boolean;
}) {
  return (
    <div className={`ump-claims${compact ? " is-compact" : ""}`} role="list">
      {claims.map((claim) => {
        const body = (
          <>
            <span className={`ump-claims__icon ${toneClass(claim.tone)}`} aria-hidden="true">
              <WorkbenchIcon name={claim.icon} />
            </span>
            <span className="ump-claims__text">
              <span className="ump-claims__label">{claim.label}</span>
              <strong className="ump-claims__value">{claim.value}</strong>
              {claim.of ? <span className="ump-claims__of">{claim.of}</span> : null}
            </span>
            {claim.drill ? (
              <span className="ump-claims__chevron" aria-hidden="true">
                <WorkbenchIcon name="chevron" />
              </span>
            ) : null}
          </>
        );
        return claim.drill ? (
          <button
            key={claim.id}
            type="button"
            role="listitem"
            className="ump-claims__cell is-drill"
            onClick={() => onDrill(claim.drill!)}
          >
            {body}
          </button>
        ) : (
          <span key={claim.id} role="listitem" className="ump-claims__cell">
            {body}
          </span>
        );
      })}
    </div>
  );
}

function FactValue({ fact }: { fact: Fact }) {
  switch (fact.kind) {
    case "code":
      return <code className="ump-fact__code">{fact.value}</code>;
    case "status-ok":
      return (
        <span className="ump-fact__status is-ok">
          <WorkbenchIcon name="check" /> {fact.value}
        </span>
      );
    case "status-warn":
      return (
        <span className="ump-fact__status is-warn">
          <WorkbenchIcon name="error" /> {fact.value}
        </span>
      );
    case "missing":
      return <span className="ump-fact__missing">{fact.value}</span>;
    default:
      return <span>{fact.value}</span>;
  }
}

export function FactsBody({ groups }: { groups: { title?: string; facts: Fact[] }[] }) {
  if (groups.length === 0) return null;
  return (
    <div className="ump-facts">
      {groups.map((group, index) => (
        <dl key={group.title ?? index} className="ump-facts__group">
          {group.title ? <div className="ump-facts__group-title">{group.title}</div> : null}
          {group.facts.map((fact) => (
            <div key={fact.term} className={`ump-fact is-rank-${fact.rank ?? "support"}`}>
              <dt>{fact.term}</dt>
              <dd>
                <FactValue fact={fact} />
                {fact.magnitude ? (
                  <span className="ump-fact__magnitude" aria-hidden="true">
                    <i style={{ width: `${Math.min(100, (fact.magnitude.value / fact.magnitude.of) * 100)}%` }} />
                  </span>
                ) : null}
              </dd>
            </div>
          ))}
        </dl>
      ))}
    </div>
  );
}

export function CollectionBody({
  body,
  onDrill,
  dense = false,
}: {
  body: Extract<SectionBody, { kind: "collection" }>;
  onDrill(pageId: string): void;
  dense?: boolean;
}) {
  return (
    <table className={`ump-collection${dense ? " is-dense" : ""}`}>
      <thead>
        <tr>
          {body.columns.map((column) => (
            <th key={column.key} className={column.align === "right" ? "is-right" : undefined}>
              {column.label}
            </th>
          ))}
          <th className="ump-collection__drill-head" aria-label="Open" />
        </tr>
      </thead>
      <tbody>
        {body.rows.map((row) => (
          <tr key={row.id} className={row.state ? `is-${row.state}` : undefined}>
            {row.cells.map((cell, index) => (
              <td
                key={body.columns[index]?.key ?? index}
                className={body.columns[index]?.align === "right" ? "is-right" : undefined}
              >
                {cell}
              </td>
            ))}
            <td className="ump-collection__drill">
              {row.drill ? (
                <button type="button" onClick={() => onDrill(row.drill!)} aria-label="Open detail">
                  <WorkbenchIcon name="chevron" />
                </button>
              ) : null}
            </td>
          </tr>
        ))}
      </tbody>
    </table>
  );
}

function FieldRow({ field, depth }: { field: FieldNode; depth: number }) {
  return (
    <>
      <div className="ump-field" style={{ "--ump-field-depth": depth } as CSSProperties}>
        <span className="ump-field__name">
          {field.children ? <WorkbenchIcon name="chevronDown" /> : null}
          {field.name}
        </span>
        <code className="ump-field__type">{field.type}</code>
        <span className="ump-field__marks">
          {(field.marks ?? []).map((mark) => (
            <em key={mark}>{mark}</em>
          ))}
          {field.detail ? <span className="ump-field__detail">{field.detail}</span> : null}
        </span>
      </div>
      {(field.children ?? []).map((child) => (
        <FieldRow key={child.name} field={child} depth={depth + 1} />
      ))}
    </>
  );
}

export function FieldsBody({ fields }: { fields: FieldNode[] }) {
  return (
    <div className="ump-fields">
      {fields.map((field) => (
        <FieldRow key={field.name} field={field} depth={0} />
      ))}
    </div>
  );
}

export function BytesBody({ hex }: { hex: string }) {
  return <pre className="ump-bytes">{hex}</pre>;
}

export function RawBody({
  body,
}: {
  body: Extract<SectionBody, { kind: "raw" }>;
}) {
  return (
    <div className="ump-raw">
      <div className="ump-raw__authority">
        <span className={`ump-chip ump-chip--authority is-${body.authority}`}>
          {body.authority === "authoritative" ? "authoritative source text" : "derived rendering"}
        </span>
        <span className="ump-raw__language">{body.language.toUpperCase()}</span>
      </div>
      <pre className="ump-raw__text">{body.text}</pre>
    </div>
  );
}

/** Dispatch a section body through the shared vocabulary. */
export function SectionBodyView({
  body,
  onDrill,
  dense = false,
}: {
  body: SectionBody;
  onDrill(pageId: string): void;
  dense?: boolean;
}) {
  switch (body.kind) {
    case "facts":
      return <FactsBody groups={body.groups} />;
    case "collection":
      return <CollectionBody body={body} onDrill={onDrill} dense={dense} />;
    case "fields":
      return <FieldsBody fields={body.fields} />;
    case "bytes":
      return <BytesBody hex={body.hex} />;
    case "raw":
      return <RawBody body={body} />;
  }
}

export function BoundaryStrip({ page }: { page: PageNode }): ReactNode {
  if (!page.boundary) return null;
  return (
    <footer className="ump-boundary">
      <div className="ump-boundary__title">
        <WorkbenchIcon name="evidence" />
        <span>Boundary account</span>
        <span className="ump-chip ump-chip--provenance">observed read</span>
      </div>
      {page.boundary.reads?.length ? (
        <FactsBody groups={[{ facts: page.boundary.reads }]} />
      ) : null}
      {page.boundary.warnings.map((warning) => (
        <p key={warning} className="ump-boundary__warning" role="note">
          <WorkbenchIcon name="error" />
          {warning}
        </p>
      ))}
    </footer>
  );
}
