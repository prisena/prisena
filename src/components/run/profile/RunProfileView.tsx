import type { RunMetricsEvidence, RunProfileDisclosure, RunProfilePart } from "../../../types";
import { ProfileObservations } from "./ProfileObservations";
import { ProfileOperators } from "./ProfileOperators";
import { runProfileModel } from "./profileModel";
import type { ProfilePageState } from "./profileState";

/**
 * A Run's Profile (#655), one of its two views at a time — Operators, the
 * way in, or Observations, every observation in one table — over the Run's
 * delivered metrics. Which one is the Run page's address; how each of its
 * two lists folds is the Run Tab's own state; the rest is the page's.
 */
export function RunProfileView({
  metrics, part, selectedInstance, onSelectInstance, onShowInPlan, drawnInstance,
  disclosure, onDisclosure, page, onPage,
}: {
  metrics: RunMetricsEvidence;
  part: RunProfilePart;
  /** The operator Plan or the reader chose; `null` reads the hottest one (#655 Q7). */
  selectedInstance: number | null;
  onSelectInstance(instance: number): void;
  onShowInPlan: ((instance: number) => void) | null;
  drawnInstance(instance: number): boolean;
  disclosure: RunProfileDisclosure;
  onDisclosure(next: RunProfileDisclosure): void;
  page: ProfilePageState;
  onPage(next: (current: ProfilePageState) => ProfilePageState): void;
}) {
  const model = runProfileModel(metrics);
  if (part === "observations") {
    return (
      <ProfileObservations model={model} disclosure={disclosure.table}
        onDisclosure={(table) => onDisclosure({ ...disclosure, table })} page={page} onPage={onPage} />
    );
  }
  const chosen = selectedInstance !== null && selectedInstance < model.operatorCount ? selectedInstance : null;
  return (
    <ProfileOperators
      model={model}
      selected={chosen ?? model.hottest ?? 0}
      onSelect={onSelectInstance}
      onShowInPlan={onShowInPlan}
      drawn={drawnInstance}
      disclosure={disclosure.inspector}
      onDisclosure={(inspector) => onDisclosure({ ...disclosure, inspector })}
      page={page}
      onPage={onPage}
    />
  );
}
