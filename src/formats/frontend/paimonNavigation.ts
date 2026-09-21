import type {
  InspectionRoute,
  InspectionSessionBinding,
  PaimonAccountPage,
  PaimonAccountPageRequest,
  PaimonDataFileIdentityItem,
  PaimonDataFileRevealPath,
  PaimonPartitionReference,
  PaimonTableRoute,
  ParquetFileRoute,
} from "../../types";
import {
  avroRoute,
  orcRoute,
  paimonAccountRequestForRoute,
  paimonRoute,
  routeForPaimonBucketCoordinate,
  routeForPaimonDataFileIdentity,
  routeForPaimonDeletionVector,
  routeForPaimonIndexEntry,
  routeForPaimonManifestEntry,
  routeForPaimonManifestOccurrence,
} from "../../workbench/inspectionRoute";
import { evidenceWindowRows } from "../../evidenceWindow";
import { parquetPageCollectionKey } from "../../workbench/previewScope";
import { parquetColumnPath } from "../../workbench/parquetColumnPaths";
import {
  formatPaimonPartitionValues,
  paimonAccountPageLimit,
  samePaimonAccountPageRequest,
} from "../../workbench/paimonCurrentRevisionState";
import {
  paimonDataFileRevealItemId,
  paimonDataFileRevealPathForRoute,
  paimonDataFileRevealPathKey,
  PAIMON_VIEW_DESTINATIONS,
  type PaimonStableDestinationId,
  type PaimonStructureViewId,
} from "../../components/paimon/paimonInformationArchitecture";
import type {
  InspectionNavigationLabels,
  InspectionNavigationNode,
} from "../../components/workbench/inspectionNavigationModel";

export function projectPaimonNavigation(
  session: InspectionSessionBinding,
  labels: InspectionNavigationLabels,
): InspectionNavigationNode {
  if (session.data.targetKind !== "paimonTable") {
    throw new Error("Paimon navigation target mismatch");
  }
  const route = session.route;
  const page: PaimonTableRoute | null = route.root === "file"
    && route.file.kind === "paimonTable"
    ? route.file.page
    : null;
  const hasSnapshot = session.data.overview?.snapshotId !== undefined;
  const projection = session.data.sessionProjection;
  const accountPages = [
    projection?.currentRevisionPage,
    ...Object.values(projection?.outlineAccountPages ?? {}),
  ].filter((candidate): candidate is PaimonAccountPage => candidate != null);
  const activeDataFileRevealPath: PaimonDataFileRevealPath | null = page?.page === "data-file"
    ? page.revealPath ?? { kind: "dataFileMembership" }
    : null;
  const activeDataFileIdentityReference = page?.page === "data-file"
    ? page.dataFileIdentityReference
    : undefined;
  const pageAccountRequest = page && "accountRequest" in page
    ? page.accountRequest
    : undefined;
  const exactAccountPage = (request: PaimonAccountPageRequest) => (
    accountPages.find((candidate) => samePaimonAccountPageRequest(
      accountRequest(candidate),
      request,
    )) ?? null
  );
  const rootAccountPage = (kind: PaimonAccountPage["kind"]) => (
    exactAccountPage({
      kind,
      parent: null,
      offset: 0,
      limit: paimonAccountPageLimit(),
    })
    ?? accountPages.find((candidate) => (
      candidate.kind === kind && candidate.parent === null
    ))
    ?? null
  );
  const children: InspectionNavigationNode[] = [];
  const destinationNodes = new Map<
    PaimonStableDestinationId,
    InspectionNavigationNode
  >();
  if (hasSnapshot) {
    destinationNodes.set("snapshot", leaf(
      "snapshot",
      labels.snapshot,
      { root: "file", file: paimonRoute({ page: "snapshot" }) },
    ));
  }
  destinationNodes.set("schema", leaf(
    "schema",
    labels.schema,
    { root: "file", file: paimonRoute({ page: "schema" }) },
  ));
  if (hasSnapshot) {
    const dataFileIdentityNode = (
      item: PaimonDataFileIdentityItem,
      request: PaimonAccountPageRequest,
      revealPath: PaimonDataFileRevealPath = { kind: "dataFileMembership" },
    ): InspectionNavigationNode => {
      const node = leaf(
        paimonDataFileRevealItemId(revealPath, item.dataFileIdentityReference),
        item.fileName,
        routeForPaimonDataFileIdentity(item, request, revealPath),
      );
      const described = {
        ...node,
        dataFileStructure: {
          format: item.fileFormat,
          availability: item.structureAvailability,
        },
      };
      return page?.page === "data-file"
        && page.dataFileIdentityReference === item.dataFileIdentityReference
        && activeDataFileRevealPath !== null
        && paimonDataFileRevealPathKey(activeDataFileRevealPath)
          === paimonDataFileRevealPathKey(revealPath)
        ? {
            ...described,
            children: item.fileFormat === "orc" || item.fileFormat === "avro"
              ? projectNestedFormat(session, labels, page, item.fileFormat)
              : projectNestedParquet(session, labels, page),
          }
        : described;
    };
    const identities = rootAccountPage("dataFileIdentities");
    const identityChildren = identities?.kind === "dataFileIdentities"
      ? identities.items.map((item) => dataFileIdentityNode(
          item,
          accountRequest(identities),
        ))
      : [];
    if (
      page?.page === "data-file"
      && activeDataFileRevealPath?.kind === "dataFileMembership"
      && !identityChildren.some((node) => (
        node.id === `account-data-file:${page.dataFileIdentityReference}`
      ))
    ) {
      // A data file's Route no longer names a physical page — the file page is
      // the file — so the format is read from the Session's retained structure
      // rather than inferred from where the reader is standing. Without that,
      // an ORC or Avro file reached on this fallback fell into the Parquet
      // branch and lost its format-native tree.
      const retainedKind = projection?.outlineStructure?.files.find((candidate) => (
        candidate.dataFile.dataFileIdentityReference === page.dataFileIdentityReference
      ))?.structure.kind;
      const fallbackFormat = page.physical?.kind === "orcFile" || retainedKind === "orcFile"
        ? "orc" as const
        : page.physical?.kind === "avroFile" || retainedKind === "avroFile"
          ? "avro" as const
          : null;
      identityChildren.push({
        id: `account-data-file:${page.dataFileIdentityReference}`,
        label: labels.dataFile,
        route: {
          root: "file",
          file: paimonRoute({ ...page, within: null, physical: page.physical ?? null }),
        },
        children: fallbackFormat
          ? projectNestedFormat(session, labels, page, fallbackFormat)
          : projectNestedParquet(session, labels, page),
        ...(fallbackFormat
          ? {
              dataFileStructure: {
                format: fallbackFormat,
                availability: { status: "available" as const },
              },
            }
          : {}),
      });
    }
    for (const retained of projection?.outlineStructure?.files ?? []) {
      const identity = retained.dataFile.dataFileIdentityReference;
      if (identityChildren.some((node) => (
        node.id === `account-data-file:${identity}`
      ))) continue;
      identityChildren.push({
        id: `account-data-file:${identity}`,
        label: retained.dataFile.dataFileName ?? labels.dataFile,
        route: {
          root: "file",
          file: paimonRoute({
            ...retained.dataFile,
            revealPath: { kind: "dataFileMembership" },
          }),
        },
        children: [],
        dataFileStructure: {
          format: retained.structure.kind === "orcFile"
            ? "orc"
            : retained.structure.kind === "avroFile"
              ? "avro"
              : "parquet",
          availability: { status: "available" },
        },
      });
    }
    const dataFilesNode: InspectionNavigationNode = {
      id: "data-files",
      label: labels.dataFiles,
      route: { root: "file", file: paimonRoute({ page: "data-files" }) },
      children: identityChildren,
    };
    const manifests = rootAccountPage("manifestOccurrences");
    const manifestOccurrences = manifests?.kind === "manifestOccurrences"
      ? manifests.items.map((item): InspectionNavigationNode => {
          const occurrenceRoute = routeForPaimonManifestOccurrence(item);
          const entriesRequest: PaimonAccountPageRequest = {
            kind: "manifestEntries",
            parent: {
              kind: "manifestArtifact",
              manifestArtifactReference: item.manifestArtifactReference,
            },
            offset: 0,
            limit: paimonAccountPageLimit(),
          };
          const entries = exactAccountPage(entriesRequest);
          const entryChildren = entries?.kind === "manifestEntries"
            ? entries.items.map((entry) => {
                const revealPath = paimonDataFileRevealPathForRoute(
                  occurrenceRoute,
                  { kind: "manifestEntry", item: entry },
                );
                const entryRoute = routeForPaimonManifestEntry(
                  entry,
                  accountRequest(entries),
                  revealPath.kind === "manifestEntry" ? revealPath : undefined,
                );
                const identity = activeDataFileRevealPath?.kind === "manifestEntry"
                  && activeDataFileRevealPath.manifestEntryReference
                    === entry.manifestEntryReference
                  && projection.currentRevisionPage?.kind === "dataFileIdentities"
                  ? projection.currentRevisionPage.items.find((candidate) => (
                      candidate.dataFileIdentityReference === activeDataFileIdentityReference
                    ))
                  : undefined;
                return {
                  id: `account-manifest-entry:${entry.manifestEntryReference}`,
                  label: `${entry.changeKind} · ${entry.fileName}`,
                  route: entryRoute,
                  children: identity && activeDataFileRevealPath
                    ? [dataFileIdentityNode(
                        identity,
                        accountRequest(projection.currentRevisionPage!),
                        activeDataFileRevealPath,
                      )]
                    : [],
                };
              })
            : [];
          return {
            id: `account-manifest:${item.manifestOccurrenceReference}`,
            label: labels.manifestOccurrence(item.sourceOrdinal, item.manifestFileName),
            route: occurrenceRoute,
            children: [{
              id: `manifest-artifact-view:${item.manifestOccurrenceReference}:${item.manifestArtifactReference}`,
              label: labels.sharedManifestArtifact(item.manifestFileName),
              route: null,
              children: entryChildren,
            }],
            loadRequest: entriesRequest,
          };
        })
      : [];
    const manifestLists = new Map<string, {
      role: "base" | "delta" | "changelog";
      declaringManifestList: string;
      children: InspectionNavigationNode[];
    }>();
    if (manifests?.kind === "manifestOccurrences") {
      for (const [index, item] of manifests.items.entries()) {
        const key = `${item.role}:${item.declaringManifestList}`;
        const group = manifestLists.get(key) ?? {
          role: item.role,
          declaringManifestList: item.declaringManifestList,
          children: [],
        };
        const occurrence = manifestOccurrences[index];
        if (occurrence) group.children.push(occurrence);
        manifestLists.set(key, group);
      }
    }
    const manifestChildren: InspectionNavigationNode[] = [...manifestLists.entries()]
      .map(([key, group]) => ({
        id: `manifest-list:${key}`,
        label: labels.manifestList(group.role),
        route: null,
        children: group.children,
      }));
    if (
      activeDataFileRevealPath?.kind === "manifestEntry"
      && projection.currentRevisionPage?.kind === "dataFileIdentities"
    ) {
      const path = activeDataFileRevealPath;
      const identity = projection.currentRevisionPage.items.find((candidate) => (
        candidate.dataFileIdentityReference === activeDataFileIdentityReference
      ));
      if (identity) {
        const entriesRequest: PaimonAccountPageRequest = {
          kind: "manifestEntries",
          parent: {
            kind: "manifestArtifact",
            manifestArtifactReference: path.manifestArtifactReference,
          },
          offset: 0,
          limit: paimonAccountPageLimit(),
        };
        ensureNavigationPath(manifestChildren, [{
          id: `manifest-list:${path.manifestRole}:${path.declaringManifestList}`,
          label: labels.manifestList(path.manifestRole),
          route: null,
          children: [],
        }, {
          id: `account-manifest:${path.manifestOccurrenceReference}`,
          label: labels.manifestOccurrence(path.sourceOrdinal, path.manifestFileName),
          route: {
            root: "file",
            file: paimonRoute({
              page: "manifest",
              manifest: path.manifestFileName,
              manifestOccurrenceReference: path.manifestOccurrenceReference,
              manifestRole: path.manifestRole,
              declaringManifestList: path.declaringManifestList,
              sourceOrdinal: path.sourceOrdinal,
              manifestArtifactReference: path.manifestArtifactReference,
              accountRequest: entriesRequest,
            }),
          },
          children: [],
          loadRequest: entriesRequest,
        }, {
          id: `manifest-artifact-view:${path.manifestOccurrenceReference}:${path.manifestArtifactReference}`,
          label: labels.sharedManifestArtifact(path.manifestFileName),
          route: null,
          children: [],
        }, {
          id: `account-manifest-entry:${path.manifestEntryReference}`,
          label: `${path.changeKind} · ${path.entryFileName}`,
          route: {
            root: "file",
            file: paimonRoute({
              page: "manifest-entry",
              manifestEntryReference: path.manifestEntryReference,
              dataFileRevealPath: path,
              accountRequest: entriesRequest,
            }),
          },
          children: [],
        }, dataFileIdentityNode(
          identity,
          accountRequest(projection.currentRevisionPage),
          path,
        )]);
      }
    }
    const manifestsNode: InspectionNavigationNode = {
      id: "manifests",
      label: labels.manifests,
      route: { root: "file", file: paimonRoute({ page: "manifests" }) },
      children: manifestChildren,
    };
    const bucketChildren = (
      partitionReference: PaimonPartitionReference,
      partitionLabel: string,
      request: PaimonAccountPageRequest,
    ): InspectionNavigationNode[] => {
      const buckets = exactAccountPage(request);
      const nodes = buckets?.kind === "bucketCoordinates"
        ? buckets.items
          .filter((bucket) => bucket.partitionReference === partitionReference)
          .flatMap((bucket): InspectionNavigationNode[] => {
            const bucketRoute = routeForPaimonBucketCoordinate(bucket, partitionLabel);
            const revealPath: PaimonDataFileRevealPath = {
              kind: "bucketCoordinate",
              partitionReference: bucket.partitionReference,
              partitionLabel,
              bucketCoordinateReference: bucket.bucketCoordinateReference,
              bucketMode: bucket.mode,
              bucketId: bucket.bucketId,
            };
            const identitiesRequest = paimonAccountRequestForRoute(bucketRoute);
            if (!identitiesRequest || identitiesRequest.kind !== "dataFileIdentities") return [];
            const bucketIdentities = exactAccountPage(identitiesRequest);
            const identityChildren = bucketIdentities?.kind === "dataFileIdentities"
              ? bucketIdentities.items.map((item) => ({
                  ...dataFileIdentityNode(
                    item,
                    accountRequest(bucketIdentities),
                    revealPath,
                  ),
                  label: labels.revealDataFileIdentity(item.fileName),
                }))
              : [];
            return [{
              id: `account-bucket:${bucket.bucketCoordinateReference}`,
              label: labels.bucketCoordinate(bucket.mode, bucket.bucketId),
              route: bucketRoute,
              children: identityChildren,
              loadRequest: identitiesRequest,
            }];
          })
        : [];

      // The Editor owns only its current retained page. Once a Bucket replaces
      // the parent collection with its filtered identity page, the Route is the
      // remaining address for that already-admitted scope. Re-project that one
      // current Bucket so Outline does not lose the parent the Editor still
      // names; the Route's display fields never become evidence identity.
      if (
        ((page?.page === "layout"
            && page.partitionReference === partitionReference
            && page.bucketReference)
          || (page?.page === "data-file"
            && activeDataFileRevealPath?.kind === "bucketCoordinate"
            && activeDataFileRevealPath.partitionReference === partitionReference))
      ) {
        if (
          page.page === "layout"
          && (page.bucketMode === undefined || page.bucketId === undefined)
        ) return nodes;
        const path = page.page === "data-file"
          ? activeDataFileRevealPath as Extract<
              PaimonDataFileRevealPath,
              { kind: "bucketCoordinate" }
            >
          : {
              kind: "bucketCoordinate" as const,
              partitionReference: page.partitionReference!,
              partitionLabel: page.partitionLabel ?? partitionLabel,
              bucketCoordinateReference: page.bucketReference!,
              bucketMode: page.bucketMode!,
              bucketId: page.bucketId!,
            };
        if (nodes.some((node) => (
          node.id === `account-bucket:${path.bucketCoordinateReference}`
        ))) return nodes;
        const bucketRoute: InspectionRoute = {
          root: "file",
          file: paimonRoute({
            page: "layout",
            partitionReference: path.partitionReference,
            partitionLabel: path.partitionLabel,
            bucketReference: path.bucketCoordinateReference,
            bucketMode: path.bucketMode,
            bucketId: path.bucketId,
            accountRequest: page.accountRequest,
          }),
        };
        const identitiesRequest = paimonAccountRequestForRoute(bucketRoute);
        const bucketIdentities = identitiesRequest?.kind === "dataFileIdentities"
          ? exactAccountPage(identitiesRequest)
          : null;
        const identityChildren = bucketIdentities?.kind === "dataFileIdentities"
          ? bucketIdentities.items.map((item) => ({
              ...dataFileIdentityNode(
                item,
                accountRequest(bucketIdentities),
                path,
              ),
              label: labels.revealDataFileIdentity(item.fileName),
            }))
          : [];
        if (identitiesRequest?.kind === "dataFileIdentities") {
          nodes.push({
            id: `account-bucket:${path.bucketCoordinateReference}`,
            label: labels.bucketCoordinate(path.bucketMode, path.bucketId),
            route: bucketRoute,
            children: identityChildren,
            loadRequest: identitiesRequest,
          });
        }
      }
      return nodes;
    };
    const partitionNode = (
      partitionReference: PaimonPartitionReference,
      label: string,
      bucketsRequest: PaimonAccountPageRequest,
    ): InspectionNavigationNode => ({
      id: `account-partition:${partitionReference}`,
      label,
      route: {
        root: "file",
        file: paimonRoute({
          page: "layout",
          partitionReference,
          partitionLabel: label,
          accountRequest: bucketsRequest,
        }),
      },
      children: bucketChildren(partitionReference, label, bucketsRequest),
      loadRequest: bucketsRequest,
    });
    const partitions = rootAccountPage("partitions");
    const layoutChildren = partitions?.kind === "partitions"
      ? partitions.items.map((item) => {
          const bucketsRequest: PaimonAccountPageRequest = {
            kind: "bucketCoordinates",
            parent: { kind: "partition", partitionReference: item.partitionReference },
            offset: 0,
            limit: paimonAccountPageLimit(),
          };
          return partitionNode(
            item.partitionReference,
            item.typedValues.status === "available"
              ? formatPaimonPartitionValues(item.typedValues.values)
                || labels.unpartitioned
              : item.rawBinaryRowHex,
            bucketsRequest,
          );
        })
      : [];
    const addressedPartition = page?.page === "layout" && page.partitionReference
      ? {
          reference: page.partitionReference,
          label: page.partitionLabel ?? labels.partitionIdentity,
        }
      : activeDataFileRevealPath?.kind === "bucketCoordinate"
        ? {
            reference: activeDataFileRevealPath.partitionReference,
            label: activeDataFileRevealPath.partitionLabel || labels.partitionIdentity,
          }
        : null;
    if (
      addressedPartition
      && !layoutChildren.some((node) => (
        node.id === `account-partition:${addressedPartition.reference}`
      ))
    ) {
      const bucketsRequest: PaimonAccountPageRequest = pageAccountRequest?.kind
          === "bucketCoordinates"
        && pageAccountRequest.parent?.kind === "partition"
        && pageAccountRequest.parent.partitionReference === addressedPartition.reference
        ? pageAccountRequest
        : {
            kind: "bucketCoordinates",
            parent: { kind: "partition", partitionReference: addressedPartition.reference },
            offset: 0,
            limit: paimonAccountPageLimit(),
          };
      layoutChildren.push(partitionNode(
        addressedPartition.reference,
        addressedPartition.label,
        bucketsRequest,
      ));
    }
    const layoutNode: InspectionNavigationNode = {
      id: "layout",
      label: labels.layout,
      route: { root: "file", file: paimonRoute({ page: "layout" }) },
      children: layoutChildren,
    };
    const changelog = rootAccountPage("changelogEntries");
    const changelogChildren = changelog?.kind === "changelogEntries"
      ? changelog.items.map((item) => leaf(
          `account-changelog:${item.manifestEntryReference}`,
          item.fileName,
          {
            root: "file",
            file: paimonRoute({
              page: "changelog",
              manifestEntryReference: item.manifestEntryReference,
              accountRequest: accountRequest(changelog),
            }),
          },
        ))
      : [];
    const changelogNode: InspectionNavigationNode = {
      id: "changelog",
      label: labels.changelog,
      route: { root: "file", file: paimonRoute({ page: "changelog" }) },
      children: changelogChildren,
    };
    const indexes = rootAccountPage("indexEntries");
    const indexNode = (
      indexEntryReference: string,
      indexLabel: string,
      indexRoute: InspectionRoute,
    ): InspectionNavigationNode => {
      const declarationsRequest = paimonAccountRequestForRoute(indexRoute);
      const declarations = declarationsRequest
        ? exactAccountPage(declarationsRequest)
        : null;
      const declarationChildren = declarations?.kind === "deletionVectors"
        ? declarations.items.map((declaration) => {
            const identity = activeDataFileRevealPath?.kind === "deletionVector"
              && activeDataFileRevealPath.declarationReference
                === declaration.declarationReference
              && projection.currentRevisionPage?.kind === "dataFileIdentities"
              ? projection.currentRevisionPage.items.find((candidate) => (
                  candidate.dataFileIdentityReference === activeDataFileIdentityReference
                ))
              : undefined;
            return {
              id: `account-deletion-vector:${declaration.declarationReference}`,
              label: declaration.declaredFileName,
              route: routeForPaimonDeletionVector(
                declaration,
                accountRequest(declarations),
                indexLabel,
              ),
              children: identity && activeDataFileRevealPath
                ? [dataFileIdentityNode(
                    identity,
                    accountRequest(projection.currentRevisionPage!),
                    activeDataFileRevealPath,
                  )]
                : [],
            };
          })
        : [];
      return {
        id: `account-index:${indexEntryReference}`,
        label: indexLabel,
        route: indexRoute,
        children: declarationChildren,
        loadRequest: declarationsRequest ?? undefined,
      };
    };
    const indexChildren = indexes?.kind === "indexEntries"
      ? indexes.items.map((item) => indexNode(
          item.indexEntryReference,
          item.indexType,
          routeForPaimonIndexEntry(item),
        ))
      : [];
    const addressedIndex = (page?.page === "index" || page?.page === "deletion-vector")
      && page.indexEntryReference
      ? {
          reference: page.indexEntryReference,
          label: page.indexLabel ?? labels.indexes,
          request: page.accountRequest,
          currentRoute: page.page === "index",
        }
      : activeDataFileRevealPath?.kind === "deletionVector"
        ? {
            reference: activeDataFileRevealPath.indexEntryReference,
            label: activeDataFileRevealPath.indexLabel || labels.indexes,
            request: undefined,
            currentRoute: false,
          }
        : null;
    if (
      addressedIndex
      && !indexChildren.some((node) => (
        node.id === `account-index:${addressedIndex.reference}`
      ))
    ) {
      const indexEntryReference = addressedIndex.reference;
      const indexLabel = addressedIndex.label;
      const declarationsRequest: PaimonAccountPageRequest = {
        kind: "deletionVectors",
        parent: { kind: "indexEntry", indexEntryReference },
        offset: 0,
        limit: paimonAccountPageLimit(),
      };
      const indexRoute: InspectionRoute = addressedIndex.currentRoute
        && page?.page === "index"
        ? { root: "file", file: paimonRoute(page) }
        : {
            root: "file",
            file: paimonRoute({
              page: "index",
              indexEntryReference,
              indexLabel,
              accountRequest: addressedIndex.request ?? declarationsRequest,
            }),
          };
      indexChildren.push(indexNode(indexEntryReference, indexLabel, indexRoute));
    }
    if (
      activeDataFileRevealPath?.kind === "deletionVector"
      && projection.currentRevisionPage?.kind === "dataFileIdentities"
    ) {
      const path = activeDataFileRevealPath;
      const identity = projection.currentRevisionPage.items.find((candidate) => (
        candidate.dataFileIdentityReference === activeDataFileIdentityReference
      ));
      if (identity) {
        const declarationsRequest: PaimonAccountPageRequest = {
          kind: "deletionVectors",
          parent: { kind: "indexEntry", indexEntryReference: path.indexEntryReference },
          offset: 0,
          limit: paimonAccountPageLimit(),
        };
        ensureNavigationPath(indexChildren, [{
          id: `account-index:${path.indexEntryReference}`,
          label: path.indexLabel,
          route: {
            root: "file",
            file: paimonRoute({
              page: "index",
              indexEntryReference: path.indexEntryReference,
              indexLabel: path.indexLabel,
              accountRequest: declarationsRequest,
            }),
          },
          children: [],
          loadRequest: declarationsRequest,
        }, {
          id: `account-deletion-vector:${path.declarationReference}`,
          label: path.declaredFileName,
          route: {
            root: "file",
            file: paimonRoute({
              page: "deletion-vector",
              declarationReference: path.declarationReference,
              indexEntryReference: path.indexEntryReference,
              indexLabel: path.indexLabel,
              declaredFileName: path.declaredFileName,
              accountRequest: declarationsRequest,
            }),
          },
          children: [],
        }, dataFileIdentityNode(
          identity,
          accountRequest(projection.currentRevisionPage),
          path,
        )]);
      }
    }
    const indexesNode: InspectionNavigationNode = {
      id: "indexes",
      label: labels.indexes,
      route: { root: "file", file: paimonRoute({ page: "index" }) },
      children: indexChildren,
    };
    destinationNodes.set("manifests", manifestsNode);
    destinationNodes.set("data-files", dataFilesNode);
    destinationNodes.set("layout", layoutNode);
    destinationNodes.set("changelog", changelogNode);
    destinationNodes.set("indexes", indexesNode);
    const viewNode = (
      viewId: PaimonStructureViewId,
      label: string,
    ): InspectionNavigationNode => ({
      id: viewId,
      label,
      route: null,
      children: PAIMON_VIEW_DESTINATIONS[viewId]
        .flatMap((id) => destinationNodes.get(id) ?? []),
    });
    children.push({
      id: "current-revision",
      label: labels.currentRevision,
      route: { root: "file", file: paimonRoute({ page: "current-revision" }) },
      children: [
        viewNode("current-state", labels.currentState),
        viewNode("metadata-lineage", labels.metadataLineage),
      ],
    });
  } else {
    const schema = destinationNodes.get("schema");
    if (schema) children.push(schema);
  }
  return {
    id: "file",
    label: session.data.overview?.sourceName ?? labels.fileOverview,
    route: { root: "file", file: paimonRoute({ page: "overview" }) },
    children,
  };
}

function projectNestedFormat(
  session: InspectionSessionBinding,
  labels: InspectionNavigationLabels,
  dataFile: Extract<PaimonTableRoute, { page: "data-file" }>,
  format?: PaimonDataFileIdentityItem["fileFormat"],
): InspectionNavigationNode[] {
  const physical = dataFile.physical;
  // A data file's own Route names no physical page — the file page is the file
  // — so the listings under it are placed by what the file IS, not by where
  // the reader happens to be standing inside it.
  const kind = physical?.kind
    ?? (format === "orc" ? "orcFile" as const : format === "avro" ? "avroFile" as const : null);
  if (!kind || dataFile.fileReference === null) return [];
  const level = (
    next: NonNullable<Extract<PaimonTableRoute, { page: "data-file" }>["physical"]>,
  ): InspectionRoute => ({
    root: "file",
    file: paimonRoute({ ...dataFile, within: null, physical: next }),
  });
  if (kind === "avroFile") {
    const avroPage = physical?.kind === "avroFile" ? physical.page : null;
    const block = avroPage?.page === "block"
      || avroPage?.page === "block-stored-payload"
      ? avroPage.block
      : null;
    return [
      leaf("nested-avro-header", "Header", level({
        kind: "avroFile",
        page: { page: "header" },
      })),
      leaf("nested-avro-schema", labels.formatSchema, level({
        kind: "avroFile",
        page: { page: "schema" },
      })),
      {
        id: "nested-avro-blocks",
        label: "Data Blocks",
        route: level({ kind: "avroFile", page: { page: "blocks" } }),
        children: block === null ? [] : [{
          id: `nested-avro-block:${block}`,
          label: `Block ${block}`,
          route: level({ kind: "avroFile", page: { page: "block", block } }),
          children: avroPage?.page === "block-stored-payload"
            ? [leaf(
                `nested-avro-block-stored:${block}`,
                labels.storedPayload,
                level({ kind: "avroFile", page: avroPage }),
              )]
            : [],
        }],
      },
    ];
  }
  const page = physical?.kind === "orcFile" ? physical.page : null;
  const stripe = page?.page === "stripe"
    || page?.page === "column"
    || page?.page === "stream"
    || page?.page === "stream-stored-payload"
    ? page.stripe
    : null;
  const streamPage = page?.page === "stream" || page?.page === "stream-stored-payload"
    ? page
    : null;
  const nestedStream = streamPage && session.data.targetKind === "paimonTable"
    ? Object.values(session.data.nestedOrc?.streams ?? {})
      .flatMap((window) => window.items)
      .find((item) => (
        item.stripeOrdinal === streamPage.stripe
        && item.streamOrdinal === streamPage.stream
      ))
    : undefined;
  const column = page?.page === "column" ? page.column : nestedStream?.columnId;
  const streamChildren = streamPage
    ? [{
        id: `nested-orc-stream:${stripe}:${streamPage.stream}`,
        label: labels.orcStream(streamPage.stream),
        route: level({
          kind: "orcFile",
          page: { page: "stream", stripe: streamPage.stripe, stream: streamPage.stream },
        }),
        children: streamPage.page === "stream-stored-payload"
          ? [leaf(
              `nested-orc-stream-stored:${stripe}:${streamPage.stream}`,
              labels.storedPayload,
              level({ kind: "orcFile", page: streamPage }),
            )]
          : [],
      }]
    : [];
  const columnChildren = stripe === null || column === undefined ? streamChildren : [{
    id: `nested-orc-column:${stripe}:${column}`,
    label: labels.orcColumn(column),
    route: level({ kind: "orcFile", page: { page: "column", stripe, column } }),
    children: streamChildren,
  }];
  const stripeChildren = stripe === null ? [] : [{
    id: `nested-orc-stripe:${stripe}`,
    label: labels.orcStripe(stripe),
    route: level({ kind: "orcFile", page: { page: "stripe", stripe } }),
    children: columnChildren,
  }];
  return [
    leaf("nested-orc-schema", labels.formatSchema, level({
      kind: "orcFile",
      page: { page: "schema" },
    })),
    {
      id: "nested-orc-stripes",
      label: labels.orcStripes,
      route: level({ kind: "orcFile", page: { page: "stripes" } }),
      children: stripeChildren,
    },
  ];
}

function accountRequest(page: PaimonAccountPage): PaimonAccountPageRequest {
  return {
    kind: page.kind,
    parent: page.parent,
    offset: page.offset,
    limit: page.limit,
  };
}

function projectNestedParquet(
  session: InspectionSessionBinding,
  labels: InspectionNavigationLabels,
  dataFile: Extract<PaimonTableRoute, { page: "data-file" }>,
): InspectionNavigationNode[] {
  if (
    session.data.targetKind !== "paimonTable"
    || !session.data.nested
    || dataFile.fileReference === null
  ) return [];
  const within = dataFile.within;
  const level = (page: ParquetFileRoute): InspectionRoute => ({
    root: "file",
    file: paimonRoute({ ...dataFile, within: page }),
  });
  const rowGroup = within && (
    within.page === "row-group"
    || within.page === "column-chunk"
    || within.page === "page"
    || within.page === "page-stored-payload"
  ) ? within.rowGroup : null;
  const rowGroupChildren: InspectionNavigationNode[] = [];
  if (rowGroup !== null) {
    const columnOrdinal = within
      && (
        within.page === "column-chunk"
        || within.page === "page"
        || within.page === "page-stored-payload"
      )
      ? within.column
      : null;
    const columnChildren: InspectionNavigationNode[] = [];
    if (columnOrdinal !== null) {
      const columnPath = parquetColumnPath(
        session.data.nested,
        rowGroup,
        columnOrdinal,
      );
      const addressedPage = within && (
        within.page === "page"
        || within.page === "page-stored-payload"
      ) ? within : null;
      const pageChildren: InspectionNavigationNode[] = addressedPage
        ? [{
            id: `nested-page:${addressedPage.parquetPage}`,
            label: labels.page(
              addressedPage.parquetPage,
              session.data.nested.pages[
                parquetPageCollectionKey(rowGroup, columnOrdinal)
              ]?.items.find((item) => item.ordinal === addressedPage.parquetPage)?.kind,
            ),
            route: level({
              page: "page",
              rowGroup,
              column: columnOrdinal,
              parquetPage: addressedPage.parquetPage,
            }),
            children: [leaf(
              `nested-page-stored-payload:${addressedPage.parquetPage}`,
              labels.storedPayload,
              level({
                page: "page-stored-payload",
                rowGroup,
                column: columnOrdinal,
                parquetPage: addressedPage.parquetPage,
              }),
            )],
          }]
        : [];
      columnChildren.push({
        id: `nested-column:${columnOrdinal}`,
        label: columnPath ?? labels.columnChunk(columnOrdinal),
        route: level({ page: "column-chunk", rowGroup, column: columnOrdinal }),
        children: pageChildren,
      });
    }
    rowGroupChildren.push({
      id: `nested-row-group:${rowGroup}`,
      label: labels.rowGroup(rowGroup),
      route: level({ page: "row-group", rowGroup }),
      children: columnChildren,
    });
  }
  return [{
    id: "nested-row-groups",
    label: labels.rowGroups,
    route: level({ page: "row-groups" }),
    children: rowGroupChildren,
  }];
}

function chain(nodes: InspectionNavigationNode[]): InspectionNavigationNode[] {
  if (nodes.length < 2) return nodes;
  const [first, ...rest] = nodes;
  return [{ ...first, children: chain(rest) }];
}

function leaf(
  id: string,
  label: string,
  route: InspectionRoute,
): InspectionNavigationNode {
  return { id, label, route, children: [] };
}

function ensureNavigationPath(
  siblings: InspectionNavigationNode[],
  path: readonly InspectionNavigationNode[],
) {
  const [next, ...rest] = path;
  if (!next) return;
  const existing = siblings.find((node) => node.id === next.id);
  if (existing) {
    ensureNavigationPath(existing.children, rest);
    return;
  }
  siblings.push({
    ...next,
    children: [...next.children],
  });
  ensureNavigationPath(siblings.at(-1)!.children, rest);
}
