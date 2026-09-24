import type { ReactNode } from "react";
import { useI18n, type MessageKey } from "../../i18n";
import type { TargetKind } from "../../types";
import { cx } from "../../shared/classNames";
import { inspectionRouteKey } from "../../workbench/inspectionRoute";
import { CoverageChip, ProvenanceChip } from "../primitives/AccountCard";
import { AccountFacts } from "../primitives/StructureLedger";
import { Tag } from "../primitives/Tag";
import { WorkbenchIcon } from "../primitives/WorkbenchIcon";
import { targetKindIcon } from "../primitives/targetKindIcon";
import type { OverviewDetailTone } from "../primitives/OverviewDetailCard";
import type {
  AccountCoverage,
  AccountProvenance,
} from "../primitives/accountEvidence";
import type { EvidenceRow } from "../primitives/structureEvidence";
import { inspectorBusyMessageKey } from "./inspectorBusyLabels";
import {
  useWorkbenchLayout,
} from "./WorkbenchProjectionContext";
import { inspectionNavigationLabels } from "./inspectionNavigationLabels";
import {
  flattenInspectionNavigation,
  projectInspectionNavigation,
} from "./inspectionNavigationModel";
import { workbenchTabTitle } from "./workbenchTabPresentation";
import { projectActiveRunContext } from "./activeRunContext";
import { isPluginRunSnapshot } from "../../workbench/pluginRunSlot";
import { pluginRunEvidenceRows } from "../../formats/frontend/pluginRunPresentation";
import { useFormatCapabilities } from "../../formats/frontend";

/**
 * Read-only Tool projection of facts already owned by the active Tab's
 * Session and (when present) immutable Run. It deliberately creates no event
 * log, timestamps, evidence cache, native call, or shell/process surface.
 *
 * It says all of that in the Account Grid's own grammar (ADR-0075, ADR-0108),
 * in the grammar's *Panel* form rather than its page form. A Bottom Panel is
 * wide and short, and a page of framed cards spends that height on frames: at
 * the default Panel height the reader saw three card headers and nothing else.
 * So the accounts drop their frames — the Panel is the frame — and become
 * ledger groups laid side by side, each still declaring the same three things a
 * card declares: what it is, how much of it is here, and where it came from.
 *
 * The subject is the Tab, not the file. The page above already names the file,
 * its path and its Revision; what this Tool can say that the page cannot is
 * *which Tab* is bound to that Revision and what state its Session is in — so
 * the identity is one line about the Tab, and the File Tab's magnitudes stay on
 * the page that owns them instead of returning here as a claims band.
 */
export function ActiveEvidenceView() {
  const { t, formats } = useI18n();
  const formatCapabilities = useFormatCapabilities();
  const { paneMap, activePaneId } = useWorkbenchLayout();
  const session = paneMap.get(activePaneId)?.activeSession ?? null;

  if (!session) {
    return (
      <div
        className="active-evidence-view is-empty"
        role="status"
        aria-label={t("evidence.ariaLabel")}
      >
        <strong>{t("evidence.emptyTitle")}</strong>
        <p>{t("evidence.emptyMessage")}</p>
      </div>
    );
  }

  const routeKey = inspectionRouteKey(session.route);
  const route = flattenInspectionNavigation(projectInspectionNavigation(
    session,
    inspectionNavigationLabels(session, t),
    formatCapabilities,
  )).find((item) => inspectionRouteKey(item.route) === routeKey);
  const runContext = projectActiveRunContext(session);
  // Evidence may summarize the File Session's Latest successful Run as an
  // existing fact, but it never turns that Run into the File Tab's output
  // Tool. Only a Run Tab is admitted to Run Result.
  const runTab = session.tab.kind === "run";
  const run = runTab ? runContext?.run ?? null : session.latestRun;

  const icon = targetKindIcon[session.tab.targetKind];
  const tone = targetKindTone(session.tab.targetKind);
  // The one reading here the Tab binding does not carry: where the bytes came
  // from is a property of the Open Attempt the Session retained. Absent on
  // older fixtures, which is the same thing as local.
  const sourceAccess = session.data.overview?.sourceAccess;
  const remoteAccess = sourceAccess?.kind === "remote" ? sourceAccess : null;

  const sourceRows: EvidenceRow[] = [
    {
      term: t("evidence.target"),
      value: { kind: "text", value: t(evidenceTargetLabelKey(session.tab.targetKind)) },
    },
    {
      term: t("evidence.revision"),
      value: { kind: "code", value: session.tab.sourceRevision },
    },
    {
      term: t("overview.sourceAccess"),
      value: {
        kind: "text",
        value: remoteAccess?.connectionName ?? t("overview.localSource"),
      },
    },
  ];

  const sessionRows: EvidenceRow[] = [
    {
      term: t("evidence.session"),
      value: { kind: "code", value: session.tab.sessionId },
    },
    {
      term: t("evidence.route"),
      value: { kind: "text", value: route?.label ?? routeKey },
    },
    {
      term: t("evidence.state"),
      value: { kind: "text", value: sessionStateLabel(session.ui.busy, t) },
    },
  ];

  const runRows: EvidenceRow[] | null = run
    ? [
        {
          term: t("run.summaryTitle"),
          value: { kind: "code", value: run.runId },
        },
        ...(isPluginRunSnapshot(run) ? pluginRunEvidenceRows(run, t) : [
          { term: t("evidence.outputRows"),
            value: { kind: "count" as const, value: run.totalRows } },
          { term: t("evidence.outputBatches"),
            value: { kind: "count" as const, value: run.totalBatches } },
        ]),
        {
          term: t("run.duration"),
          value: { kind: "text", value: formats.duration(run.durationMs) },
        },
      ]
    : null;
  const runTitle = t(runTab ? "evidence.runSnapshot" : "evidence.latestRun");
  const stateLabel = sessionStateLabel(session.ui.busy, t);

  return (
    <div
      className="active-evidence-view"
      role="region"
      aria-label={t("evidence.ariaLabel")}
    >
      {/* One line, not a stacked band: the Tab's title is already on the Editor
        * tab strip, so this restates it only to say which Tab the readings
        * below belong to, and spends the rest of the line on the two things
        * that strip cannot show — the bound Revision and the Session's state. */}
      <header className={cx("evidence-strip__identity", `is-${tone}`)}>
        <span className="evidence-strip__emblem" aria-hidden="true">
          <WorkbenchIcon name={icon} />
        </span>
        <span className="eyebrow">
          {t(runTab ? "evidence.runTabKind" : "evidence.fileTabKind")}
        </span>
        <span className="evidence-strip__name">
          {workbenchTabTitle(session.tab, t)}
        </span>
        <span
          className="evidence-strip__address"
          title={session.tab.sourceRevision}
        >
          {session.tab.sourceRevision}
        </span>
        <Tag tone={session.ui.busy === null ? "positive" : "neutral"}>
          {stateLabel}
        </Tag>
      </header>

      {/* A Session error is a read state, and the grammar already has a surface
        * for one — the same live region a card's failed reading announces
        * itself in. It is an announcement rather than a group because nothing
        * about it is a declared evidence scope. */}
      {session.ui.error && (
        <div className="evidence-warnings is-standalone" role="alert">
          {session.ui.error}
        </div>
      )}

      <div className="evidence-strip__groups">
        <EvidenceGroup
          icon={icon}
          tone={tone}
          title={t("evidence.sourceAccount")}
          coverage={{ kind: "complete", retained: sourceRows.length }}
          // The same rule the middle page's Source access card states: a
          // guarded remote read is an observation, a local one is what the
          // decoder declared.
          provenance={remoteAccess ? "observedRead" : "decoderNative"}
          rows={sourceRows}
        />

        <EvidenceGroup
          icon="evidence"
          tone="file"
          title={t("evidence.sessionAccount")}
          coverage={{ kind: "complete", retained: sessionRows.length }}
          // Neither the source nor a decoder can claim these: a Session, a
          // Route and a busy state are Prisena's own versioned contract.
          provenance="applicationContract"
          rows={sessionRows}
        />

        {/* No Run means no rows, so the group is its head: the reason goes in
          * the chip, the origin is dropped because there is no reading to
          * attribute, and the head takes the whole strip because that reason is
          * a sentence. The same three moves the grammar makes for a `none`
          * card; the absence is read for us either way. */}
        <EvidenceGroup
          icon="results"
          tone="data"
          title={runTitle}
          coverage={runRows
            ? { kind: "complete", retained: runRows.length }
            : { kind: "notApplicable", reason: t("evidence.noRun") }}
          provenance="observedRead"
          rows={runRows}
        />
      </div>

      {/* The boundary, said as one line. The Panel tab's own hint already says
        * "Read-only active context"; this is the sentence that says what that
        * means, and a dashed block around it would cost more Panel height than
        * the evidence it scopes. */}
      <p className="evidence-strip__note">{t("evidence.projectionNotice")}</p>
    </div>
  );
}

/**
 * One account, stated as a ledger group rather than a card.
 *
 * The head carries exactly what a card header and footer carry — icon, title,
 * coverage, origin — and the body is the same `AccountFacts` table a `facts`
 * card holds. The card honesty law is enforced here rather than at the three
 * call sites: a group with no rows reports no reading, so it names no origin.
 */
function EvidenceGroup({
  icon,
  tone,
  title,
  coverage,
  provenance,
  rows,
}: {
  icon: Parameters<typeof WorkbenchIcon>[0]["name"];
  tone: OverviewDetailTone;
  title: string;
  coverage: AccountCoverage;
  provenance: AccountProvenance;
  rows: readonly EvidenceRow[] | null;
}): ReactNode {
  return (
    <section
      className={cx("evidence-strip__group", `is-${tone}`, !rows && "is-none")}
      aria-label={title}
    >
      <div className="evidence-strip__head">
        <span className="evidence-strip__icon" aria-hidden="true">
          <WorkbenchIcon name={icon} />
        </span>
        <span className="evidence-strip__title">{title}</span>
        <CoverageChip coverage={coverage} />
        {rows && <ProvenanceChip provenance={provenance} />}
      </div>
      {rows && <AccountFacts label={title} rows={rows} />}
    </section>
  );
}

export function evidenceTargetLabelKey(targetKind: TargetKind): MessageKey {
  switch (targetKind) {
    case "parquetFile": return "evidence.targetParquet";
    case "orcFile": return "evidence.targetOrc";
    case "avroFile": return "evidence.targetAvro";
    case "csvFile": return "evidence.targetCsv";
    case "paimonTable": return "evidence.targetPaimon";
    case "icebergTable": return "evidence.targetIceberg";
    case "deltaTable": return "evidence.targetDelta";
    case "hudiTable": return "evidence.targetHudi";
  }
}

/**
 * The tone a target's own identity carries — the same split the source heading
 * already draws, where a table's emblem is metadata rather than file.
 *
 * Exported for the Revision page, which names the same subject on the same
 * split (ADR-0109). A second copy would be a second place for the eighth
 * format to be forgotten.
 */
export function targetKindTone(targetKind: TargetKind): OverviewDetailTone {
  switch (targetKind) {
    case "parquetFile":
    case "orcFile":
    case "avroFile":
    case "csvFile":
      return "file";
    case "paimonTable":
    case "icebergTable":
    case "deltaTable":
    case "hudiTable":
      return "snapshot";
  }
}

/**
 * One sentence for the Session's state, said the same way in the ledger row
 * and on the identity line. Stated twice from one source rather than spelled
 * twice, so the line can never disagree with the fact below it.
 */
function sessionStateLabel(
  busy: Parameters<typeof inspectorBusyMessageKey>[0] | null,
  t: ReturnType<typeof useI18n>["t"],
): string {
  return busy === null ? t("evidence.ready") : t(inspectorBusyMessageKey(busy));
}
