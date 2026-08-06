import { Fragment, type ReactNode } from "react";

export function DefinitionRows({ rows }: { rows: Array<[string, ReactNode]> }) {
  return (
    <dl className="definition-rows">
      {rows.map(([term, value]) => (
        <Fragment key={term}>
          <dt>{term}</dt>
          <dd>{value}</dd>
        </Fragment>
      ))}
    </dl>
  );
}
