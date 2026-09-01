import type { IcebergPageKind, IcebergTableRoute } from "../../types";

/**
 * The Iceberg table's stable presentation vocabulary.
 *
 * Iceberg's Outline node ids were written out twice — once by the navigation
 * projection that creates the nodes and once by the ancestor derivation that
 * reveals them — as bare template strings on both sides. Two copies of
 * `iceberg-artifact:${ref}` agree only for as long as nobody edits one, and a
 * disagreement is invisible: the tree still draws, the reveal simply stops
 * finding the node the reader just opened. This module is the one place that
 * spells them, in the shape `paimonInformationArchitecture` already proved.
 *
 * Nothing here is shared with another format. An Iceberg Manifest is not a
 * Paimon Manifest and never becomes one by being reachable through the same
 * card grammar (ADR-0082).
 */

/** A route root the reader can reach without any retained evidence. */
export type IcebergStableDestinationId =
  | "iceberg-snapshot"
  | "iceberg-schema"
  | "iceberg-partition-specs"
  | "iceberg-sort-orders"
  | "iceberg-occurrences"
  | "iceberg-artifacts"
  | "iceberg-files"
  | "iceberg-retained-values";

/** The stable page each destination opens, and the account it lists. */
export const ICEBERG_DESTINATIONS: readonly {
  id: IcebergStableDestinationId;
  page: Extract<
    IcebergTableRoute,
    { page: "bound-snapshot" | "schema" | "partition-specs" | "sort-orders"
      | "manifest-occurrences" | "manifest-artifacts" | "file-identities" }
  >["page"] | null;
  kind: IcebergPageKind;
}[] = [
  { id: "iceberg-snapshot", page: "bound-snapshot", kind: "snapshotSummary" },
  { id: "iceberg-schema", page: "schema", kind: "schemaFields" },
  { id: "iceberg-partition-specs", page: "partition-specs", kind: "partitionSpecs" },
  { id: "iceberg-sort-orders", page: "sort-orders", kind: "sortOrders" },
  { id: "iceberg-occurrences", page: "manifest-occurrences", kind: "manifestOccurrences" },
  { id: "iceberg-artifacts", page: "manifest-artifacts", kind: "manifestArtifacts" },
  { id: "iceberg-files", page: "file-identities", kind: "fileIdentities" },
  // Retained values are reachable only through the rows that name them, so the
  // grouping node opens no page of its own.
  { id: "iceberg-retained-values", page: null, kind: "retainedValues" },
];

const STABLE_IDS: ReadonlySet<string> = new Set<string>([
  "file",
  ...ICEBERG_DESTINATIONS.map((destination) => destination.id),
  "query",
]);

/** Stable route roots only; retained occurrence/identity rows belong to Outline. */
export function isStableIcebergNavigationId(id: string): boolean {
  return STABLE_IDS.has(id);
}

/** The stable destination a page belongs under, or null when it has no listing. */
export function icebergDestinationForPage(
  page: IcebergTableRoute,
): IcebergStableDestinationId | null {
  switch (page.page) {
    case "bound-snapshot": return "iceberg-snapshot";
    case "schema": return "iceberg-schema";
    case "partition-specs": return "iceberg-partition-specs";
    case "sort-orders": return "iceberg-sort-orders";
    case "manifest-occurrences":
    case "manifest-occurrence": return "iceberg-occurrences";
    case "manifest-artifacts":
    case "manifest":
    case "manifest-entry": return "iceberg-artifacts";
    case "file-identities":
    case "file-identity": return "iceberg-files";
    case "retained-value": return "iceberg-retained-values";
    case "overview": return null;
  }
}

/**
 * The Outline node id for one retained row.
 *
 * Written here rather than at each call site because the projection that
 * creates a node and the derivation that reveals it are in different modules,
 * and a template string in both is a contract nothing checks.
 */
export const icebergOutlineId = {
  occurrence: (occurrenceRef: string) => `iceberg-occurrence:${occurrenceRef}`,
  artifact: (manifestRef: string) => `iceberg-artifact:${manifestRef}`,
  entry: (entryRef: string) => `iceberg-entry:${entryRef}`,
  identity: (identityRef: string) => `iceberg-file:${identityRef}`,
  retainedValue: (valueRef: string) => `iceberg-retained:${valueRef}`,
  memberSchema: (identityRef: string) => `iceberg-member-schema:${identityRef}`,
  memberRowGroups: (identityRef: string) => `iceberg-member-row-groups:${identityRef}`,
  memberRowGroup: (identityRef: string, rowGroup: number) => (
    `iceberg-member-row-group:${identityRef}:${rowGroup}`
  ),
  memberColumn: (identityRef: string, rowGroup: number, column: number) => (
    `iceberg-member-column:${identityRef}:${rowGroup}:${column}`
  ),
  memberPage: (
    identityRef: string,
    rowGroup: number,
    column: number,
    parquetPage: number,
  ) => `iceberg-member-page:${identityRef}:${rowGroup}:${column}:${parquetPage}`,
  memberStored: (
    identityRef: string,
    rowGroup: number,
    column: number,
    parquetPage: number,
  ) => `iceberg-member-stored:${identityRef}:${rowGroup}:${column}:${parquetPage}`,
  memberOrcSchema: (identityRef: string) => `iceberg-member-orc-schema:${identityRef}`,
  memberOrcStripes: (identityRef: string) => `iceberg-member-orc-stripes:${identityRef}`,
  memberOrcStripe: (identityRef: string, stripe: number) => (
    `iceberg-member-orc-stripe:${identityRef}:${stripe}`
  ),
  memberOrcStream: (identityRef: string, stripe: number, stream: number) => (
    `iceberg-member-orc-stream:${identityRef}:${stripe}:${stream}`
  ),
  memberOrcStored: (identityRef: string, stripe: number, stream: number) => (
    `iceberg-member-orc-stored:${identityRef}:${stripe}:${stream}`
  ),
  memberAvroHeader: (identityRef: string) => `iceberg-member-avro-header:${identityRef}`,
  memberAvroSchema: (identityRef: string) => `iceberg-member-avro-schema:${identityRef}`,
  memberAvroBlocks: (identityRef: string) => `iceberg-member-avro-blocks:${identityRef}`,
  memberAvroBlock: (identityRef: string, block: number) => (
    `iceberg-member-avro-block:${identityRef}:${block}`
  ),
  memberAvroStored: (identityRef: string, block: number) => (
    `iceberg-member-avro-stored:${identityRef}:${block}`
  ),
  /** A node standing in for a read still in flight (ADR-0074). */
  loading: (id: string) => `${id}:loading`,
} as const;

/**
 * Every Outline ancestor a Route stands under, deepest last.
 *
 * Derived from the Route alone. A reveal that had to wait for evidence would
 * collapse the tree under the reader while the page they asked for was still
 * arriving, so the path a node sits on is a property of the address rather than
 * of what the address turned out to hold.
 */
export function icebergStableAncestorIds(page: IcebergTableRoute): string[] {
  if (page.page === "overview") return [];
  if (page.page === "manifest-occurrence") return ["file", "iceberg-occurrences"];
  if (page.page === "manifest" || page.page === "manifest-entry") {
    return [
      "file",
      "iceberg-artifacts",
      ...(page.page === "manifest-entry"
        ? [icebergOutlineId.artifact(page.manifestRef)]
        : []),
    ];
  }
  if (page.page === "file-identity") return fileIdentityAncestorIds(page);
  if (page.page === "retained-value") return ["file", "iceberg-retained-values"];
  return icebergDestinationForPage(page) ? ["file"] : [];
}

/**
 * A member artifact's ancestry, which continues into whichever physical format
 * the identity honestly is. The identity node itself is always an ancestor: a
 * Parquet row group inside an Iceberg data file is reached *through* that file,
 * never beside it.
 */
function fileIdentityAncestorIds(
  page: Extract<IcebergTableRoute, { page: "file-identity" }>,
): string[] {
  const identityRef = page.identityRef;
  const base = ["file", "iceberg-files", icebergOutlineId.identity(identityRef)];
  const nested = page.within;
  if (nested) {
    if (
      nested.page === "overview"
      || nested.page === "schema"
      || nested.page === "schema-field"
      || nested.page === "row-groups"
    ) {
      return base;
    }
    const rowGroups = icebergOutlineId.memberRowGroups(identityRef);
    if (nested.page === "row-group") return [...base, rowGroups];
    const rowGroup = icebergOutlineId.memberRowGroup(identityRef, nested.rowGroup);
    if (nested.page === "column-chunk") return [...base, rowGroups, rowGroup];
    const column = icebergOutlineId.memberColumn(
      identityRef,
      nested.rowGroup,
      nested.column,
    );
    if (nested.page === "page") return [...base, rowGroups, rowGroup, column];
    return [
      ...base,
      rowGroups,
      rowGroup,
      column,
      icebergOutlineId.memberPage(
        identityRef,
        nested.rowGroup,
        nested.column,
        nested.parquetPage,
      ),
    ];
  }
  if (page.physical?.kind === "orcFile") {
    const orc = page.physical.page;
    if (orc.page === "overview" || orc.page === "schema" || orc.page === "stripes") {
      return base;
    }
    const stripes = icebergOutlineId.memberOrcStripes(identityRef);
    const stripe = icebergOutlineId.memberOrcStripe(identityRef, orc.stripe);
    if (orc.page === "stripe") return [...base, stripes];
    if (
      orc.page === "stream"
      || orc.page === "stream-entries"
      || orc.page === "stream-stored-payload"
    ) {
      const stream = icebergOutlineId.memberOrcStream(identityRef, orc.stripe, orc.stream);
      return orc.page === "stream-stored-payload"
        ? [...base, stripes, stripe, stream]
        : [...base, stripes, stripe];
    }
    return [...base, stripes, stripe];
  }
  if (page.physical?.kind === "avroFile") {
    const avro = page.physical.page;
    if (avro.page === "block") {
      return [...base, icebergOutlineId.memberAvroBlocks(identityRef)];
    }
    if (avro.page === "block-stored-payload") {
      return [
        ...base,
        icebergOutlineId.memberAvroBlocks(identityRef),
        icebergOutlineId.memberAvroBlock(identityRef, avro.block),
      ];
    }
    // Header, schema and the block listing are the identity's own children, so
    // the identity is an ancestor of each. Stopping at the listing instead left
    // the identity collapsed and the revealed node hidden inside it.
    return base;
  }
  // The identity page's own node IS the identity, and a node is not its own
  // ancestor.
  return ["file", "iceberg-files"];
}
