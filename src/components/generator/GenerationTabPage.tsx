import { useMemo, type ComponentType } from "react";
import { useI18n, type MessageKey } from "../../i18n";
import type { GeneratedOutput, GenerationFormat, GenerationSnapshot, GenerationTabBinding } from "../../types";
import type { GeneratorController } from "../../generator/useGenerator";
import { generationIsActive } from "../../generator/generationModel";
import { GENERATION_OPTION_FIELDS, readGenerationOption } from "../../generator/formatOptions";
import { AccountCard } from "../primitives/AccountCard";
import { AccountBoundary, AccountGridPage, AccountSubjectBar } from "../primitives/AccountGridPage";
import { AccountFacts } from "../primitives/StructureLedger";
import type { AccountClaim, AccountCoverage } from "../primitives/accountEvidence";
import type { EvidenceRow } from "../primitives/structureEvidence";
import { Spinner } from "../primitives/Spinner";
import { Tag, type TagTone } from "../primitives/Tag";
import { WorkbenchIcon, type WorkbenchIconName } from "../primitives/WorkbenchIcon";
import { targetKindIcon } from "../primitives/targetKindIcon";
import { GENERATION_TARGET_KINDS } from "../../generator/generationModel";
import { cx } from "../../shared/classNames";
import {
  GENERATION_STEP_LABELS,
  GENERATION_STEPS,
  generationEndedEarly,
  generationFormatLabelKey,
  generationPhaseLabelKey,
  generationStepIndex,
} from "./generationPresentation";

/**
 * The generation Tab's one page (ADR-0092), composed in the Account Grid
 * grammar (ADR-0075) so a batch reads like every other middle page: an
 * identity bar naming the folder, the four-step rail, a claims band, then the
 * cards — progress while the walk is on, the published outputs once it is
 * over, the frozen writer configuration either way, and a boundary naming
 * the local writes this page reports on.
 *
 * The Tab holds its own snapshot; the controller is only asked for the
 * operations that need the Window's live job. When the Window has moved on
 * to a later batch, this page keeps its record and says its actions have.
 */
export interface GenerationTabPageProps {
  tab: GenerationTabBinding;
  controller: GeneratorController;
  /** A Workspace Root is being picked, which replaces the discovery tree. */
  rootSelectionInFlight: boolean;
  LoadingContent?: ComponentType<{ snapshot: GenerationSnapshot }>;
}

export function GenerationTabPage({
  tab,
  controller,
  rootSelectionInFlight,
  LoadingContent,
}: GenerationTabPageProps) {
  const { t, formats } = useI18n();
  const snapshot = tab.snapshot;
  const format = snapshot.formats[0];
  const active = generationIsActive(snapshot.phase);
  // Actions belong to the Window's live job; a Tab left behind by a later
  // batch keeps its readings but offers none of them.
  const live = controller.snapshot?.jobId === tab.jobId;
  const busy = controller.busy !== null;
  const publishedBytes = snapshot.outputs.reduce((sum, output) => sum + output.bytes, 0);
  const configurationRows = useFrozenConfigurationRows(snapshot, format);

  const claims: AccountClaim[] = [
    {
      id: "scale",
      icon: "range",
      tone: "data",
      label: t("generator.claimScale"),
      value: t("generator.claimScaleValue", { scale: snapshot.scaleFactor }),
      of: t("generator.claimScaleDetail"),
    },
    {
      id: "tables",
      icon: "schema",
      tone: "schema",
      label: t("generator.claimTables"),
      value: formats.number(snapshot.tables.length),
      of: snapshot.tables.join(" · "),
    },
    {
      id: "format",
      icon: formatIcon(format),
      tone: "file",
      label: t("generator.claimFormat"),
      value: t(generationFormatLabelKey(format)),
      of: t("generator.claimFormatDetail", { outputs: formats.number(snapshot.totalOutputs) }),
    },
    {
      id: "outputs",
      icon: "dataFile",
      tone: "data-file",
      label: t("generator.claimOutputs"),
      value: t("generator.finishedCount", {
        completed: formats.number(snapshot.completedOutputs),
        total: formats.number(snapshot.totalOutputs),
      }),
      of: snapshot.phase === "completed"
        ? t("generator.claimOutputsPublished", { bytes: formats.bytes(publishedBytes) })
        : active
          ? t("generator.claimOutputsDetail", { rows: formats.number(snapshot.rowsWritten) })
          : t("generator.claimOutputsNone"),
    },
  ];

  const boundaryReads: EvidenceRow[] = [
    { term: t("generator.boundaryDestination"), value: { kind: "code", value: snapshot.destinationDisplayPath }, rank: "lead" },
    { term: t("generator.boundaryFolder"), value: { kind: "code", value: snapshot.directoryName } },
    { term: t("generator.boundaryJob"), value: { kind: "code", value: snapshot.jobId }, rank: "trace" },
    { term: t("generator.boundaryRuntime"), value: { kind: "text", value: t("generator.boundaryRuntimeValue") } },
  ];
  const warnings = [
    ...(live ? [] : [t("generator.replacedByLater")]),
    ...(snapshot.error ? [snapshot.error.message] : []),
  ];

  const actions = live ? (
    <>
      {active && (
        <button
          type="button"
          className="account-action generation-page__action"
          disabled={busy || snapshot.phase === "canceling"}
          onClick={() => void controller.cancel()}
        >
          <span className="account-action__icon" aria-hidden="true">
            {snapshot.phase === "canceling" ? <Spinner /> : <WorkbenchIcon name="close" />}
          </span>
          <span className="account-action__label">{t("generator.cancel")}</span>
        </button>
      )}
      {snapshot.phase === "completed" && (
        <button
          type="button"
          className="account-action generation-page__action"
          disabled={busy}
          onClick={() => void controller.useOutput(null)}
        >
          <span className="account-action__icon" aria-hidden="true"><WorkbenchIcon name="folderOpen" /></span>
          <span className="account-action__label">{t("generator.reveal")}</span>
        </button>
      )}
      {!active && (
        <button
          type="button"
          className="account-action generation-page__action is-primary"
          disabled={busy}
          onClick={controller.newBatch}
        >
          <span className="account-action__icon" aria-hidden="true"><WorkbenchIcon name="generator" /></span>
          <span className="account-action__label">{t("generator.newBatch")}</span>
        </button>
      )}
    </>
  ) : null;

  return (
    <AccountGridPage
      className={cx("generation-page", `is-${snapshot.phase}`)}
      identity={
        <div className="generation-page__identity">
          <AccountSubjectBar
            icon="generator"
            tone="generation"
            kind={t("generator.pageKind")}
            name={snapshot.directoryName}
            address={snapshot.destinationDisplayPath}
            tags={<Tag tone={phaseTone(snapshot)}>{t(generationPhaseLabelKey(snapshot.phase))}</Tag>}
          />
          <GenerationFlowRail snapshot={snapshot} />
        </div>
      }
      actions={actions}
      claims={claims}
      boundary={
        <AccountBoundary
          scope={t("generator.boundaryScope")}
          reads={boundaryReads}
          warnings={warnings}
          warningsOpen={warnings.length > 0}
        />
      }
    >
      {active && <ProgressCard snapshot={snapshot} LoadingContent={LoadingContent} />}
      {(snapshot.phase === "failed" || snapshot.phase === "canceled") && (
        <OutcomeCard snapshot={snapshot} />
      )}
      <AccountCard
        id="generation-configuration"
        icon="settings"
        tone="snapshot"
        title={t("generator.options.frozenConfiguration")}
        question={t("generator.configurationQuestion")}
        bodyKind="facts"
        coverage={{ kind: "complete", retained: configurationRows.length }}
        provenance="applicationContract"
      >
        <AccountFacts rows={configurationRows} label={t("generator.options.frozenConfiguration")} />
      </AccountCard>
      {snapshot.phase === "completed" && (
        <OutputsCard
          snapshot={snapshot}
          live={live}
          disabled={busy || rootSelectionInFlight}
          onOpen={(output) => void controller.useOutput(output.outputId)}
        />
      )}
    </AccountGridPage>
  );
}

/**
 * Prepare → Generate → Finalize → Published, with the step the walk is on.
 *
 * A stopped walk keeps the step it reached and marks it stopped rather than
 * pretending the later steps were skipped: the reader can see how far a
 * cancelled or failed batch got, which is the one thing its phase alone does
 * not say.
 */
function GenerationFlowRail({ snapshot }: { snapshot: GenerationSnapshot }) {
  const { t } = useI18n();
  const reached = generationStepIndex(snapshot);
  const stopped = generationEndedEarly(snapshot.phase);
  const draining = snapshot.phase === "canceling";
  return (
    <ol
      className={cx("generation-flow", stopped && "is-stopped", snapshot.phase === "completed" && "is-complete")}
      aria-label={t("generator.flowAria")}
    >
      {GENERATION_STEPS.map((step, index) => {
        const state = index < reached
          ? "done"
          : index === reached
            ? stopped ? "stopped" : "current"
            : "pending";
        const label = t(GENERATION_STEP_LABELS[step]);
        const stateKey: MessageKey = state === "done"
          ? "generator.flowStepDone"
          : state === "current"
            ? "generator.flowStepCurrent"
            : state === "stopped"
              ? "generator.flowStepStopped"
              : "generator.flowStepPending";
        return (
          <li
            key={step}
            className={`generation-flow__step is-${state}`}
            aria-current={state === "current" ? "step" : undefined}
          >
            <span className="generation-flow__marker" aria-hidden="true">
              {state === "done"
                ? <WorkbenchIcon name="check" />
                : state === "stopped"
                  ? draining ? <Spinner /> : <WorkbenchIcon name="close" />
                  : state === "current"
                    ? <Spinner />
                    : <span>{index + 1}</span>}
            </span>
            <span className="generation-flow__label" aria-hidden="true">{label}</span>
            <span className="visually-hidden">{t(stateKey, { step: label })}</span>
          </li>
        );
      })}
    </ol>
  );
}

/**
 * The three wrapped accounts declare their body once, on themselves, so the
 * page shell can place them by depth (ADR-0076) without seeing through the
 * wrapper — otherwise each would read as a bodiless footnote and sort last.
 */
ProgressCard.accountBody = "facts" as const;
OutcomeCard.accountBody = "facts" as const;
OutputsCard.accountBody = "collection" as const;

function ProgressCard({ snapshot, LoadingContent }: {
  snapshot: GenerationSnapshot;
  LoadingContent?: ComponentType<{ snapshot: GenerationSnapshot }>;
}) {
  const { t, formats } = useI18n();
  const current = snapshot.currentTable && snapshot.currentFormat
    ? t("generator.currentOutputValue", {
        table: snapshot.currentTable,
        format: t(generationFormatLabelKey(snapshot.currentFormat)),
      })
    : t("generator.noCurrentOutput");
  const detailKey: MessageKey = snapshot.phase === "canceling"
    ? "generator.cancelingDetail"
    : snapshot.phase === "preparing"
      ? "generator.preparingDetail"
      : snapshot.phase === "finalizing"
        ? "generator.finalizingDetail"
        : "generator.runningDetail";
  const rows: EvidenceRow[] = [
    { term: t("generator.currentOutput"), value: { kind: "text", value: current }, rank: "lead" },
    { term: t("generator.rowsWritten"), value: { kind: "count", value: snapshot.rowsWritten } },
    {
      term: t("generator.outputsFinished"),
      value: { kind: "count", value: snapshot.completedOutputs, of: snapshot.totalOutputs },
    },
    { term: t(generationPhaseLabelKey(snapshot.phase)), value: { kind: "text", value: t(detailKey) }, rank: "trace" },
  ];
  return (
    <AccountCard
      id="generation-progress"
      icon="run"
      tone="data"
      title={t("generator.progressTitle")}
      question={t("generator.progressQuestion")}
      bodyKind="facts"
      coverage={{ kind: "pending" }}
      provenance="observedRead"
    >
      {LoadingContent ? <LoadingContent snapshot={snapshot} />
        : <AccountFacts rows={rows} label={t("generator.progressTitle")} />}
    </AccountCard>
  );
}

function OutcomeCard({ snapshot }: { snapshot: GenerationSnapshot }) {
  const { t } = useI18n();
  const coverage: AccountCoverage = snapshot.phase === "failed"
    ? { kind: "unavailable", reason: snapshot.error?.message ?? t("generator.failed") }
    : { kind: "notApplicable", reason: t("generator.nothingPublished") };
  const rows: EvidenceRow[] = [
    {
      term: t("generator.task"),
      value: { kind: "status", label: t(generationPhaseLabelKey(snapshot.phase)), tone: "warning" },
      rank: "lead",
    },
    ...(snapshot.error
      ? [{ term: snapshot.error.code, value: { kind: "text" as const, value: snapshot.error.message } }]
      : [{ term: t("generator.canceled"), value: { kind: "text" as const, value: t("generator.canceledDetail") } }]),
    { term: t("generator.outputsFinished"), value: { kind: "text", value: t("generator.nothingPublished") }, rank: "trace" },
  ];
  return (
    <AccountCard
      id="generation-outcome"
      icon="error"
      tone="data"
      title={t(generationPhaseLabelKey(snapshot.phase))}
      question={t("generator.outcomeQuestion")}
      bodyKind="facts"
      coverage={coverage}
      provenance="observedRead"
    >
      <AccountFacts rows={rows} label={t(generationPhaseLabelKey(snapshot.phase))} />
    </AccountCard>
  );
}

/**
 * The published batch, one row per exact generated target. Open goes through
 * the same tracked native Open a picked file uses, and only while this Window
 * still holds the job: an older Tab's rows stay readable but are not doors.
 */
function OutputsCard({
  snapshot,
  live,
  disabled,
  onOpen,
}: {
  snapshot: GenerationSnapshot;
  live: boolean;
  disabled: boolean;
  onOpen(output: GeneratedOutput): void;
}) {
  const { t, formats } = useI18n();
  return (
    <AccountCard
      id="generation-outputs"
      icon="dataFile"
      tone="file"
      wide
      title={t("generator.outputsTitle")}
      question={t("generator.outputsQuestion")}
      bodyKind="collection"
      coverage={{ kind: "complete", retained: snapshot.outputs.length }}
      provenance="observedRead"
    >
      <table className="structure-ledger generation-outputs">
        <caption className="visually-hidden">{t("generator.outputsTitle")}</caption>
        <thead>
          <tr>
            <th scope="col">{t("generator.columnTable")}</th>
            <th scope="col">{t("generator.columnFormat")}</th>
            <th scope="col" className="is-number">{t("generator.columnRows")}</th>
            <th scope="col" className="is-number">{t("generator.columnBytes")}</th>
            <th scope="col">{t("generator.columnPath")}</th>
            <th scope="col" className="is-action"><span className="visually-hidden">{t("generator.columnOpen")}</span></th>
          </tr>
        </thead>
        <tbody>
          {snapshot.outputs.map((output) => {
            const formatLabel = t(generationFormatLabelKey(output.format));
            return (
              <tr key={output.outputId} className="generation-outputs__row">
                <th scope="row"><code>{output.table}</code></th>
                <td>
                  <span className="generation-outputs__format">
                    <WorkbenchIcon name={formatIcon(output.format)} />
                    {formatLabel}
                  </span>
                </td>
                <td className="is-number">{formats.number(output.rowCount)}</td>
                <td className="is-number">{formats.bytes(output.bytes)}</td>
                <td className="generation-outputs__path" title={output.displayPath}><code>{output.displayPath}</code></td>
                <td className="is-action">
                  <button
                    type="button"
                    className="account-action generation-outputs__open"
                    disabled={!live || disabled}
                    title={live ? undefined : t("generator.stale")}
                    aria-label={t("generator.openTarget", { table: output.table, format: formatLabel })}
                    onClick={() => onOpen(output)}
                  >
                    <span className="account-action__icon" aria-hidden="true"><WorkbenchIcon name="duplicate" /></span>
                    <span className="account-action__label">{t("generator.open")}</span>
                  </button>
                </td>
              </tr>
            );
          })}
        </tbody>
      </table>
    </AccountCard>
  );
}

/**
 * The accepted writer settings as ledger rows. Numbers keep every significant
 * digit the native side accepted — a Bloom probability of 0.00010001 must not
 * come back as 0.0001 — which is why they are text, not counts.
 */
function useFrozenConfigurationRows(snapshot: GenerationSnapshot, format: GenerationFormat): EvidenceRow[] {
  const { t, locale } = useI18n();
  return useMemo(() => {
    const number = new Intl.NumberFormat(locale, { maximumSignificantDigits: 17 });
    return GENERATION_OPTION_FIELDS[format].map((field): EvidenceRow => {
      const value = readGenerationOption(snapshot.formatOptions, format, field.key);
      if (field.kind === "toggle") {
        return {
          term: t(field.label),
          value: { kind: "text", value: t(value ? "generator.options.enabled" : "generator.options.disabled") },
        };
      }
      if (field.kind === "number") {
        return {
          term: t(field.label),
          value: { kind: "text", value: typeof value === "number" ? number.format(value) : "" },
        };
      }
      const choice = field.choices.find((candidate) => candidate.value === value);
      return {
        term: t(field.label),
        value: { kind: "text", value: t(choice?.label ?? "generator.options.invalidChoice") },
      };
    });
  }, [format, locale, snapshot.formatOptions, t]);
}

function formatIcon(format: GenerationFormat): WorkbenchIconName {
  return targetKindIcon[GENERATION_TARGET_KINDS[format]];
}

function phaseTone(snapshot: GenerationSnapshot): TagTone {
  switch (snapshot.phase) {
    case "completed": return "positive";
    case "failed": return "warning";
    case "canceled": return "neutral";
    default: return "accent";
  }
}
