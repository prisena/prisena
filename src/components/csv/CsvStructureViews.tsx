import type { CsvFileRoute, CsvInspectorData } from "../../types";
import { useI18n } from "../../i18n";
import { OverviewMetricStrip } from "../primitives/OverviewMetrics";
import { StructureLedger } from "../primitives/StructureLedger";
import type { EvidenceGroup } from "../primitives/structureEvidence";
import { TargetHeader } from "../primitives/TargetHeader";

export function CsvStructureView({ data, route }: {
  data: CsvInspectorData;
  route: CsvFileRoute;
}) {
  const { formats, t } = useI18n();
  const overview = data.overview;
  if (!overview) return null;
  if (route.page === "overview") {
    return (
      <div className="overview-panel csv-overview-panel">
        <TargetHeader overview={overview} />
        <OverviewMetricStrip
          metrics={[
            {
              id: "rows",
              icon: "results",
              tone: "data",
              label: t("csv.rows"),
              value: formats.compact(overview.rowCount),
              detail: t("csv.rowsDetail", { count: formats.number(overview.rowCount) }),
            },
            {
              id: "columns",
              icon: "schema",
              tone: "schema",
              label: t("csv.columns"),
              value: formats.number(overview.columnCount),
              detail: t("csv.columnsDetail"),
            },
            {
              id: "record-ending",
              icon: "page",
              tone: "data-file",
              label: t("csv.recordEnding"),
              value: overview.recordEnding,
              detail: t("csv.recordEndingDetail"),
            },
            {
              id: "file-size",
              icon: "csv",
              tone: "file",
              label: t("overview.fileSize"),
              value: formats.bytes(overview.fileSize),
              detail: t("csv.fileSizeDetail"),
            },
          ]}
        />
        <StructureLedger
          label={t("csv.overviewLedger", { source: overview.sourceName })}
          groups={csvOverviewGroups(overview, t)}
        />
      </div>
    );
  }
  return (
    <div className="native-detail-page csv-contract-page">
      <StructureLedger
        label={t("csv.contractLedger", { source: overview.sourceName })}
        groups={csvContractGroups(overview, t)}
      />
    </div>
  );
}

function csvOverviewGroups(
  overview: NonNullable<CsvInspectorData["overview"]>,
  t: ReturnType<typeof useI18n>["t"],
): EvidenceGroup[] {
  const contract = overview.contract;
  return [
    {
      id: "csv-read-contract",
      icon: "csv",
      tone: "file",
      title: t("csv.readContract"),
      subtitle: t("csv.readContractSubtitle"),
      rows: [
        {
          term: t("csv.contract"),
          rank: "lead",
          value: { kind: "code", value: contract.contractId },
        },
        { term: t("csv.encoding"), value: { kind: "chips", values: [contract.encoding] } },
        { term: t("csv.schema"), value: { kind: "chips", values: [contract.schema] } },
        {
          term: t("overview.revisionBinding"),
          rank: "trace",
          value: { kind: "text", value: t("csv.verifiedAtOpen") },
        },
      ],
    },
    {
      id: "csv-logical-rows",
      icon: "results",
      tone: "data",
      title: t("csv.logicalRows"),
      subtitle: t("csv.logicalRowsSubtitle"),
      rows: [
        {
          term: t("csv.rows"),
          rank: "lead",
          value: { kind: "count", value: overview.rowCount },
        },
        { term: t("csv.columns"), value: { kind: "count", value: overview.columnCount } },
        {
          term: t("csv.headerFields"),
          value: overview.fields.length > 0
            ? { kind: "chips", values: overview.fields }
            : { kind: "missing", label: t("csv.noRetainedFields") },
        },
        { term: t("csv.emptyField"), value: { kind: "text", value: contract.emptyField } },
      ],
    },
    {
      id: "csv-text-envelope",
      icon: "dataFile",
      tone: "file",
      title: t("csv.textEnvelope"),
      subtitle: t("csv.textEnvelopeSubtitle"),
      rows: [
        {
          term: t("csv.recordEnding"),
          rank: "lead",
          value: { kind: "code", value: overview.recordEnding },
        },
        { term: t("csv.utf8Bom"), value: { kind: "text", value: overview.bom } },
        { term: t("csv.delimiter"), value: { kind: "code", value: contract.delimiter } },
        { term: t("csv.quote"), value: { kind: "text", value: contract.quote } },
      ],
    },
  ];
}

function csvContractGroups(
  overview: NonNullable<CsvInspectorData["overview"]>,
  t: ReturnType<typeof useI18n>["t"],
): EvidenceGroup[] {
  const contract = overview.contract;
  return [
    {
      id: "csv-contract-identity",
      icon: "csv",
      tone: "file",
      title: t("csv.contractIdentity"),
      subtitle: t("csv.contractIdentitySubtitle"),
      rows: [
        {
          term: t("csv.contract"),
          rank: "lead",
          value: { kind: "code", value: contract.contractId },
        },
        { term: t("csv.encoding"), value: { kind: "chips", values: [contract.encoding] } },
        { term: t("csv.header"), value: { kind: "text", value: contract.header } },
        { term: t("csv.schema"), value: { kind: "chips", values: [contract.schema] } },
      ],
    },
    {
      id: "csv-contract-syntax",
      icon: "page",
      tone: "page",
      title: t("csv.syntax"),
      subtitle: t("csv.syntaxSubtitle"),
      rows: [
        {
          term: t("csv.delimiter"),
          rank: "lead",
          value: { kind: "code", value: contract.delimiter },
        },
        { term: t("csv.quote"), value: { kind: "text", value: contract.quote } },
        { term: t("csv.escape"), value: { kind: "text", value: contract.escape } },
        { term: t("csv.comments"), value: { kind: "text", value: contract.comments } },
      ],
    },
    {
      id: "csv-contract-logical",
      icon: "schema",
      tone: "schema",
      title: t("csv.logicalInterpretation"),
      subtitle: t("csv.logicalInterpretationSubtitle"),
      rows: [
        {
          term: t("csv.headerFields"),
          rank: "lead",
          value: overview.fields.length > 0
            ? { kind: "chips", values: overview.fields }
            : { kind: "missing", label: t("csv.noRetainedFields") },
        },
        { term: t("csv.emptyField"), value: { kind: "text", value: contract.emptyField } },
        { term: t("csv.recordEnding"), value: { kind: "code", value: overview.recordEnding } },
        { term: t("csv.utf8Bom"), value: { kind: "text", value: overview.bom } },
      ],
    },
  ];
}
