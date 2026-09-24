import { describe, expect, test } from "bun:test";
import { renderToStaticMarkup } from "react-dom/server";
import {
  QueryScanAccountPage,
  RunSummaryPage,
} from "../src/components/run/RunAccountPages";
import { I18nProvider } from "../src/i18n";
import { mockQueryResult } from "../src/mockData";
import type { QueryResult, QueryScanAccountAvailability, RunRoutePage } from "../src/types";

function withAvailability(availability: QueryScanAccountAvailability): QueryResult {
  return { ...mockQueryResult, queryScanAccountAvailability: availability };
}

function renderScan(availability: QueryScanAccountAvailability) {
  return renderToStaticMarkup(
    <I18nProvider>
      <QueryScanAccountPage query={withAvailability(availability)} />
    </I18nProvider>,
  );
}

function renderSummary(query: QueryResult | null, canNavigate?: (page: RunRoutePage) => boolean) {
  return renderToStaticMarkup(
    <I18nProvider>
      <RunSummaryPage query={query} onNavigate={() => {}} canNavigate={canNavigate} />
    </I18nProvider>,
  );
}

describe("Run pages under the Account Grid", () => {
  test("missing per-Run Plan and Arrow evidence keeps claims but removes empty-page actions", () => {
    const limited = { ...mockQueryResult,
      planEvidence: { ...mockQueryResult.planEvidence, artifacts: [] },
      batches: [], totalBatches: 0,
      queryScanAccountAvailability: { status: "noPaimonScan" as const } };
    const markup = renderSummary(limited, () => false);
    expect(markup).toContain("Plan artifacts");
    expect(markup).not.toContain("Open 0 Plan artifacts");
    expect(markup).not.toContain("Open 0 retained Arrow batches");
    expect(markup).not.toContain("Open the Query Scan Account");
  });

  test("composes the Run summary as one Account Grid page", () => {
    const markup = renderSummary(mockQueryResult);

    expect(markup).toContain("account-page run-summary-page");
    // A Run's subject is the Run, not a file, so the band names it directly.
    expect(markup).toContain("account-subject");
    expect(markup).toContain("run · 01JQ4Q7B");

    expect(markup).toContain("account-page__claims");
    expect(markup.match(/role="listitem"/g)?.length).toBe(4);

    // The statement is the source text the engine was given, not a rendering
    // of something derived from it.
    expect(markup).toContain("Statement");
    expect(markup).toContain("source artifact");
    expect(markup).toContain("account-card is-data is-body-raw is-wide");

    // The run overview was the only page in the app using this Panel variant.
    expect(markup).not.toContain("editorSection");
    expect(markup).not.toContain("run-overview-page");
  });

  test("offers the way to make a Run rather than reporting an empty one", () => {
    const markup = renderSummary(null);

    expect(markup).toContain("not applicable");
    expect(markup).toContain("account-chip--coverage is-declared");
    // No Run yet is a state of the Tab, so nothing here may read as a failure.
    expect(markup).not.toContain("is-warning");
    expect(markup).not.toContain("is-danger");
  });

  test("maps every Query Scan Account availability onto coverage without translation", () => {
    const noScan = renderScan({ status: "noPaimonScan" });
    expect(noScan).toContain("not applicable");
    expect(noScan).toContain("account-chip--coverage is-declared");

    const notImplemented = renderScan({
      status: "notImplemented",
      reason: "samePassObserverUnavailable",
      dependencyRevision: "paimon-observer-0.9",
    });
    expect(notImplemented).toContain("not implemented");
    expect(notImplemented).toContain("account-chip--coverage is-declared");
    expect(notImplemented).toContain("paimon-observer-0.9");

    const notRetained = renderScan({
      status: "notRetained",
      policyVersion: "scan-account-v2",
      phase: "queryScanAccount",
      axis: "scanInstances",
      attempted: 4_096,
      limit: 1_024,
      unit: "items",
    });
    expect(notRetained).toContain("not retained");
    expect(notRetained).toContain("scan-account-v2");
    expect(notRetained).toContain("queryScanAccount");
    // The attempt is measured against the declared limit rather than composed
    // into one "a / b" string, so the pair earns a magnitude mark.
    expect(notRetained).toContain("structure-ledger__mark");

    const available = renderScan({
      status: "available",
      accountSchemaVersion: 7,
      policyVersion: "scan-account-v2",
      paimonRunEvidenceLeaseReference: "paimon-run-evidence-lease-0",
      claimDeadlineMillis: 30_000,
    });
    expect(available).toContain("account-chip--coverage is-settled");
    // The coverage counts the readings the card renders. A schema version is a
    // version, not a count of anything retained, and printing it as one would
    // make the chip disagree with the ledger under it.
    expect(available).toContain("complete · 3");
    expect(available).not.toContain("complete · 7");
    expect(available).toContain("7");
  });

  test("never paints a deliberate cut or an absent account as a failure", () => {
    // Three of the four states are the system working as designed. Only a
    // refusal or a failed read may warn, and none of these is one.
    const declared: QueryScanAccountAvailability[] = [
      { status: "noPaimonScan" },
      {
        status: "notImplemented",
        reason: "samePassObserverUnavailable",
        dependencyRevision: "x",
      },
      {
        status: "notRetained",
        policyVersion: "p",
        phase: "queryScanAccount",
        axis: "scanInstances",
        attempted: 2,
        limit: 1,
        unit: "items",
      },
    ];
    for (const availability of declared) {
      const markup = renderScan(availability);
      expect(markup).not.toContain("account-chip--coverage is-warning");
      expect(markup).not.toContain("account-chip--coverage is-danger");
    }
  });

  test("states a reason with no body rather than an empty account", () => {
    const markup = renderScan({ status: "noPaimonScan" });

    // Nothing was retained, so there is nothing to render: no body at all,
    // rather than an empty one restating the absence the chip explained.
    expect(markup).not.toContain("account-facts");
    expect(markup).not.toContain("account-card__body");
  });
});
