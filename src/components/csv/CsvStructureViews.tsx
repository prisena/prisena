import type { ReactNode } from "react";
import type { CsvFileRoute, CsvInspectorData } from "../../types";
import { useI18n } from "../../i18n";
import { BUILD_QUERY } from "../../buildSelection";
import { AccountCard } from "../primitives/AccountCard";
import {
  AccountBoundary,
  AccountGridPage,
  AccountSubjectBar,
} from "../primitives/AccountGridPage";
import { AccountFacts } from "../primitives/StructureLedger";
import type { AccountClaim } from "../primitives/accountEvidence";
import type { EvidenceRow } from "../primitives/structureEvidence";
import { TargetHeader } from "../primitives/TargetHeader";

/**
 * CSV under the Account Grid (ADR-0075).
 *
 * CSV is the format that proves the grammar can say "there is nothing here"
 * without saying "zero": it declares no substructure at all, so its physical
 * account carries a reason rather than an empty collection. Its evidence is
 * almost entirely the Read Contract, which is neither decoder-native nor
 * account-derived — it is the versioned interpretation Prisena fixes, which is
 * what `applicationContract` provenance exists to say.
 */
export function CsvStructureView({ data, route, picture }: {
  data: CsvInspectorData;
  route: CsvFileRoute;
  /**
   * This page's Quick Look picture, already built by the Route host (ADR-0087).
   *
   * CSV's is the one that draws nothing: the account it reads answers
   * `notApplicable`, so the card states the reason and renders no body. It is
   * still the page's first account, because "there is no picture here, and
   * this is why" is the same answer to the same question every other format's
   * picture answers with a matrix.
   */
  picture?: ReactNode;
}) {
  const { formats, t } = useI18n();
  const overview = data.overview;
  if (!overview) return null;
  const contract = overview.contract;

  if (route.page === "overview") {
    const claims: AccountClaim[] = [
      {
        id: "rows",
        icon: "results",
        tone: "data",
        label: t("csv.rows"),
        value: formats.compact(overview.rowCount),
        of: t("csv.rowsDetail", { count: formats.number(overview.rowCount) }),
      },
      {
        id: "columns",
        icon: "schema",
        tone: "schema",
        label: t("csv.columns"),
        value: formats.number(overview.columnCount),
        of: t("csv.columnsDetail"),
      },
      {
        id: "record-ending",
        icon: "page",
        tone: "data-file",
        label: t("csv.recordEnding"),
        value: overview.recordEnding,
        of: t("csv.recordEndingDetail"),
      },
      {
        id: "file-size",
        icon: "csv",
        tone: "file",
        label: t("overview.fileSize"),
        value: formats.bytes(overview.fileSize),
        of: t("csv.fileSizeDetail"),
      },
    ];

    return (
      <AccountGridPage
        className="csv-overview-page"
        identity={<TargetHeader overview={overview} />}
        claims={claims}
        boundary={
          <AccountBoundary
            scope={t("account.scopeOpenAttempt")}
            warnings={overview.warnings}
          />
        }
      >
        {picture}
        <AccountCard
          id="csv-read-contract"
          icon="csv"
          tone="file"
          title={t("csv.readContract")}
          bodyKind="facts"
          question={t(BUILD_QUERY
            ? "csv.readContractSubtitle"
            : "csv.readContractSubtitleWithoutQuery")}
          coverage={{ kind: "complete", retained: 4 }}
          provenance="applicationContract"
        >
          <AccountFacts label={t("csv.readContract")} rows={readContractRows(overview, t)} />
        </AccountCard>

        <AccountCard
          id="csv-logical-rows"
          icon="results"
          tone="data"
          title={t("csv.logicalRows")}
          bodyKind="facts"
          question={t("csv.logicalRowsSubtitle")}
          coverage={{ kind: "complete", retained: 4 }}
          provenance="decoderNative"
        >
          <AccountFacts label={t("csv.logicalRows")} rows={logicalRowsRows(overview, t)} />
        </AccountCard>

        <AccountCard
          id="csv-text-envelope"
          icon="dataFile"
          tone="file"
          title={t("csv.textEnvelope")}
          bodyKind="facts"
          question={t("csv.textEnvelopeSubtitle")}
          coverage={{ kind: "complete", retained: 4 }}
          provenance="decoderNative"
        >
          <AccountFacts label={t("csv.textEnvelope")} rows={textEnvelopeRows(overview, t)} />
        </AccountCard>

        {/* The account that exists precisely to hold a reason. CSV has no
          * stripes, row groups, or blocks to page through, and an empty
          * collection here would read as "we looked and found none". */}
        <AccountCard
          id="csv-physical-structure"
          icon="rowGroup"
          tone="row-group"
          title={t("csv.physicalStructure")}
          bodyKind="none"
          coverage={{ kind: "notApplicable", reason: t("csv.noSubstructure") }}
          provenance="decoderNative"
        />
      </AccountGridPage>
    );
  }

  return (
    <AccountGridPage
      className="csv-contract-page"
      identity={
        <AccountSubjectBar
          icon="csv"
          tone="file"
          kind={t("csv.readContract")}
          name={contract.contractId}
          address={overview.sourceName}
        />
      }
    >
      <AccountCard
        id="csv-contract-identity"
        icon="csv"
        tone="file"
        title={t("csv.contractIdentity")}
        bodyKind="facts"
        question={t("csv.contractIdentitySubtitle")}
        coverage={{ kind: "complete", retained: 4 }}
        provenance="applicationContract"
      >
        <AccountFacts label={t("csv.contractIdentity")} rows={contractIdentityRows(overview, t)} />
      </AccountCard>

      <AccountCard
        id="csv-contract-syntax"
        icon="page"
        tone="page"
        title={t("csv.syntax")}
        bodyKind="facts"
        question={t("csv.syntaxSubtitle")}
        coverage={{ kind: "complete", retained: 4 }}
        provenance="applicationContract"
      >
        <AccountFacts label={t("csv.syntax")} rows={contractSyntaxRows(overview, t)} />
      </AccountCard>

      <AccountCard
        id="csv-contract-logical"
        icon="schema"
        tone="schema"
        title={t("csv.logicalInterpretation")}
        bodyKind="facts"
        question={t("csv.logicalInterpretationSubtitle")}
        coverage={{ kind: "complete", retained: 4 }}
        provenance="applicationContract"
      >
        <AccountFacts
          label={t("csv.logicalInterpretation")}
          rows={contractLogicalRows(overview, t)}
        />
      </AccountCard>
    </AccountGridPage>
  );
}

type CsvOverview = NonNullable<CsvInspectorData["overview"]>;
type Translate = ReturnType<typeof useI18n>["t"];

function readContractRows(overview: CsvOverview, t: Translate): EvidenceRow[] {
  const contract = overview.contract;
  return [
    { term: t("csv.contract"), rank: "lead", value: { kind: "code", value: contract.contractId } },
    { term: t("csv.encoding"), value: { kind: "chips", values: [contract.encoding] } },
    { term: t("csv.schema"), value: { kind: "chips", values: [contract.schema] } },
    {
      term: t("overview.revisionBinding"),
      rank: "trace",
      value: { kind: "text", value: t("csv.verifiedAtOpen") },
    },
  ];
}

function logicalRowsRows(overview: CsvOverview, t: Translate): EvidenceRow[] {
  return [
    { term: t("csv.rows"), rank: "lead", value: { kind: "count", value: overview.rowCount } },
    { term: t("csv.columns"), value: { kind: "count", value: overview.columnCount } },
    {
      term: t("csv.headerFields"),
      value: overview.fields.length > 0
        ? { kind: "chips", values: overview.fields }
        : { kind: "missing", label: t("csv.noRetainedFields") },
    },
    { term: t("csv.emptyField"), value: { kind: "text", value: overview.contract.emptyField } },
  ];
}

function textEnvelopeRows(overview: CsvOverview, t: Translate): EvidenceRow[] {
  const contract = overview.contract;
  return [
    {
      term: t("csv.recordEnding"),
      rank: "lead",
      value: { kind: "code", value: overview.recordEnding },
    },
    { term: t("csv.utf8Bom"), value: { kind: "text", value: overview.bom } },
    { term: t("csv.delimiter"), value: { kind: "code", value: contract.delimiter } },
    { term: t("csv.quote"), value: { kind: "text", value: contract.quote } },
  ];
}

function contractIdentityRows(overview: CsvOverview, t: Translate): EvidenceRow[] {
  const contract = overview.contract;
  return [
    { term: t("csv.contract"), rank: "lead", value: { kind: "code", value: contract.contractId } },
    { term: t("csv.encoding"), value: { kind: "chips", values: [contract.encoding] } },
    { term: t("csv.header"), value: { kind: "text", value: contract.header } },
    { term: t("csv.schema"), value: { kind: "chips", values: [contract.schema] } },
  ];
}

function contractSyntaxRows(overview: CsvOverview, t: Translate): EvidenceRow[] {
  const contract = overview.contract;
  return [
    { term: t("csv.delimiter"), rank: "lead", value: { kind: "code", value: contract.delimiter } },
    { term: t("csv.quote"), value: { kind: "text", value: contract.quote } },
    { term: t("csv.escape"), value: { kind: "text", value: contract.escape } },
    { term: t("csv.comments"), value: { kind: "text", value: contract.comments } },
  ];
}

function contractLogicalRows(overview: CsvOverview, t: Translate): EvidenceRow[] {
  return [
    {
      term: t("csv.headerFields"),
      rank: "lead",
      value: overview.fields.length > 0
        ? { kind: "chips", values: overview.fields }
        : { kind: "missing", label: t("csv.noRetainedFields") },
    },
    { term: t("csv.emptyField"), value: { kind: "text", value: overview.contract.emptyField } },
    { term: t("csv.recordEnding"), value: { kind: "code", value: overview.recordEnding } },
    { term: t("csv.utf8Bom"), value: { kind: "text", value: overview.bom } },
  ];
}
