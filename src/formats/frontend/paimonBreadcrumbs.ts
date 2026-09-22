import type {
  AvroFileRoute,
  InspectionRoute,
  InspectionSessionBinding,
} from "../../types";
import {
  addressedParquetPage,
  paimonRoute,
  routeForPaimonDataFileIdentity,
} from "../../workbench/inspectionRoute";
import {
  formatPaimonPartitionValues,
  paimonAccountPageLimit,
} from "../../workbench/paimonCurrentRevisionState";
import { parquetLevelBreadcrumbItems } from "./parquetBreadcrumbs";
import type {
  BreadcrumbItem,
  Translate,
} from "../../components/workbench/PaneNavigation";

function avroBreadcrumbItem(
  page: Exclude<AvroFileRoute, { page: "overview" | "block-stored-payload" }>,
  t: Translate,
): BreadcrumbItem {
  switch (page.page) {
    case "header":
      return { key: "avro-header", label: t("avro.header"), tone: "row-group" };
    case "schema":
      return { key: "avro-schema", label: t("nav.schema"), tone: "schema" };
    case "blocks":
      return { key: "avro-blocks", label: t("avro.dataBlocks"), tone: "row-group" };
    case "block":
      return {
        key: `avro-block-${page.block}`,
        label: t("avro.blockLabel", { block: page.block }),
        tone: "row-group",
      };
  }
}

export function projectPaimonBreadcrumbs(
  session: InspectionSessionBinding,
  route: Extract<InspectionRoute, { root: "file" }>,
  items: BreadcrumbItem[],
  t: Translate,
): BreadcrumbItem[] {
  if (session.data.targetKind !== "paimonTable" || route.file.kind !== "paimonTable") {
    return items;
  }
  const page = route.file.page;
  const data = session.data;

  if (page.page === "overview") return items;
  if (page.page === "capabilities") {
    items.push({
      key: "capabilities",
      label: t("paimon.readerSupportTitle"),
      tone: "file",
    });
    return items;
  }
  if (page.page === "schema" && data.overview?.snapshotId === undefined) {
    items.push({ key: "schema", label: t("paimon.boundSchemaTitle"), tone: "schema" });
    return items;
  }
  const currentRoute: InspectionRoute = {
    root: "file",
    file: paimonRoute({ page: "current-revision" }),
  };
  if (page.page === "current-revision") {
    items.push({
      key: "current-revision",
      label: t("paimon.boundRevisionTitle"),
      tone: "manifest",
    });
    return items;
  }
  items.push({
    key: "current-revision",
    label: t("paimon.boundRevisionTitle"),
    tone: "manifest",
    route: currentRoute,
  });

  if (page.page === "snapshot") {
    items.push({ key: "snapshot", label: t("paimon.snapshotMetadataTitle"), tone: "file" });
    return items;
  }
  if (page.page === "schema") {
    items.push({ key: "schema", label: t("paimon.boundSchemaTitle"), tone: "schema" });
    return items;
  }

  if (page.page === "data-files") {
    items.push({ key: "data-files", label: t("paimon.dataFileMembershipTitle"), tone: "data-file" });
    return items;
  }

  if (page.page === "layout") {
    const layoutRoute: InspectionRoute = {
      root: "file",
      file: paimonRoute({ page: "layout" }),
    };
    items.push({
      key: "layout",
      label: t("paimon.physicalLayoutTitle"),
      tone: "data-file",
      route: page.partitionReference || page.bucketReference ? layoutRoute : undefined,
    });
    if (!page.partitionReference) return items;

    const accountPages = [
      data.sessionProjection?.currentRevisionPage,
      ...Object.values(data.sessionProjection?.outlineAccountPages ?? {}),
    ];
    const partitionPage = accountPages.find((candidate) => (
      candidate?.kind === "partitions"
      && candidate.items.some((item) => (
        item.partitionReference === page.partitionReference
      ))
    ));
    const partition = partitionPage?.kind === "partitions"
      ? partitionPage.items.find((item) => (
          item.partitionReference === page.partitionReference
        ))
      : undefined;
    const partitionLabel = page.partitionLabel ?? (partition
      ? partition.typedValues.status === "available"
        ? formatPaimonPartitionValues(partition.typedValues.values)
          || t("paimon.unpartitioned")
        : partition.rawBinaryRowHex
      : t("paimon.partitionIdentity"));
    const partitionRoute: InspectionRoute = {
      root: "file",
      file: paimonRoute({
        page: "layout",
        partitionReference: page.partitionReference,
        partitionLabel,
        accountRequest: page.accountRequest,
      }),
    };
    items.push({
      key: `partition:${page.partitionReference}`,
      label: partitionLabel,
      tone: "data-file",
      route: page.bucketReference ? partitionRoute : undefined,
    });
    if (!page.bucketReference) return items;

    const bucketPage = accountPages.find((candidate) => (
      candidate?.kind === "bucketCoordinates"
      && candidate.items.some((item) => (
        item.bucketCoordinateReference === page.bucketReference
      ))
    ));
    const bucket = bucketPage?.kind === "bucketCoordinates"
      ? bucketPage.items.find((item) => (
          item.bucketCoordinateReference === page.bucketReference
        ))
      : undefined;
    const bucketMode = bucket?.mode ?? page.bucketMode;
    const bucketId = bucket?.bucketId ?? page.bucketId;
    items.push({
      key: `bucket:${page.bucketReference}`,
      label: bucketMode !== undefined && bucketId !== undefined
        ? t("paimon.bucketCoordinate", { mode: bucketMode, bucket: bucketId })
        : t("paimon.page.bucketCoordinates"),
      tone: "data-file",
    });
    return items;
  }
  if (page.page === "changelog") {
    const changelogRoute: InspectionRoute = {
      root: "file",
      file: paimonRoute({ page: "changelog" }),
    };
    items.push({
      key: "changelog",
      label: t("paimon.changelogArtifactsTitle"),
      tone: "manifest",
      route: page.manifestEntryReference ? changelogRoute : undefined,
    });
    if (!page.manifestEntryReference) return items;
    const accountPages = [
      data.sessionProjection?.currentRevisionPage,
      ...Object.values(data.sessionProjection?.outlineAccountPages ?? {}),
    ];
    const selectedPage = accountPages.find((candidate) => (
      candidate?.kind === "changelogEntries"
      && candidate.items.some((item) => (
        item.manifestEntryReference === page.manifestEntryReference
      ))
    ));
    const entry = selectedPage?.kind === "changelogEntries"
      ? selectedPage.items.find((item) => (
          item.manifestEntryReference === page.manifestEntryReference
        ))
      : undefined;
    items.push({
      key: `changelog:${page.manifestEntryReference}`,
      label: entry?.fileName ?? t("paimon.changelogOccurrenceTitle"),
      tone: "manifest",
    });
    return items;
  }
  if (page.page === "index" || page.page === "deletion-vector") {
    const indexEntryReference = page.indexEntryReference;
    const indexesRoute: InspectionRoute = {
      root: "file",
      file: paimonRoute({ page: "index" }),
    };
    items.push({
      key: "indexes",
      label: t("paimon.tableIndexesTitle"),
      tone: "manifest",
      route: indexEntryReference ? indexesRoute : undefined,
    });
    if (!indexEntryReference) return items;

    const accountPages = [
      data.sessionProjection?.currentRevisionPage,
      ...Object.values(data.sessionProjection?.outlineAccountPages ?? {}),
    ];
    const indexPage = accountPages.find((candidate) => (
      candidate?.kind === "indexEntries"
      && candidate.items.some((item) => item.indexEntryReference === indexEntryReference)
    ));
    const indexEntry = indexPage?.kind === "indexEntries"
      ? indexPage.items.find((item) => item.indexEntryReference === indexEntryReference)
      : undefined;
    const indexLabel = page.indexLabel
      ?? indexEntry?.indexType
      ?? t("paimon.indexEntryScope");
    items.push({
      key: `index:${indexEntryReference}`,
      label: indexLabel,
      tone: "manifest",
      route: page.page === "deletion-vector"
        ? {
            root: "file",
            file: paimonRoute({
              page: "index",
              indexEntryReference,
              indexLabel,
              accountRequest: page.accountRequest,
            }),
          }
        : undefined,
    });
    if (page.page === "deletion-vector") {
      const declarationPage = accountPages.find((candidate) => (
        candidate?.kind === "deletionVectors"
        && candidate.items.some((item) => (
          item.declarationReference === page.declarationReference
        ))
      ));
      const declaration = declarationPage?.kind === "deletionVectors"
        ? declarationPage.items.find((item) => (
            item.declarationReference === page.declarationReference
          ))
        : undefined;
      items.push({
        key: `deletion-vector:${page.declarationReference}`,
        label: declaration?.declaredFileName ?? t("paimon.deletionVectorsTitle"),
        tone: "manifest",
      });
    }
    return items;
  }

  const manifestsRoute: InspectionRoute = {
    root: "file",
    file: paimonRoute({ page: "manifests" }),
  };
  if (page.page !== "data-file") {
    items.push({
      key: "manifests",
      label: t("paimon.manifestOccurrencesTitle"),
      tone: "manifest",
      route: manifestsRoute,
    });
  }
  if (page.page === "manifests") return items;

  const manifestAccountPages = [
    data.sessionProjection?.currentRevisionPage,
    ...Object.values(data.sessionProjection?.outlineAccountPages ?? {}),
  ];
  const occurrencePage = manifestAccountPages.find((candidate) => (
    candidate?.kind === "manifestOccurrences" && candidate.parent === null
  ));

  if (page.page === "manifest") {
    const occurrence = occurrencePage?.kind === "manifestOccurrences"
      ? occurrencePage.items.find((item) => (
          item.manifestOccurrenceReference === page.manifestOccurrenceReference
        ))
      : undefined;
    if (occurrence) {
      items.push({
        key: `manifest-list:${occurrence.role}:${occurrence.declaringManifestList}`,
        label: t(`paimon.manifestList.${occurrence.role}` as const),
        tone: "manifest",
      });
    }
    items.push({
      key: `manifest:${page.manifestOccurrenceReference}`,
      label: occurrence
        ? t("paimon.manifestOccurrenceLabel", {
            ordinal: occurrence.sourceOrdinal,
            manifest: occurrence.manifestFileName,
          })
        : page.manifest,
      tone: "manifest",
    });
    return items;
  }
  if (page.page === "manifest-entry") {
    const entryPage = manifestAccountPages.find((candidate) => (
      candidate?.kind === "manifestEntries"
      && candidate.items.some((item) => (
        item.manifestEntryReference === page.manifestEntryReference
      ))
    ));
    const entry = entryPage?.kind === "manifestEntries"
      ? entryPage.items.find((item) => (
          item.manifestEntryReference === page.manifestEntryReference
        ))
      : undefined;
    const occurrence = entry && occurrencePage?.kind === "manifestOccurrences"
      ? occurrencePage.items.find((item) => (
          item.manifestArtifactReference === entry.manifestArtifactReference
        ))
      : undefined;
    if (occurrence) {
      items.push({
        key: `manifest-list:${occurrence.role}:${occurrence.declaringManifestList}`,
        label: t(`paimon.manifestList.${occurrence.role}` as const),
        tone: "manifest",
      }, {
        key: `manifest:${occurrence.manifestOccurrenceReference}`,
        label: t("paimon.manifestOccurrenceLabel", {
          ordinal: occurrence.sourceOrdinal,
          manifest: occurrence.manifestFileName,
        }),
        tone: "manifest",
        route: {
          root: "file",
          file: paimonRoute({
            page: "manifest",
            manifest: occurrence.manifestFileName,
            manifestOccurrenceReference: occurrence.manifestOccurrenceReference,
            accountRequest: entryPage?.kind === "manifestEntries"
              ? {
                  kind: entryPage.kind,
                  parent: entryPage.parent,
                  offset: entryPage.offset,
                  limit: entryPage.limit,
                }
              : undefined,
          }),
        },
      }, {
        key: `manifest-artifact:${occurrence.manifestArtifactReference}`,
        label: t("paimon.sharedManifestArtifactLabel", {
          manifest: occurrence.manifestFileName,
        }),
        tone: "manifest",
      });
    }
    items.push({
      key: `manifest-entry:${page.manifestEntryReference}`,
      label: entry
        ? `${entry.changeKind} · ${entry.fileName}`
        : t("paimon.entriesTitle"),
      tone: "manifest",
    });
    return items;
  }

  if (
    page.page === "data-file"
    && !page.dataFileIdentityReference
    && typeof page.manifest === "string"
    && typeof page.entry === "number"
  ) {
    const legacyManifest = page.manifest;
    const legacyEntryOrdinal = page.entry;
    items.push({
      key: "manifests",
      label: t("paimon.manifestOccurrencesTitle"),
      tone: "manifest",
      route: manifestsRoute,
    });
    const manifestLabel = data.manifests?.items.find(
      (item) => item.reference === legacyManifest,
    )?.fileName ?? legacyManifest;
    items.push({
      key: `manifest:${legacyManifest}`,
      label: manifestLabel,
      tone: "manifest",
    });
    const entry = data.manifestEntries[legacyManifest]?.items.find(
      (item) => item.ordinal === legacyEntryOrdinal,
    );
    const dataFileRoute: InspectionRoute = {
      root: "file",
      file: paimonRoute({ ...page, within: null }),
    };
    items.push({
      key: `data-file:${legacyManifest}:${legacyEntryOrdinal}`,
      label: entry?.fileName ?? t("paimon.dataFileTitle"),
      tone: "data-file",
      route: dataFileRoute,
    });
    const within = addressedParquetPage(route);
    if (!within || !data.nested) return items;
    return [
      ...items,
      ...parquetLevelBreadcrumbItems(
        within,
        data.nested,
        (nestedPage) => paimonRoute({ ...page, within: nestedPage }),
        t,
      ),
    ];
  }

  const revealPath = page.revealPath ?? { kind: "dataFileMembership" as const };
  switch (revealPath.kind) {
    case "dataFileMembership":
      items.push({
        key: "data-files",
        label: t("paimon.dataFileMembershipTitle"),
        tone: "data-file",
        route: { root: "file", file: paimonRoute({ page: "data-files" }) },
      });
      break;
    case "bucketCoordinate": {
      const bucketRequest = {
        kind: "bucketCoordinates" as const,
        parent: {
          kind: "partition" as const,
          partitionReference: revealPath.partitionReference,
        },
        offset: 0,
        limit: paimonAccountPageLimit(),
      };
      items.push({
        key: "layout",
        label: t("paimon.physicalLayoutTitle"),
        tone: "data-file",
        route: { root: "file", file: paimonRoute({ page: "layout" }) },
      }, {
        key: `partition:${revealPath.partitionReference}`,
        label: revealPath.partitionLabel || t("paimon.partitionIdentity"),
        tone: "data-file",
        route: {
          root: "file",
          file: paimonRoute({
            page: "layout",
            partitionReference: revealPath.partitionReference,
            partitionLabel: revealPath.partitionLabel,
            accountRequest: bucketRequest,
          }),
        },
      }, {
        key: `bucket:${revealPath.bucketCoordinateReference}`,
        label: t("paimon.bucketCoordinate", {
          mode: revealPath.bucketMode,
          bucket: revealPath.bucketId,
        }),
        tone: "data-file",
        route: {
          root: "file",
          file: paimonRoute({
            page: "layout",
            partitionReference: revealPath.partitionReference,
            partitionLabel: revealPath.partitionLabel,
            bucketReference: revealPath.bucketCoordinateReference,
            bucketMode: revealPath.bucketMode,
            bucketId: revealPath.bucketId,
            accountRequest: page.accountRequest,
          }),
        },
      });
      break;
    }
    case "manifestEntry": {
      const entryRequest = {
        kind: "manifestEntries" as const,
        parent: {
          kind: "manifestArtifact" as const,
          manifestArtifactReference: revealPath.manifestArtifactReference,
        },
        offset: 0,
        limit: paimonAccountPageLimit(),
      };
      items.push({
        key: "manifests",
        label: t("paimon.manifestOccurrencesTitle"),
        tone: "manifest",
        route: manifestsRoute,
      }, {
        key: `manifest-list:${revealPath.manifestRole}:${revealPath.declaringManifestList}`,
        label: t(`paimon.manifestList.${revealPath.manifestRole}` as const),
        tone: "manifest",
      }, {
        key: `manifest:${revealPath.manifestOccurrenceReference}`,
        label: t("paimon.manifestOccurrenceLabel", {
          ordinal: revealPath.sourceOrdinal,
          manifest: revealPath.manifestFileName,
        }),
        tone: "manifest",
        route: {
          root: "file",
          file: paimonRoute({
            page: "manifest",
            manifest: revealPath.manifestFileName,
            manifestOccurrenceReference: revealPath.manifestOccurrenceReference,
            manifestRole: revealPath.manifestRole,
            declaringManifestList: revealPath.declaringManifestList,
            sourceOrdinal: revealPath.sourceOrdinal,
            manifestArtifactReference: revealPath.manifestArtifactReference,
            accountRequest: entryRequest,
          }),
        },
      }, {
        key: `manifest-artifact:${revealPath.manifestArtifactReference}`,
        label: t("paimon.sharedManifestArtifactLabel", {
          manifest: revealPath.manifestFileName,
        }),
        tone: "manifest",
      }, {
        key: `manifest-entry:${revealPath.manifestEntryReference}`,
        label: `${t(`paimon.changeKind.${revealPath.changeKind}` as const)} · ${revealPath.entryFileName}`,
        tone: "manifest",
        route: {
          root: "file",
          file: paimonRoute({
            page: "manifest-entry",
            manifestEntryReference: revealPath.manifestEntryReference,
            dataFileRevealPath: revealPath,
            accountRequest: entryRequest,
          }),
        },
      });
      break;
    }
    case "deletionVector": {
      const declarationsRequest = {
        kind: "deletionVectors" as const,
        parent: {
          kind: "indexEntry" as const,
          indexEntryReference: revealPath.indexEntryReference,
        },
        offset: 0,
        limit: paimonAccountPageLimit(),
      };
      items.push({
        key: "indexes",
        label: t("paimon.tableIndexesTitle"),
        tone: "manifest",
        route: { root: "file", file: paimonRoute({ page: "index" }) },
      }, {
        key: `index:${revealPath.indexEntryReference}`,
        label: revealPath.indexLabel || t("paimon.indexEntryScope"),
        tone: "manifest",
        route: {
          root: "file",
          file: paimonRoute({
            page: "index",
            indexEntryReference: revealPath.indexEntryReference,
            indexLabel: revealPath.indexLabel,
            accountRequest: declarationsRequest,
          }),
        },
      }, {
        key: `deletion-vector:${revealPath.declarationReference}`,
        label: revealPath.declaredFileName,
        tone: "manifest",
        route: {
          root: "file",
          file: paimonRoute({
            page: "deletion-vector",
            declarationReference: revealPath.declarationReference,
            indexEntryReference: revealPath.indexEntryReference,
            indexLabel: revealPath.indexLabel,
            declaredFileName: revealPath.declaredFileName,
            accountRequest: declarationsRequest,
          }),
        },
      });
      break;
    }
  }

  const identityPage = data.sessionProjection?.currentRevisionPage;
  const identity = identityPage?.kind === "dataFileIdentities"
    ? identityPage.items.find((item) => (
        item.dataFileIdentityReference === page.dataFileIdentityReference
      ))
    : undefined;
  const entryLabel = page.dataFileName ?? identity?.fileName;
  const dataFileRoute: InspectionRoute = identity
    ? routeForPaimonDataFileIdentity(identity, page.accountRequest, revealPath)
    : {
        root: "file",
        file: paimonRoute({ ...page, within: null, physical: page.physical ?? null }),
      };
  items.push({
    key: `data-file:${page.dataFileIdentityReference}`,
    label: entryLabel ?? t("paimon.dataFileTitle"),
    tone: "data-file",
    route: dataFileRoute,
  });

  if (page.physical?.kind === "orcFile") {
    const physicalPage = page.physical.page;
    const physicalRoute = (
      next: Extract<typeof page.physical, { kind: "orcFile" }>["page"],
    ): InspectionRoute => ({
      root: "file",
      file: paimonRoute({
        ...page,
        within: null,
        physical: { kind: "orcFile", page: next },
      }),
    });
    // The data-file crumb above is the file; the Overview Route is that page,
    // so it adds no level of its own.
    if (physicalPage.page === "overview") return items;
    if (physicalPage.page === "schema") {
      return [...items, { key: "orc-schema", label: t("nav.schema"), tone: "schema" }];
    }
    const stripe = physicalPage.page === "stripe"
      || physicalPage.page === "column"
      || physicalPage.page === "stream"
      || physicalPage.page === "stream-stored-payload"
      ? physicalPage.stripe
      : null;
    const nested = data.nestedOrc;
    const stream = physicalPage.page === "stream"
      || physicalPage.page === "stream-stored-payload"
      ? Object.values(nested?.streams ?? {})
        .flatMap((window) => window.items)
        .find((item) => (
          item.stripeOrdinal === physicalPage.stripe
          && item.streamOrdinal === physicalPage.stream
        ))
      : undefined;
    const column = physicalPage.page === "column" ? physicalPage.column : stream?.columnId;
    return [
      ...items,
      {
        key: "orc-stripes",
        label: t("orc.stripes"),
        tone: "row-group",
        route: physicalRoute({ page: "stripes" }),
      },
      ...(stripe === null ? [] : [{
        key: `orc-stripe-${stripe}`,
        label: t("orc.stripeLabel", { stripe }),
        tone: "row-group" as const,
        route: physicalRoute({ page: "stripe", stripe }),
      }]),
      ...(column === undefined ? [] : [{
        key: `orc-column-${column}`,
        label: t("orc.columnLabel", { column }),
        tone: "column-chunk" as const,
        route: physicalRoute({ page: "column", stripe: stripe ?? 0, column }),
      }]),
      ...(physicalPage.page === "stream" || physicalPage.page === "stream-stored-payload" ? [{
        key: `orc-stream-${physicalPage.stream}`,
        label: t("orc.streamLabel", { stream: physicalPage.stream }),
        tone: "page" as const,
        route: physicalPage.page === "stream-stored-payload"
          ? physicalRoute({
              page: "stream",
              stripe: physicalPage.stripe,
              stream: physicalPage.stream,
            })
          : undefined,
      }] : []),
      ...(physicalPage.page === "stream-stored-payload" ? [{
        key: `orc-stream-stored-${physicalPage.stream}`,
        label: t("pages.byteViewerStoredLayer"),
        tone: "page" as const,
      }] : []),
    ];
  }
  if (page.physical?.kind === "avroFile") {
    const physicalPage = page.physical.page;
    const physicalRoute = (
      next: Extract<typeof page.physical, { kind: "avroFile" }>["page"],
    ): InspectionRoute => ({
      root: "file",
      file: paimonRoute({
        ...page,
        within: null,
        physical: { kind: "avroFile", page: next },
      }),
    });
    // The data-file crumb above is the file; the Overview Route is that page.
    if (physicalPage.page === "overview") return items;
    if (physicalPage.page === "block-stored-payload") {
      return [...items, {
        ...avroBreadcrumbItem({ page: "block", block: physicalPage.block }, t),
        route: physicalRoute({ page: "block", block: physicalPage.block }),
      }, {
        key: `avro-block-stored-${physicalPage.block}`,
        label: t("pages.byteViewerStoredLayer"),
        tone: "page" as const,
      }];
    }
    return [...items, avroBreadcrumbItem(physicalPage, t)];
  }

  const within = addressedParquetPage(route);
  if (!within || !data.nested) return items;
  return [
    ...items,
    ...parquetLevelBreadcrumbItems(
      within,
      data.nested,
      (nestedPage) => paimonRoute({ ...page, within: nestedPage }),
      t,
    ),
  ];
}
