import type { ReactNode } from "react";
import { cx } from "../../shared/classNames";

export type PlanEvidenceProvenance =
  | "authoritative"
  | "derived"
  | "mock"
  | "native"
  | "legacy";

export type PlanEvidenceCompleteness = "complete" | "truncated";

export function PlanEvidenceBadge({
  children,
  provenance,
  completeness,
}: {
  children: ReactNode;
  provenance?: PlanEvidenceProvenance;
  completeness?: PlanEvidenceCompleteness;
}) {
  return (
    <span
      className={cx(
        "plan-evidence-badge",
        provenance && `plan-evidence-badge--${provenance}`,
        completeness && `plan-evidence-badge--${completeness}`,
      )}
    >
      <i />
      {children}
    </span>
  );
}
