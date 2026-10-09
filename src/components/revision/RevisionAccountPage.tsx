import { useI18n } from "../../i18n";
import { AccountCard } from "../primitives/AccountCard";
import { AccountGridPage, AccountSubjectBar } from "../primitives/AccountGridPage";
import { AccountFacts } from "../primitives/StructureLedger";
import { targetKindIcon } from "../primitives/targetKindIcon";
import { TARGET_IDENTITY_TONE } from "../workbench/PropertiesToolView";
import {
  revisionAccountRows,
  revisionInputRows,
  revisionInputsProvenance,
  revisionSessionRows,
} from "./revisionRows";
import type { InspectionSessionBinding } from "../../types";

/**
 * The Source Revision, given its own page (ADR-0109).
 *
 * One module for every target kind, because the questions the page answers —
 * what this Revision is, what a remote object's was built from, which Session
 * holds it — are the same whatever was opened. The file's path, size and
 * modification time are the Properties Tool's beside it, and what the
 * Revision guards is the contract's, not a reading (ADR-0175). Format
 * differences are rows, which is why the only format-aware thing here is the
 * emblem: the builders in `revisionRows` decide the words.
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
  // Every Session carries its identity with its document.
  const overview = session.document.overview;

  const tone = TARGET_IDENTITY_TONE;
  const revision = revisionAccountRows(overview, t);
  const inputs = revisionInputRows(overview, t);
  const held = revisionSessionRows(session.tab, overview, t, formats);

  return (
    <AccountGridPage
      className="revision-page"
      identity={(
        <AccountSubjectBar
          icon={targetKindIcon(overview.targetKind)}
          tone={tone}
          kind={t("revision.subjectKind")}
          name={overview.sourceRevision}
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

      {inputs.length > 0 && (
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
      )}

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
    </AccountGridPage>
  );
}
