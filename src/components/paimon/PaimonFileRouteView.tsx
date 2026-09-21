import type { ReactNode } from "react";
import { useI18n } from "../../i18n";
import { isBuiltInspectionFormat } from "../../buildSelection";
import { AccountCard } from "../primitives/AccountCard";
import type {
  AvroFileEvidence,
  AvroFileRoute,
  AvroInspectorData,
  InspectionRoute,
  InspectionSessionBinding,
  OrcFileEvidence,
  OrcFileRoute,
  OrcInspectorData,
  PaimonAccountDrills,
  PaimonCurrentRevisionSectionKey,
  PaimonDataFileFormat,
  PaimonDataFileIdentityItem,
  PaimonInspectorActions,
  PaimonInspectorData,
  PaimonTableRoute,
  ParquetFileRoute,
  ParquetInspectorData,
} from "../../types";
import {
  addressedParquetPage,
  addressedParquetSubjectKey,
  paimonAccountRequestForPage,
  paimonAccountRequestForRoute,
  paimonIndexLabelForRoute,
  paimonPartitionLabelForRoute,
  paimonRoute,
  paimonRouteMatchesAccountPage,
  parquetRoute,
  routeForPaimonBucketCoordinate,
  routeForPaimonChangelogEntry,
  routeForPaimonCurrentRevisionSection,
  routeForPaimonDataFileIdentity,
  routeForPaimonDeletionVector,
  routeForPaimonIndexEntry,
  routeForPaimonManifestEntry,
  routeForPaimonManifestOccurrence,
  routeForPaimonPartition,
  routeToParquetLevel,
} from "../../workbench/inspectionRoute";
import {
  formatPaimonPartitionValues,
  paimonAccountPageFailureForCollection,
  paimonAccountPageLimit,
  paimonAccountPageReadForCollection,
} from "../../workbench/paimonCurrentRevisionState";
import {
  inspectionPreviewScopeForRoute,
  parquetFilePreviewScope,
} from "../../workbench/previewScope";
import { paimonDataFileRevealPathForRoute } from "./paimonInformationArchitecture";
import { usePaimonQuickLookPicture } from "./PaimonQuickLookPicture";
import {
  PaimonOverviewPanel,
  PaimonSchemaTable,
  PaimonSnapshotPanel,
  type PaimonOverviewRevisionDestination,
} from "./PaimonStructureViews";
import {
  PaimonAbsentSubjectPage,
  PaimonAccountPageView,
  PaimonCapabilitiesView,
  PaimonCurrentRevisionView,
  PaimonDataFileIdentityPanel,
  PaimonRawValueWindowView,
  paimonDataFileClaims,
} from "./PaimonCurrentRevisionViews";
import {
  AvroFileAccounts,
  AvroStoredPayloadView,
  AvroStructureView,
  avroFileEvidenceClaims,
} from "../avro/AvroStructureViews";
import {
  OrcFileAccounts,
  OrcStoredPayloadView,
  OrcStructureView,
  orcFileEvidenceClaims,
} from "../orc/OrcStructureViews";
import { ParquetStructureView } from "../parquet/ParquetAccountPages";
import {
  pageDetailIsLoading,
  parquetArenaReads,
} from "../parquet/ParquetFileRouteView";
import { parquetQuickLookRoute } from "../parquet/quickLookParquet";
import type { ViewportHeight } from "../table/VirtualTable";
import {
  readCoverage,
  type AccountClaim,
  type AccountRead,
} from "../primitives/accountEvidence";
import {
  FormatRouteFrame as StructureRoutePage,
  formatActionIsPresented,
} from "../workbench/FormatRouteFrame";
import {
  formatFileRouteIsRequestable,
  formatFunctionIsRequestable,
  type FormatCapabilities,
  type FormatNativeActionProjection,
} from "../../formats/frontend/types";

export interface PaimonPresentationAdapter {
  projectPreview(
    capabilities: FormatCapabilities,
    route: PaimonTableRoute,
    resolvedChildFormat?: PaimonDataFileFormat | null,
  ): FormatNativeActionProjection<"preview">;
  projectQuickLook(
    capabilities: FormatCapabilities,
    route: PaimonTableRoute,
  ): FormatNativeActionProjection<"quickLook">;
  projectParquetPageIntrospect(
    capabilities: FormatCapabilities,
    route: PaimonTableRoute,
  ): FormatNativeActionProjection<"pageIntrospect">;
  projectOrcStreamIntrospect(
    capabilities: FormatCapabilities,
    route: PaimonTableRoute,
  ): FormatNativeActionProjection<"streamIntrospect">;
  projectAvroBlockDetail(
    capabilities: FormatCapabilities,
    route: PaimonTableRoute,
  ): FormatNativeActionProjection<"blockDetail">;
  resolveChildFormat(
    session: Pick<InspectionSessionBinding, "data">,
    route: Extract<PaimonTableRoute, { page: "data-file" }>,
  ): PaimonDataFileFormat | null;
}

function structureReadInFlight(
  busy: InspectionSessionBinding["ui"]["busy"],
): boolean {
  switch (busy) {
    case "row-groups":
    case "columns":
    case "pages":
    case "manifests":
      return true;
    default:
      return false;
  }
}

function MemberStructurePendingCard({
  ui,
  t,
}: {
  ui: InspectionSessionBinding["ui"];
  t: ReturnType<typeof useI18n>["t"];
}) {
  return (
    <AccountCard
      id="member-structure-pending"
      wide
      icon="dataFile"
      tone="data"
      title={t("route.memberStructureTitle")}
      bodyKind="none"
      question={t("route.readingFile")}
      coverage={readCoverage(sessionStructureRead(ui), { kind: "pending" })}
    />
  );
}

export function PaimonFileRouteView({
  session,
  formatCapabilities,
  data,
  actions,
  tableScroll,
  rememberTableScroll,
  onNavigate,
  frontend,
}: {
  session: InspectionSessionBinding;
  formatCapabilities: FormatCapabilities;
  data: PaimonInspectorData;
  actions: PaimonInspectorActions;
  tableScroll: number;
  rememberTableScroll(value: number): void;
  onNavigate(route: InspectionRoute): void;
  frontend: PaimonPresentationAdapter;
}) {
  const { formats, t } = useI18n();
  const { route, ui } = session;
  // Above the Route branches, because several of them return early and a
  // picture composed inside one would be a hook called conditionally. The pages
  // that state no picture simply drop it (ADR-0087).
  const picture = usePaimonQuickLookPicture({ route, data, actions, ui, onNavigate });
  if (route.root !== "file") return null;
  const page = route.file.kind === "paimonTable" ? route.file.page : null;
  const overview = data.overview;
  if (!page || !overview) return null;
  // Every Paimon Session carries a projection — the type says so and the only
  // producer builds one unconditionally. This used to be read through a cast
  // that widened the field to optional so three routes could guard on it,
  // which bought three unreachable loading pages and hid the fact that the
  // absences worth stating are inside the projection, not around it.
  const sessionProjection = data.sessionProjection;
  const tableHeight = "fill";
  const retainedJson = (kind: "snapshotJson" | "schemaJson") => {
    const projection = data.sessionProjection;
    const summary = kind === "snapshotJson"
      ? projection.currentRevision?.targetRevision.snapshotValue
      : projection.currentRevision?.targetRevision.schemaValue;
    const slot = projection.retainedText[kind];
    const loadedBytes = slot.committed === null
      ? 0
      : new TextEncoder().encode(slot.committed).byteLength;
    return {
      text: slot.committed,
      preview: summary?.previewUtf8 ?? null,
      pending: projection.currentRevisionRootPending || slot.pending,
      error: projection.currentRevision
        ? slot.error
        : projection.currentRevisionRootError,
      totalBytes: summary?.totalBytes ?? 0,
      loadedBytes,
      onRetry: () => void (projection.currentRevision
        ? actions.loadCurrentRevisionText(kind)
        : actions.loadCurrentRevisionRoot()),
    };
  };

  const tablePreviewScope = inspectionPreviewScopeForRoute(route);
  const atTableLevel = (content: ReactNode) => tablePreviewScope ? (
    <StructureRoutePage
      scope={tablePreviewScope}
      ui={ui}
      actions={actions}
      previewAdmission={frontend.projectPreview(formatCapabilities, page)}
    >
      {content}
    </StructureRoutePage>
  ) : content;

  /**
   * Where each retained Current Revision reading leads.
   *
   * The account views hand back the item a reader activated and nothing else,
   * so the Route vocabulary stays here — along with the two facts only this
   * layer holds: which bounded page the references were read out of, and which
   * partition label the Route already carries.
   */
  const retainedAccountPage = sessionProjection?.currentRevisionPage ?? null;
  const accountRequest = retainedAccountPage
    ? paimonAccountRequestForPage(retainedAccountPage)
    : undefined;
  const routeAccountRequest = paimonAccountRequestForRoute(route);
  const routeAccountFailure = paimonAccountPageFailureForCollection(
    sessionProjection.currentRevisionPageError,
    routeAccountRequest,
  );
  const routeAccountPending = paimonAccountPageReadForCollection(
    sessionProjection.currentRevisionPagePending,
    routeAccountRequest,
  );
  const functionAvailable = (functionId: Parameters<
    FormatCapabilities["capability"]
  >[0]) => formatFunctionIsRequestable(formatCapabilities, functionId);
  const manifestsAvailable = functionAvailable("paimon.manifests");
  const membershipAvailable = functionAvailable("paimon.membership");
  const layoutAvailable = functionAvailable("paimon.layout");
  const changelogAvailable = functionAvailable("paimon.changelog");
  const indexesAvailable = functionAvailable("paimon.indexes");
  const drills: PaimonAccountDrills = {
    ...(manifestsAvailable ? {
      openManifestOccurrence: (item) => onNavigate(routeForPaimonManifestOccurrence(item)),
      openManifestArtifact: (item) => void actions.loadCurrentRevisionPage({
        kind: "manifestEntries",
        parent: {
          kind: "manifestArtifact",
          manifestArtifactReference: item.manifestArtifactReference,
        },
        offset: 0,
        limit: paimonAccountPageLimit(),
      }),
      openManifestEntry: (item) => {
        const revealPath = paimonDataFileRevealPathForRoute(
          route,
          { kind: "manifestEntry", item },
        );
        onNavigate(routeForPaimonManifestEntry(
          item,
          accountRequest,
          revealPath.kind === "manifestEntry" ? revealPath : undefined,
        ));
      },
    } : {}),
    ...(membershipAvailable ? {
      openDataFileIdentity: (item) => onNavigate(
        routeForPaimonDataFileIdentity(
          item,
          accountRequest,
          paimonDataFileRevealPathForRoute(route),
        ),
      ),
      revealDataFileIdentity: (reference, source) => void actions.revealDataFileIdentity(
        reference,
        paimonDataFileRevealPathForRoute(route, source),
      ),
    } : {}),
    ...(layoutAvailable ? {
      openPartition: (item) => onNavigate(routeForPaimonPartition(
        item,
        item.typedValues.status === "available"
          ? formatPaimonPartitionValues(item.typedValues.values)
            || t("paimon.unpartitioned")
          : item.rawBinaryRowHex,
      )),
      openBucketCoordinate: (item) => onNavigate(routeForPaimonBucketCoordinate(
        item,
        paimonPartitionLabelForRoute(route, item.partitionReference),
      )),
    } : {}),
    ...(changelogAvailable ? {
      openChangelogEntry: (item) => onNavigate(
        routeForPaimonChangelogEntry(item, accountRequest),
      ),
    } : {}),
    ...(indexesAvailable ? {
      openIndexEntry: (item) => onNavigate(routeForPaimonIndexEntry(item)),
      openDeletionVector: (item) => onNavigate(
        routeForPaimonDeletionVector(
          item,
          accountRequest,
          paimonIndexLabelForRoute(route, item.indexEntryReference),
        ),
      ),
    } : {}),
  };
  const sectionNavigation = (key: PaimonCurrentRevisionSectionKey) => {
    const destination = routeForPaimonCurrentRevisionSection(key);
    return destination?.root === "file"
      && formatFileRouteIsRequestable(formatCapabilities, destination.file)
      ? () => onNavigate(destination)
      : undefined;
  };
  const overviewDestinationRoute = (
    destination: PaimonOverviewRevisionDestination,
  ): InspectionRoute => {
    switch (destination) {
      case "currentRevision":
        return { root: "file", file: paimonRoute({ page: "current-revision" }) };
      case "snapshot": return { root: "file", file: paimonRoute({ page: "snapshot" }) };
      case "schema": return { root: "file", file: paimonRoute({ page: "schema" }) };
      case "manifests":
        return routeForPaimonCurrentRevisionSection("manifestLedger")!;
      case "dataFiles": return routeForPaimonCurrentRevisionSection("activeFiles")!;
      case "layout": return routeForPaimonCurrentRevisionSection("layout")!;
      case "changelog": return routeForPaimonCurrentRevisionSection("changelog")!;
      case "indexes": return routeForPaimonCurrentRevisionSection("indexes")!;
    }
  };
  const canOpenOverviewDestination = (
    destination: PaimonOverviewRevisionDestination,
  ) => {
    const target = overviewDestinationRoute(destination);
    return target.root !== "file"
      || formatFileRouteIsRequestable(formatCapabilities, target.file);
  };
  const openOverviewRevisionDestination = (
    destination: PaimonOverviewRevisionDestination,
  ) => onNavigate(overviewDestinationRoute(destination));

  if (page.page === "overview") {
    return atTableLevel(
      // Same merge as the Parquet overview. Schema and Query keep their Outline
      // and Breadcrumb routes: no metric here names either of them, and giving
      // one a destination it does not describe would be worse than no shortcut.
      <PaimonOverviewPanel
        overview={overview}
        currentRevision={sessionProjection?.currentRevision}
        picture={picture}
        rootPending={sessionProjection?.currentRevisionRootPending ?? false}
        rootError={sessionProjection?.currentRevisionRootError ?? null}
        onOpenRevisionDestination={openOverviewRevisionDestination}
        canOpenRevisionDestination={canOpenOverviewDestination}
      />,
    );
  }
  if (page.page === "snapshot") {
    return atTableLevel(
      <PaimonSnapshotPanel
        overview={overview}
        retainedJson={retainedJson("snapshotJson")}
      />,
    );
  }
  if (page.page === "schema") {
    return atTableLevel(
      <PaimonSchemaTable
        overview={overview}
        retainedJson={retainedJson("schemaJson")}
      />,
    );
  }
  if (page.page === "current-revision") {
    return atTableLevel(
      <PaimonCurrentRevisionView
        data={data}
        actions={actions}
        onOpenSnapshot={canOpenOverviewDestination("snapshot")
          ? () => onNavigate(overviewDestinationRoute("snapshot"))
          : undefined}
        onOpenSchema={canOpenOverviewDestination("schema")
          ? () => onNavigate(overviewDestinationRoute("schema"))
          : undefined}
        onOpenManifests={sectionNavigation("manifestLedger")}
        onOpenDataFiles={sectionNavigation("activeFiles")}
        onOpenLayout={sectionNavigation("layout")}
        onOpenChangelog={sectionNavigation("changelog")}
        onOpenIndexes={sectionNavigation("indexes")}
      />,
    );
  }
  if (page.page === "capabilities") {
    return atTableLevel(
      <PaimonCapabilitiesView data={data} actions={actions} />,
    );
  }
  if (page.page !== "data-file") {
    const accountPage = sessionProjection.currentRevisionPage;
    return atTableLevel(
      <PaimonAccountPageView
        data={data}
        actions={actions}
        drills={drills}
        // The Layout Routes are the ones that address a node with members to
        // cross. Every other account page here lists metadata about the
        // Revision, which is not a partition of its stored weight.
        picture={page.page === "layout" && page.partitionReference ? picture : undefined}
        // Whether the retained page answers this Route is a Route question, and
        // the page view already knows how to say "not yet" without leaving.
        routePageRequest={routeAccountRequest}
        routePageStale={Boolean(
          accountPage
          && routeAccountRequest
          && !paimonRouteMatchesAccountPage(route, accountPage),
        )}
        selectedManifestEntryReference={page.page === "manifest-entry"
          ? page.manifestEntryReference
          : null}
        selectedChangelogEntryReference={page.page === "changelog"
          ? page.manifestEntryReference ?? null
          : null}
        selectedDeletionVectorReference={page.page === "deletion-vector"
          ? page.declarationReference
          : null}
      />,
    );
  }

  const identityPage = sessionProjection.currentRevisionPage;
  const identity = identityPage?.kind === "dataFileIdentities"
    ? identityPage.items.find((item) => (
        item.dataFileIdentityReference === page.dataFileIdentityReference
      ))
    : undefined;
  if (!identity) {
    // Three different absences wore one loading page here. The identity lives
    // in the account page, so an identity the Session cannot resolve means
    // that page is in flight, failed, or landed without this file in it — and
    // the last of those is a settled reading about a window, not a wait.
    return (
      <PaimonAbsentSubjectPage
        className="paimon-data-file-page"
        icon="dataFile"
        tone="data"
        kind={t("paimon.dataFileKind")}
        // Both labels are optional on this Route, and a Route with neither
        // genuinely has no name to give — saying so beats inventing one.
        name={page.dataFileName
          ?? page.dataFileIdentityReference
          ?? t("inspector.notReported")}
        title={t("paimon.dataFileKind")}
        question={routeAccountPending
          ? t("paimon.accountPageLoading")
          : undefined}
        coverage={routeAccountPending
          ? { kind: "pending" }
          : routeAccountFailure
            ? {
                kind: "unavailable",
                reason: routeAccountFailure,
              }
            : { kind: "notRetained", reason: t("paimon.dataFileOutsidePage") }}
      />
    );
  }

  const resolvedChildFormat = frontend.resolveChildFormat(session, page);

  // The nested levels genuinely are Parquet levels; there is no Parquet
  // overview, because the subject is a file inside a table rather than a
  // standalone Target.
  const nested: ParquetInspectorData | null = data.nested
    ? {
        targetKind: "parquetFile",
        overview: null,
        quickLook: data.quickLook,
        ...data.nested,
        pageDetail: data.pageDetail,
        preview: data.preview,
        query: data.query,
      }
    : null;
  const nestedOrc: (OrcInspectorData & { fileEvidence: OrcFileEvidence | null }) | null = data.nestedOrc
    ? {
        targetKind: "orcFile",
        overview: null,
        quickLook: data.quickLook,
        ...data.nestedOrc,
        query: data.query,
      }
    : null;
  const nestedAvro: (AvroInspectorData & { fileEvidence: AvroFileEvidence | null }) | null = data.nestedAvro
    ? {
        targetKind: "avroFile",
        overview: null,
        quickLook: data.quickLook,
        ...data.nestedAvro,
        query: data.query,
      }
    : null;
  const within = addressedParquetPage(route);
  const physical = page.physical ?? null;
  const orcStreamPage = physical?.kind === "orcFile"
    && physical.page.page === "stream"
    ? physical.page
    : null;
  const orcStoredPayloadPage = physical?.kind === "orcFile"
    && physical.page.page === "stream-stored-payload"
    ? physical.page
    : null;
  const avroBlockPage = physical?.kind === "avroFile"
    && physical.page.page === "block"
    ? physical.page
    : null;
  const avroStoredPayloadPage = physical?.kind === "avroFile"
    && physical.page.page === "block-stored-payload"
    ? physical.page
    : null;
  const subjectKey = addressedParquetSubjectKey(route);
  // A data file the walk refused, or one whose format this slice cannot open,
  // has no readable rows, so it gets no preview control rather than one that
  // would always fail.
  // A data file the walk did not authorize has no readable rows; the Data file
  // panel already says why, so the page shows its structure without a control.
  const scope = page.fileReference !== null
    && within?.page !== "page-stored-payload"
    ? physical
      ? { kind: "file" as const }
      : parquetFilePreviewScope(within ?? { page: "overview" })
    : null;
  const content = dataFileRouteContent({
    frontend,
    formatCapabilities,
    identity,
    formats,
    dataFilePage: page,
    rawValueView: (
      <PaimonRawValueWindowView
        data={data}
        expectedReference={"rawRetainedValueReference" in identity.statistics
          ? identity.statistics.rawRetainedValueReference
          : null}
        evidenceLabel={t("paimon.statistics")}
      />
    ),
    nested,
    nestedOrc,
    nestedAvro,
    physical,
    within,
    ownerKey: session.tab.tabId,
    subjectKey,
    ui,
    actions,
    tableHeight,
    tableScroll,
    rememberTableScroll,
    t,
    route,
    onNavigate,
  });
  if (!scope) return content;

  return (
    <StructureRoutePage
      scope={scope}
      ui={ui}
      actions={actions}
      previewAdmission={frontend.projectPreview(
        formatCapabilities,
        page,
        resolvedChildFormat,
      )}
      introspect={within?.page === "page"
        ? {
            admission: frontend.projectParquetPageIntrospect(
              formatCapabilities,
              page,
            ),
            busy: Boolean(nested && subjectKey && pageDetailIsLoading(
              nested.pageDetail,
              subjectKey,
              within.rowGroup,
              within.column,
              within.parquetPage,
            )),
            onInvoke: () => void actions.loadParquetPageDetail(
              within.rowGroup,
              within.column,
              within.parquetPage,
            ),
          }
          : undefined}
    >
      {content}
    </StructureRoutePage>
  );
}

/** The structural content at a data file, before the preview shell wraps it. */
/**
 * What the decoder read out of a nested data file, shaped for the two places
 * it shows.
 *
 * One discriminant. This used to be two parallel conditionals repeating the
 * same nestedOrc-then-nestedAvro cascade — one building the accounts, one the
 * claims — and an edit to one arm silently desynchronized the other.
 *
 * `pageClaims` carries the drills (the file's own page offers "Browse N native
 * Stripes", the same affordance a standalone Target's overview has); `claims`
 * is the identical readings undrilled, because a listing that states its own
 * denominator must not offer a drill to itself.
 */
function decodedFileEvidence({
  nestedOrc,
  nestedAvro,
  formats,
  t,
  openPhysical,
  canOpenPhysical,
}: {
  nestedOrc: (OrcInspectorData & { fileEvidence: OrcFileEvidence | null }) | null;
  nestedAvro: (AvroInspectorData & { fileEvidence: AvroFileEvidence | null }) | null;
  formats: ReturnType<typeof useI18n>["formats"];
  t: ReturnType<typeof useI18n>["t"];
  openPhysical(physicalRoute: NonNullable<
    Extract<PaimonTableRoute, { page: "data-file" }>["physical"]
  >): void;
  canOpenPhysical(physicalRoute: NonNullable<
    Extract<PaimonTableRoute, { page: "data-file" }>["physical"]
  >): boolean;
}): {
  accounts: ReactNode;
  pageClaims: readonly AccountClaim[];
  claims: readonly AccountClaim[];
} | null {
  if (nestedOrc?.fileEvidence) {
    const evidence = nestedOrc.fileEvidence;
    return {
      accounts: <OrcFileAccounts evidence={evidence} />,
      pageClaims: orcFileEvidenceClaims({
        evidence,
        formats,
        t,
        onOpenSchema: canOpenPhysical({ kind: "orcFile", page: { page: "schema" } })
          ? () => openPhysical({ kind: "orcFile", page: { page: "schema" } })
          : undefined,
        onOpenStripes: canOpenPhysical({ kind: "orcFile", page: { page: "stripes" } })
          ? () => openPhysical({ kind: "orcFile", page: { page: "stripes" } })
          : undefined,
      }),
      claims: orcFileEvidenceClaims({ evidence, formats, t }),
    };
  }
  if (nestedAvro?.fileEvidence) {
    const evidence = nestedAvro.fileEvidence;
    return {
      accounts: <AvroFileAccounts evidence={evidence} />,
      pageClaims: avroFileEvidenceClaims({
        evidence,
        formats,
        t,
        onOpenSchema: canOpenPhysical({ kind: "avroFile", page: { page: "schema" } })
          ? () => openPhysical({ kind: "avroFile", page: { page: "schema" } })
          : undefined,
        onOpenBlocks: canOpenPhysical({ kind: "avroFile", page: { page: "blocks" } })
          ? () => openPhysical({ kind: "avroFile", page: { page: "blocks" } })
          : undefined,
      }),
      claims: avroFileEvidenceClaims({ evidence, formats, t }),
    };
  }
  return null;
}

function dataFileRouteContent({
  frontend,
  formatCapabilities,
  identity,
  formats,
  dataFilePage,
  rawValueView,
  nested,
  nestedOrc,
  nestedAvro,
  physical,
  within,
  ownerKey,
  subjectKey,
  ui,
  actions,
  tableHeight,
  tableScroll,
  rememberTableScroll,
  t,
  route,
  onNavigate,
}: {
  frontend: PaimonPresentationAdapter;
  formatCapabilities: FormatCapabilities;
  identity: PaimonDataFileIdentityItem;
  /**
   * The data file level this content is for. It arrives narrowed rather than
   * re-derived from the Route, because re-deriving it produced a `null` the
   * caller had already ruled out — and two loading pages guarding against it.
   */
  formats: ReturnType<typeof useI18n>["formats"];
  dataFilePage: Extract<PaimonTableRoute, { page: "data-file" }>;
  rawValueView: ReactNode;
  nested: ParquetInspectorData | null;
  nestedOrc: (OrcInspectorData & { fileEvidence: OrcFileEvidence | null }) | null;
  nestedAvro: (AvroInspectorData & { fileEvidence: AvroFileEvidence | null }) | null;
  physical: Extract<PaimonTableRoute, { page: "data-file" }>["physical"];
  within: ParquetFileRoute | null;
  ownerKey: string;
  subjectKey: string | null;
  ui: InspectionSessionBinding["ui"];
  actions: PaimonInspectorActions;
  tableHeight: ViewportHeight;
  tableScroll: number;
  rememberTableScroll(value: number): void;
  t: ReturnType<typeof useI18n>["t"];
  route: InspectionRoute;
  onNavigate(route: InspectionRoute): void;
}): ReactNode {
  const parquetPageIntrospect = frontend.projectParquetPageIntrospect(
    formatCapabilities,
    dataFilePage,
  );
  const orcStreamIntrospect = frontend.projectOrcStreamIntrospect(
    formatCapabilities,
    dataFilePage,
  );
  const avroBlockDetail = frontend.projectAvroBlockDetail(
    formatCapabilities,
    dataFilePage,
  );
  const parquetPageIntrospectAvailable = formatActionIsPresented(parquetPageIntrospect);
  const orcStreamIntrospectAvailable = formatActionIsPresented(orcStreamIntrospect);
  const avroBlockDetailAvailable = formatActionIsPresented(avroBlockDetail);
  const standaloneReference = identity.structureAvailability.status === "available"
    ? dataFilePage.fileReference ?? identity.fileReference
    : null;
  // The two provenances about this one file, derived beside each other so a
  // page cannot show one without the other being in scope. `declared` is what
  // the Revision's Manifest records; `decoded` is what the file's own decoder
  // read, present once the staged child's evidence has arrived.
  const declaredClaims = paimonDataFileClaims({ identity, formats, t });
  const openPhysical = (physicalRoute: NonNullable<
    Extract<PaimonTableRoute, { page: "data-file" }>["physical"]
  >) => onNavigate({
    root: "file",
    file: paimonRoute({ ...dataFilePage, within: null, physical: physicalRoute }),
  });
  const canOpenPhysical = (physicalRoute: NonNullable<
    Extract<PaimonTableRoute, { page: "data-file" }>["physical"]
  >) => formatFileRouteIsRequestable(
    formatCapabilities,
    paimonRoute({ ...dataFilePage, within: null, physical: physicalRoute }),
  );
  const childStructureAvailable = identity.fileFormat === "orc"
    ? formatFunctionIsRequestable(formatCapabilities, "paimon.child.orc.structure")
    : identity.fileFormat === "avro"
      ? formatFunctionIsRequestable(formatCapabilities, "paimon.child.avro.structure")
      : true;
  const decoded = childStructureAvailable
    ? decodedFileEvidence({
        nestedOrc,
        nestedAvro,
        formats,
        t,
        openPhysical,
        canOpenPhysical,
      })
    : null;
  // The way out of a nested file, on the level whose subject it acts on. The
  // Manifest's identity record is a different subject: it says what the
  // Revision claims about this file, not what the file is.
  const standaloneTargetAvailable = isBuiltInspectionFormat(identity.fileFormat)
    && (identity.fileFormat !== "parquet" || formatFileRouteIsRequestable(
      formatCapabilities,
      parquetRoute({ page: "overview" }),
    ));
  const openStandalone = standaloneReference !== null
    && identity.membership === "active"
    && standaloneTargetAvailable
    ? () => void actions.openDataFileReferenceAsTarget(standaloneReference)
    : undefined;
  if (physical?.kind === "orcFile" && physical.page.page !== "overview") {
    if (physical.page.page === "stream-stored-payload") {
      const storedPage = physical.page;
      return (
        <>
          <OrcStoredPayloadView
            data={nestedOrc ?? {
              targetKind: "orcFile",
              overview: null,
              quickLook: {},
              schema: null,
              stripes: null,
              columns: {},
              streams: {},
              streamDetails: {},
              streamDetail: null,
              preview: null,
              pageDetail: null,
              query: null,
            }}
            stripe={storedPage.stripe}
            stream={storedPage.stream}
          />
        </>
      );
    }
    const streamPage = physical.page.page === "stream" ? physical.page : null;
    return (
      <>
        {/* No `read` here on purpose. `sessionStructureRead` answers for the
          * Session's one busy token, and on a Paimon Route that token can be
          * `manifests` — an Outline fetch with nothing to do with this file's
          * arena. Handing it to the format view would make an out-of-window
          * Stripe claim to be loading whenever the reader expands a manifest
          * node. A walk that genuinely failed is reported one level up, where
          * the arena itself is absent. */}
        {nestedOrc
          ? (
              <OrcStructureView
                hostClaims={decoded?.claims ?? declaredClaims}
                data={nestedOrc}
                actions={actions}
                route={physical.page}
                scrollTop={tableScroll}
                onScrollTopChange={rememberTableScroll}
                streamIntrospectAvailable={orcStreamIntrospectAvailable}
                onOpenStoredPayload={streamPage && orcStreamIntrospectAvailable
                  ? () => onNavigate({
                      root: "file",
                      file: paimonRoute({
                        ...dataFilePage,
                        within: null,
                        physical: {
                          kind: "orcFile",
                          page: {
                            page: "stream-stored-payload",
                            stripe: streamPage.stripe,
                            stream: streamPage.stream,
                          },
                        },
                      }),
                    })
                  : undefined}
              />
            )
          : nestedStructurePending(identity, ui, t)}
      </>
    );
  }
  if (physical?.kind === "avroFile" && physical.page.page !== "overview") {
    if (physical.page.page === "block-stored-payload") {
      const storedPage = physical.page;
      return (
        <>
          <AvroStoredPayloadView
            data={nestedAvro ?? {
              targetKind: "avroFile",
              overview: null,
              quickLook: {},
              header: null,
              schema: null,
              blocks: null,
              blockDetails: {},
              blockDetail: null,
              preview: null,
              pageDetail: null,
              query: null,
            }}
            block={storedPage.block}
          />
        </>
      );
    }
    const blockPage = physical.page.page === "block" ? physical.page : null;
    const navigateAvroPhysical = (page: AvroFileRoute) => {
      onNavigate({
        root: "file",
        file: paimonRoute({
          ...dataFilePage,
          within: null,
          physical: { kind: "avroFile", page },
        }),
      });
    };
    return (
      <>
        {/* No `read` here on purpose. `sessionStructureRead` answers for the
          * Session's one busy token, and on a Paimon Route that token can be
          * `manifests` — an Outline fetch with nothing to do with this file's
          * arena. Handing it to the format view would make an out-of-window
          * Block claim to be loading whenever the reader expands a manifest
          * node. A walk that genuinely failed is reported one level up, where
          * the arena itself is absent. */}
        {nestedAvro
          ? (
              <AvroStructureView
                hostClaims={decoded?.claims ?? declaredClaims}
                data={nestedAvro}
                actions={actions}
                route={physical.page}
                scrollTop={tableScroll}
                onScrollTopChange={rememberTableScroll}
                onOpenSchema={() => navigateAvroPhysical({ page: "schema" })}
                onOpenBlocks={() => navigateAvroPhysical({ page: "blocks" })}
                blockDetailAvailable={avroBlockDetailAvailable}
                onOpenStoredPayload={blockPage && avroBlockDetailAvailable
                  ? () => navigateAvroPhysical({
                      page: "block-stored-payload",
                      block: blockPage.block,
                    })
                  : undefined}
                onSchemaPageChange={actions.loadAvroSchemaPage}
                onBlockPageChange={actions.loadAvroBlockPage}
              />
            )
          : nestedStructurePending(identity, ui, t)}
      </>
    );
  }
  if (!within || !nested) {
    // `nested` is null on this path by construction, so there is no retained
    // Row Group window to show — only the file's own identity and statistics.
    // The retained raw value goes inside the panel's own page rather than
    // beside it: a card composed outside the shell has no identity band and
    // falls into whatever grid the caller happens to provide.
    const parquetRoot = identity.fileFormat === "parquet";
    return (
      <PaimonDataFileIdentityPanel
        identity={identity}
        // Raw retained values belong to the membership account. A child Route
        // may temporarily fall back to this identity while its own arena is
        // loading, but it must not expose a membership action that runtime
        // admission will reject for that Route.
        actions={within === null && physical === null
          && (standaloneReference || parquetRoot)
          ? actions
          : undefined}
        decodedAccounts={decoded?.accounts}
        decodedClaims={decoded?.pageClaims}
        onOpenStandalone={openStandalone}
      >
        {parquetRoot ? rawValueView : null}
      </PaimonDataFileIdentityPanel>
    );
  }

  // The nested Parquet levels are the same Parquet, so they are the same
  // pages. Composing them a second time here is what let the standalone and
  // in-Paimon readings of one row group drift apart, and it is also what made
  // every level restate the parent identity the Breadcrumb already carries.
  return (
    <ParquetStructureView
      hostClaims={declaredClaims}
      data={nested}
      route={within}
      actions={actions}
      ownerKey={ownerKey}
      subjectKey={subjectKey ?? identity.dataFileIdentityReference}
      fileReference={dataFilePage.fileReference ?? undefined}
      quickLookExpanded={ui.quickLookExpanded}
      quickLookHover={ui.quickLookHover}
      quickLookAvailable={formatActionIsPresented(frontend.projectQuickLook(
        formatCapabilities,
        dataFilePage,
      ))}
      canOpenRoute={(destination) => {
        const target = routeToParquetLevel(route, destination);
        return target.root === "file"
          && formatFileRouteIsRequestable(formatCapabilities, target.file);
      }}
      onOpenQuickLookIdentity={(quickLookIdentity) => {
        const level = parquetQuickLookRoute(quickLookIdentity);
        if (level) onNavigate(routeToParquetLevel(route, level));
      }}
      reads={parquetArenaReads(ui, actions, within)}
      scrollTop={tableScroll}
      onScrollTopChange={rememberTableScroll}
      onOpenSchemaField={(fieldId) => onNavigate(routeToParquetLevel(route, {
        page: "schema-field",
        fieldId,
      }))}
      onOpenStoredPayload={within.page === "page" && parquetPageIntrospectAvailable
        ? () => onNavigate(routeToParquetLevel(route, {
            page: "page-stored-payload",
            rowGroup: within.rowGroup,
            column: within.column,
            parquetPage: within.parquetPage,
          }))
        : undefined}
    />
  );
}

function rowGroupOf(page: ParquetFileRoute): number {
  return page.page === "row-group"
    || page.page === "column-chunk"
    || page.page === "page"
    || page.page === "page-stored-payload"
    ? page.rowGroup
    : -1;
}

function sessionStructureRead(ui: InspectionSessionBinding["ui"]): AccountRead {
  if (structureReadInFlight(ui.busy)) return { kind: "reading" };
  if (ui.error && ui.errorCategory === "metadata") {
    return { kind: "failed", error: ui.error };
  }
  return { kind: "settled" };
}

/**
 * A Paimon data file whose format-native arena has not answered yet.
 *
 * The arena is projected from the Session's own format metadata and appears
 * the moment the first reading for this file lands, so on this route its
 * absence has only two causes: the walk failed, or it has not answered. There
 * is no third — a settled walk that found nothing would still have flipped the
 * subject key — which is why a bare absence reads `pending` here and would be
 * a lie almost anywhere else.
 */
function nestedStructurePending(
  identity: PaimonDataFileIdentityItem,
  ui: InspectionSessionBinding["ui"],
  t: ReturnType<typeof useI18n>["t"],
) {
  return (
    <PaimonAbsentSubjectPage
      className="paimon-nested-structure-page"
      icon="dataFile"
      tone="data"
      kind={t("paimon.dataFileKind")}
      name={identity.fileName}
      address={t("paimon.dataFileAddress", {
        format: identity.fileFormat.toUpperCase(),
      })}
      title={t("paimon.nestedStructureTitle")}
      question={t("route.readingFile")}
      coverage={readCoverage(sessionStructureRead(ui), { kind: "pending" })}
    />
  );
}
