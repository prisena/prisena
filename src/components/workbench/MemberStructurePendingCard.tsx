import type { InspectionSessionBinding } from "../../types";
import type { useI18n } from "../../i18n";
import { AccountCard } from "../primitives/AccountCard";
import {
  readCoverage,
  type AccountRead,
} from "../primitives/accountEvidence";

export function MemberStructurePendingCard({
  ui,
  t,
}: {
  ui: InspectionSessionBinding["ui"];
  t: ReturnType<typeof useI18n>["t"];
}) {
  return (
    <AccountCard
      id="member-structure-pending"
      wide
      icon="dataFile"
      tone="data"
      title={t("route.memberStructureTitle")}
      bodyKind="none"
      question={t("route.readingFile")}
      coverage={readCoverage(sessionStructureRead(ui), { kind: "pending" })}
    />
  );
}

function sessionStructureRead(ui: InspectionSessionBinding["ui"]): AccountRead {
  if (
    ui.busy === "row-groups"
    || ui.busy === "columns"
    || ui.busy === "pages"
    || ui.busy === "manifests"
  ) return { kind: "reading" };
  if (ui.error && ui.errorCategory === "metadata") {
    return { kind: "failed", error: ui.error };
  }
  return { kind: "settled" };
}
