import { useLayoutEffect } from "react";
import { pluginRenderPerformance } from "../../api/pluginRenderPerformance";
import { useI18n, type MessageKey } from "../../i18n";
import type {
  ArrowBatchSummary,
  InspectionRoute,
  QueryResult,
  RemoteReadSummary,
  RunRoutePage,
} from "../../types";
import { AccountCard } from "../primitives/AccountCard";
import {
  AccountBoundary,
  AccountGridPage,
  AccountSubjectBar,
} from "../primitives/AccountGridPage";
import { AccountFacts } from "../primitives/StructureLedger";
import type { AccountClaim, AccountCoverage } from "../primitives/accountEvidence";
import type { EvidenceRow } from "../primitives/structureEvidence";
import { SqlHighlightedCode } from "../sql-editor/SqlEditor";
import { AccountCollection } from "../table/AccountCollection";
import { evidenceColumns } from "../table/columns";
import type { VirtualColumn } from "../table/VirtualTable";

/**
 * The Run pages under the Account Grid (ADR-0075).
 *
 * A Run is the one subject whose evidence is entirely *about a read that
 * already happened*, which makes it the clearest case for the grammar: the
 * statement is source text, the scan account is derived, the plan is observed,
 * and the remote read ledger is the boundary. The Query Scan Account's four
 * availability states also map onto coverage without translation — it is the
 * reason `notImplemented` is in the vocabulary at all.
 */

/**
 * What the Run as a whole reports, as the wholes its listings are parts of.
 *
 * See `parquetFileClaims` for why a listing states these at all. `onNavigate`
 * is optional because a listing offers no link to itself: the Arrow page
 * carrying "open Arrow" would offer a journey the reader has already made.
 */
function runClaims({
  query,
  formats,
  t,
  onNavigate,
  canNavigate,
}: {
  query: QueryResult;
  formats: ReturnType<typeof useI18n>["formats"];
  t: ReturnType<typeof useI18n>["t"];
  onNavigate?(route: InspectionRoute): void;
  canNavigate?(page: RunRoutePage): boolean;
}): AccountClaim[] {
  const artifacts = query.planEvidence.artifacts.length;
  // A page this Run did not retain keeps its reading and says why no
  // destination is offered, rather than silently dropping the action.
  const withheld = (page: RunRoutePage) => onNavigate !== undefined
    && canNavigate?.(page) === false;
  return [
    {
      id: "rows",
      icon: "results",
      tone: "data",
      label: t("run.rows"),
      value: formats.compact(query.totalRows),
      of: t("run.rowsDetail", { count: formats.number(query.totalRows) }),
    },
    {
      id: "batches",
      icon: "arrow",
      tone: "data-file",
      label: t("run.batches"),
      value: formats.compact(query.totalBatches),
      of: t(withheld("arrow") ? "run.arrowSummaryNotOffered" : "run.arrowSummary", {
        captured: formats.number(query.batches.length),
        total: formats.number(query.totalBatches),
      }),
      action: onNavigate && (canNavigate?.("arrow") ?? true) ? {
        label: t("run.openArrow", { count: formats.number(query.batches.length) }),
        onActivate: () => onNavigate({ root: "run", page: "arrow" }),
      } : undefined,
    },
    {
      id: "artifacts",
      icon: "plan",
      tone: "manifest",
      label: t("run.artifacts"),
      value: formats.compact(artifacts),
      of: t(withheld("plans") ? "run.planSummaryNotOffered" : "run.planSummary",
        { count: formats.number(artifacts) }),
      action: onNavigate && (canNavigate?.("plans") ?? true) ? {
        label: t("run.openPlans", { count: formats.number(artifacts) }),
        onActivate: () => onNavigate({ root: "run", page: "plans" }),
      } : undefined,
    },
    {
      id: "query-scan-account",
      icon: "evidence",
      tone: "snapshot",
      label: t("nav.queryScanAccount"),
      value: t(queryScanAccountStateKey(query)),
      of: queryScanAccountSummary(query, t),
      action: onNavigate && (canNavigate?.("query-scan-account") ?? true) ? {
        label: t("run.openQueryScanAccount"),
        onActivate: () => onNavigate({ root: "run", page: "query-scan-account" }),
      } : undefined,
    },
  ];
}

export function RunSummaryPage({
  query,
  onNavigate,
  canNavigate,
}: {
  query: QueryResult | null;
  onNavigate(route: InspectionRoute): void;
  canNavigate?(page: RunRoutePage): boolean;
}) {
  const { formats, t } = useI18n();
  const runId = query?.runId;
  useLayoutEffect(() => runId ? pluginRenderPerformance.committed(runId) : undefined, [runId]);

  if (!query) {
    return (
      <AccountGridPage
        className="run-summary-page"
        identity={
          <AccountSubjectBar
            icon="run"
            tone="data"
            kind={t("run.summaryTitle")}
            name={t("run.emptyTitle")}
          />
        }
      >
        {/* No Run has been made, which is a state of the Tab rather than a
          * bound that was hit — so the card carries the way to make one. */}
        <AccountCard
          id="run-empty"
          icon="run"
          tone="data"
          wide
          title={t("run.emptyTitle")}
          bodyKind="none"
          coverage={{ kind: "notApplicable", reason: t("run.emptyMessage") }}
          actions={
            <button type="button" onClick={() => onNavigate({ root: "query" })}>
              {t("run.openQuery")}
            </button>
          }
        />
      </AccountGridPage>
    );
  }

  const claims = runClaims({ query, formats, t, onNavigate, canNavigate });

  return (
    <AccountGridPage
      className="run-summary-page"
      identity={
        <AccountSubjectBar
          icon="run"
          tone="data"
          kind={t("run.summaryTitle")}
          name={query.runId}
          address={t("nav.completed", { duration: formats.duration(query.durationMs) })}
        />
      }
      claims={claims}
      boundary={remoteReadBoundary(query.remoteReadSummary, t)}
    >
      <AccountCard
        id="run-statement"
        icon="query"
        tone="data"
        wide
        title={t("run.statementTitle")}
        bodyKind="raw"
        coverage={{ kind: "complete", retained: 1 }}
        provenance="sourceArtifact"
      >
        <SqlHighlightedCode className="run-sql-evidence" value={query.sql} />
      </AccountCard>
    </AccountGridPage>
  );
}

/**
 * The Query Scan Account.
 *
 * Its availability union predates the grammar and lands on it exactly: a Run
 * that scanned no Paimon table has no such account to give, a reader build
 * without the observer is a product cut, a refused capture is a declared
 * bound, and a captured one is complete. None of the first three is a failure,
 * so none of them warns.
 */
export function QueryScanAccountPage({ query }: { query: QueryResult | null }) {
  const { formats, t } = useI18n();

  if (!query) {
    return (
      <AccountGridPage
        className="run-scan-page"
        identity={
          <AccountSubjectBar
            icon="evidence"
            tone="snapshot"
            kind={t("run.queryScanTitle")}
            name={t("run.emptyTitle")}
          />
        }
      >
        <AccountCard
          id="run-scan-no-run"
          icon="evidence"
          tone="snapshot"
          wide
          title={t("run.queryScanTitle")}
          bodyKind="none"
          coverage={{ kind: "notApplicable", reason: t("run.queryScanNoRun") }}
        />
      </AccountGridPage>
    );
  }

  const availability = query.queryScanAccountAvailability;
  const { coverage, rows } = scanAccountReading(availability, t, formats);

  return (
    <AccountGridPage
      className="run-scan-page"
      identity={
        <AccountSubjectBar
          icon="evidence"
          tone="snapshot"
          kind={t("run.queryScanTitle")}
          name={query.runId}
          address={queryScanAccountSummary(query, t)}
        />
      }
      boundary={remoteReadBoundary(query.remoteReadSummary, t)}
    >
      <AccountCard
        id="run-scan-account"
        icon="evidence"
        tone="snapshot"
        wide
        title={t("run.queryScanTitle")}
        bodyKind="facts"
        coverage={coverage}
        provenance="accountDerived"
      >
        {rows.length > 0
          ? <AccountFacts label={t("run.queryScanLedger", { runId: query.runId })} rows={rows} />
          : undefined}
      </AccountCard>
    </AccountGridPage>
  );
}

/**
 * The Run's rows are not this page's to hold.
 *
 * Preview and the Run Result Tool View are the only homes for logical data
 * rows, so this route has no evidence of its own — but a route that renders a
 * bare signpost is the undeclared frame the grammar exists to remove. One card
 * states the same thing as a coverage reason: the account is not applicable
 * here because its owner is elsewhere.
 */
export function RunResultsPage({ query }: { query: QueryResult | null }) {
  const { formats, t } = useI18n();
  return (
    <AccountGridPage
      className="run-results-page"
      identity={
        <AccountSubjectBar
          icon="results"
          tone="data"
          kind={t("results.title")}
          name={query?.runId ?? t("run.emptyTitle")}
          address={query
            ? t("run.rowsDetail", { count: formats.number(query.totalRows) })
            : undefined}
        />
      }
    >
      <AccountCard
        id="run-results"
        icon="results"
        tone="data"
        wide
        title={t("results.title")}
        bodyKind="none"
        coverage={{ kind: "notApplicable", reason: t("results.openInTool") }}
      />
    </AccountGridPage>
  );
}

/**
 * The Arrow batches the Run captured.
 *
 * `batches.length` and `totalBatches` are the two halves of one reading: a Run
 * that produced more batches than the capture budget admitted keeps only the
 * first N, and the card has to say so rather than letting the table's row count
 * pass for the whole.
 */
export function ArrowAccountPage({ query }: { query: QueryResult | null }) {
  const { formats, t } = useI18n();

  if (!query) {
    return (
      <AccountGridPage
        className="run-arrow-page"
        identity={
          <AccountSubjectBar
            icon="arrow"
            tone="data"
            kind={t("arrow.observationsTitle")}
            name={t("run.emptyTitle")}
          />
        }
      >
        <AccountCard
          id="run-arrow"
          icon="arrow"
          tone="data"
          wide
          title={t("arrow.observationsTitle")}
          bodyKind="none"
          coverage={{ kind: "notApplicable", reason: t("arrow.unavailableMessage") }}
        />
      </AccountGridPage>
    );
  }

  const captured = query.batches.length;
  const hidden = Math.max(0, query.totalBatches - captured);
  const columns: VirtualColumn<ArrowBatchSummary>[] = arrowColumns(formats, t);

  return (
    <AccountGridPage
      className="run-arrow-page"
      identity={
        <AccountSubjectBar
          icon="arrow"
          tone="data"
          kind={t("arrow.observationsTitle")}
          name={query.runId}
          address={t("arrow.subtitle")}
        />
      }
      claims={runClaims({ query, formats, t })}
    >
      <AccountCard
        id="run-arrow"
        icon="arrow"
        tone="data"
        wide
        title={t("arrow.observationsTitle")}
        bodyKind="collection"
        question={t("arrow.subtitle")}
        coverage={captured === 0
          ? { kind: "notRetained", reason: t("arrow.empty") }
          : hidden > 0
            ? { kind: "complete", retained: captured, of: query.totalBatches }
            : { kind: "complete", retained: captured }}
        provenance="observedRead"
        cut={hidden > 0 ? { hidden } : undefined}
      >
        {captured > 0
          ? (
              // A Run holds every batch it captured; there is no second window
              // to fetch, so no offset action and no step labels. The batches
              // it did not capture are the card's business — `complete · N of
              // total` above, and the cut line below — not a Pager's.
              <AccountCollection
                ariaLabel={t("arrow.ariaLabel")}
                page={{
                  offset: 0,
                  limit: captured,
                  total: captured,
                  items: query.batches,
                }}
                columns={columns}
                rowKey={(batch) => batch.id}
                emptyLabel={t("arrow.empty")}
              />
            )
          : undefined}
      </AccountCard>
    </AccountGridPage>
  );
}

function arrowColumns(
  formats: Formats,
  t: Translate,
): VirtualColumn<ArrowBatchSummary>[] {
  const column = evidenceColumns(formats);
  return [
    { key: "id", label: t("arrow.batch"), width: "150px", minWidth: 110, maxWidth: 280, grow: 2, sortValue: (batch) => batch.id, render: (batch) => <code>{batch.id}</code> },
    column.number({ key: "partition", label: t("arrow.partition"), width: "88px", minWidth: 72, maxWidth: 130, value: (batch) => batch.partition }),
    column.number({ key: "sequence", label: t("arrow.sequence"), width: "64px", minWidth: 56, maxWidth: 110, value: (batch) => batch.sequence }),
    column.number({ key: "rows", label: t("arrow.rows"), width: "96px", minWidth: 74, maxWidth: 150, value: (batch) => batch.rows }),
    column.number({ key: "columns", label: t("arrow.columns"), width: "96px", minWidth: 80, maxWidth: 160, value: (batch) => batch.columns }),
    column.bytes({ key: "span", label: t("arrow.logicalSpan"), width: "118px", minWidth: 92, maxWidth: 180, value: (batch) => batch.logicalBytes }),
    column.bytes({ key: "allocation", label: t("arrow.knownAllocation"), width: "138px", minWidth: 104, maxWidth: 210, value: (batch) => batch.allocationBytes }),
    column.number({ key: "nulls", label: t("arrow.physicalNulls"), width: "116px", minWidth: 92, maxWidth: 180, value: (batch) => batch.nullCount }),
    { key: "schema", label: t("arrow.schemaFingerprint"), width: "166px", minWidth: 120, maxWidth: 260, grow: 1, sortValue: (batch) => batch.schemaFingerprint, render: (batch) => <code>{batch.schemaFingerprint}</code> },
    { key: "layout", label: t("arrow.layoutSignature"), width: "154px", minWidth: 120, maxWidth: 260, sortValue: (batch) => batch.layoutSignature, render: (batch) => <code>{batch.layoutSignature}</code> },
  ];
}

type Translate = ReturnType<typeof useI18n>["t"];
type Formats = ReturnType<typeof useI18n>["formats"];

function scanAccountReading(
  availability: QueryResult["queryScanAccountAvailability"],
  t: Translate,
  formats: Formats,
): { coverage: AccountCoverage; rows: EvidenceRow[] } {
  switch (availability.status) {
    case "noPaimonScan":
      // Not a bound and not a failure: this Run touched nothing that keeps one.
      return {
        coverage: { kind: "notApplicable", reason: t("run.queryScanNoPaimon") },
        rows: [],
      };
    case "notImplemented":
      return {
        coverage: {
          kind: "notImplemented",
          reason: t("run.queryScanObserverUnavailable"),
        },
        rows: [
          {
            term: t("run.queryScanDependencyRevision"),
            rank: "lead",
            value: { kind: "code", value: availability.dependencyRevision },
          },
        ],
      };
    case "notRetained": {
      const capacityUnit = t(availability.unit === "bytes"
        ? "run.queryScanUnitBytes"
        : "run.queryScanUnitItems");
      return {
        coverage: { kind: "notRetained", reason: t("run.queryScanNotRetained") },
        rows: [
          {
            term: t("run.queryScanPolicy"),
            value: { kind: "code", value: availability.policyVersion },
          },
          { term: t("run.queryScanPhase"), value: { kind: "code", value: availability.phase } },
          { term: t("run.queryScanAxis"), value: { kind: "code", value: availability.axis } },
          {
            // The refusal is about how the attempt stood against the declared
            // limit, so the attempt carries `of` and the limit is its own row.
            term: t("run.queryScanAttempted", { unit: capacityUnit }),
            rank: "lead",
            value: { kind: "count", value: availability.attempted, of: availability.limit },
          },
          {
            term: t("run.queryScanLimit", { unit: capacityUnit }),
            value: { kind: "count", value: availability.limit, of: availability.limit },
          },
        ],
      };
    }
    case "available": {
      // The schema version is a version, not a count of anything retained.
      // It stays the row it already is, and the coverage counts the readings
      // the card actually renders.
      const rows: EvidenceRow[] = [
        {
          term: t("run.queryScanAccountSchema"),
          value: { kind: "count", value: availability.accountSchemaVersion },
        },
        {
          term: t("run.queryScanPolicy"),
          rank: "lead",
          value: { kind: "code", value: availability.policyVersion },
        },
        {
          term: t("run.queryScanClaimWindow"),
          value: {
            kind: "text",
            value: formats.duration(availability.claimDeadlineMillis),
          },
        },
      ];
      return { coverage: { kind: "complete", retained: rows.length }, rows };
    }
  }
}

/**
 * The Run's own read ledger, which is the one boundary account on these pages
 * that has a typed owner. A local Run performed no remote read, so it gets no
 * boundary rather than an empty one.
 */
function remoteReadBoundary(summary: RemoteReadSummary | undefined, t: Translate) {
  if (!summary) return undefined;
  const reads: EvidenceRow[] = [
    {
      term: t("run.boundaryLogicalRequests"),
      value: { kind: "count", value: summary.logicalRequests },
    },
    {
      term: t("run.boundaryHttpAttempts"),
      value: { kind: "count", value: summary.httpAttempts },
    },
    {
      term: t("run.boundaryAdmittedBytes"),
      rank: "lead",
      value: { kind: "bytes", value: summary.admittedSourceBytes },
    },
  ];
  return (
    <AccountBoundary
      scope={t("run.boundaryScope")}
      reads={reads}
      warnings={summary.warnings}
    />
  );
}

export function queryScanAccountSummary(query: QueryResult, t: Translate): string {
  switch (query.queryScanAccountAvailability.status) {
    case "noPaimonScan": return t("run.queryScanNoPaimonSummary");
    case "notImplemented": return t("run.queryScanNotImplementedSummary");
    case "notRetained": return t("run.queryScanNotRetainedSummary");
    case "available": return t("run.queryScanAvailableSummary");
  }
}

/** The Account's state in the few words a claim can hold. */
export function queryScanAccountStateKey(query: QueryResult): MessageKey {
  switch (query.queryScanAccountAvailability.status) {
    case "noPaimonScan": return "run.queryScanNoPaimonBadge";
    case "notImplemented": return "run.queryScanNotImplementedBadge";
    case "notRetained": return "run.queryScanNotRetainedBadge";
    case "available": return "run.queryScanAvailableBadge";
  }
}
