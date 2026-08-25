import { useI18n, type MessageKey } from "../../i18n";
import type { InspectionRoute, QueryResult, RemoteReadSummary } from "../../types";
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
import { WorkbenchIcon } from "../primitives/WorkbenchIcon";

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

export function RunSummaryPage({
  query,
  onNavigate,
}: {
  query: QueryResult | null;
  onNavigate(route: InspectionRoute): void;
}) {
  const { formats, t } = useI18n();

  if (!query) {
    return (
      <AccountGridPage
        pageKey="run:summary:empty"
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

  const artifacts = query.planEvidence.artifacts.length;
  const claims: AccountClaim[] = [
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
      of: t("run.arrowSummary", {
        captured: formats.number(query.batches.length),
        total: formats.number(query.totalBatches),
      }),
      action: {
        label: t("run.openArrow", { count: formats.number(query.batches.length) }),
        onActivate: () => onNavigate({ root: "run", page: "arrow" }),
      },
    },
    {
      id: "artifacts",
      icon: "plan",
      tone: "manifest",
      label: t("run.artifacts"),
      value: formats.compact(artifacts),
      of: t("run.planSummary", { count: formats.number(artifacts) }),
      action: {
        label: t("run.openPlans", { count: formats.number(artifacts) }),
        onActivate: () => onNavigate({ root: "run", page: "plans" }),
      },
    },
    {
      id: "query-scan-account",
      icon: "evidence",
      tone: "snapshot",
      label: t("nav.queryScanAccount"),
      value: t(queryScanAccountStateKey(query)),
      of: queryScanAccountSummary(query, t),
      action: {
        label: t("run.openQueryScanAccount"),
        onActivate: () => onNavigate({ root: "run", page: "query-scan-account" }),
      },
    },
  ];

  return (
    <AccountGridPage
      pageKey="run:summary"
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
        pageKey="run:scan:empty"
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
          coverage={{ kind: "notApplicable", reason: t("run.queryScanNoRun") }}
        />
      </AccountGridPage>
    );
  }

  const availability = query.queryScanAccountAvailability;
  const { coverage, rows } = scanAccountReading(availability, t, formats);

  return (
    <AccountGridPage
      pageKey="run:scan"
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
      pageKey="run:results"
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
        coverage={{ kind: "notApplicable", reason: t("results.openInTool") }}
      />
    </AccountGridPage>
  );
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
    case "available":
      return {
        coverage: { kind: "complete", retained: availability.accountSchemaVersion },
        rows: [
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
        ],
      };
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

/** Kept so the module owns its own icon import surface. */
export const RunPageIcon = WorkbenchIcon;
