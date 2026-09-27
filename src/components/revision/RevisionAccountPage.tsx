import { useI18n } from "../../i18n";
import { AccountCard } from "../primitives/AccountCard";
import { AccountGridPage, AccountSubjectBar } from "../primitives/AccountGridPage";
import { AccountFacts } from "../primitives/StructureLedger";
import { targetKindIcon } from "../primitives/targetKindIcon";
import { WorkbenchLoadingState } from "../workbench/WorkbenchLoadingState";
import { TARGET_IDENTITY_TONE } from "../workbench/ActiveEvidenceView";
import { workbenchTabTitle } from "../workbench/workbenchTabPresentation";
import {
  revisionAccountRows,
  revisionGuardRows,
  revisionInputRows,
  revisionInputsProvenance,
  revisionSessionRows,
} from "./revisionRows";
import type { InspectionSessionBinding } from "../../types";

/**
 * The Source Revision, given its own page (ADR-0109).
 *
 * One module for every target kind, because the four questions the page
 * answers — what this Revision is, what went into it, which Session holds it,
 * what it guards — are the same four whatever was opened. Format differences
 * are rows, which is why the only format-aware thing here is the emblem: the
 * builders in `revisionRows` decide the words.
 *
 * The page performs no read, so it declares no boundary account, and it
 * headlines no claim: a Revision has no magnitude to put in a claims band.
 */
export function RevisionAccountPage({
  session,
}: {
  session: InspectionSessionBinding;
}) {
  const { formats, t } = useI18n();
  // A Document Session carries its identity with its document.
  const overview = session.data.overview ?? session.data.document?.overview ?? null;
  // R6: the route outlives no Session, but it can be reached while one is
  // still publishing its snapshot. The same loader every other route shows.
  if (!overview) {
    return (
      <WorkbenchLoadingState
        className="is-revision"
        title={t("revision.pendingTitle")}
        message={t("revision.pendingMessage")}
      />
    );
  }

  const tone = TARGET_IDENTITY_TONE;
  const revision = revisionAccountRows(overview, t);
  const inputs = revisionInputRows(overview, t, formats);
  const held = revisionSessionRows(
    session.tab,
    overview,
    workbenchTabTitle(session.tab, t),
    t,
    formats,
  );
  const guards = revisionGuardRows(t);

  return (
    <AccountGridPage
      className="revision-page"
      identity={(
        <AccountSubjectBar
          icon={targetKindIcon(overview.targetKind)}
          tone={tone}
          kind={t("revision.subjectKind")}
          name={overview.sourceRevision}
          address={overview.sourcePath}
        />
      )}
    >
      <AccountCard
        id="revision-recipe"
        icon="evidence"
        tone={tone}
        title={t("revision.revisionAccount")}
        bodyKind="facts"
        coverage={{ kind: "complete", retained: revision.length }}
        provenance="applicationContract"
      >
        <AccountFacts label={t("revision.revisionAccount")} rows={revision} />
      </AccountCard>

      <AccountCard
        id="revision-inputs"
        icon={targetKindIcon(overview.targetKind)}
        tone={tone}
        title={t("revision.inputsAccount")}
        bodyKind="facts"
        coverage={{ kind: "complete", retained: inputs.length }}
        provenance={revisionInputsProvenance(overview)}
      >
        <AccountFacts label={t("revision.inputsAccount")} rows={inputs} />
      </AccountCard>

      <AccountCard
        id="revision-session"
        icon="evidence"
        tone="file"
        title={t("revision.sessionAccount")}
        bodyKind="facts"
        coverage={{ kind: "complete", retained: held.length }}
        provenance="applicationContract"
      >
        <AccountFacts label={t("revision.sessionAccount")} rows={held} />
      </AccountCard>

      {/* Last because it is the only account about the future rather than
        * about what was read: what re-checks this string, and what happens
        * when the check fails. */}
      <AccountCard
        id="revision-guards"
        icon="preview"
        tone="data"
        title={t("revision.guardsAccount")}
        bodyKind="facts"
        coverage={{ kind: "complete", retained: guards.length }}
        provenance="applicationContract"
        wide
      >
        <AccountFacts label={t("revision.guardsAccount")} rows={guards} />
      </AccountCard>
    </AccountGridPage>
  );
}
