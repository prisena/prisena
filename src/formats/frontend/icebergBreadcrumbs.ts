import type {
  InspectionRoute,
  InspectionSessionBinding,
} from "../../types";
import {
  addressedParquetPage,
  icebergRoute,
} from "../../workbench/inspectionRoute";
import { icebergRouteTitle } from "../../components/iceberg/IcebergStructureViews";
import { avroBreadcrumbItem } from "./avroBreadcrumbs";
import { parquetLevelBreadcrumbItems } from "./parquetBreadcrumbs";
import type {
  BreadcrumbItem,
  Translate,
} from "../../components/workbench/PaneNavigation";

export function projectIcebergBreadcrumbs(
  session: InspectionSessionBinding,
  sourceItems: readonly BreadcrumbItem[],
  t: Translate,
): BreadcrumbItem[] {
  const items = [...sourceItems];
  if (session.route.root !== "file") return items;
  const route = session.route;
  if (session.data.targetKind !== "icebergTable" || route.file.kind !== "icebergTable") {
    return items;
  }
  const page = route.file.page;
  if (page.page === "overview") return items;
  const boundRoute: InspectionRoute = {
    root: "file",
    file: icebergRoute({ page: "bound-snapshot" }),
  };
  items.push({
    key: "iceberg-bound-snapshot",
    label: icebergRouteTitle({ page: "bound-snapshot" }, t),
    tone: "manifest",
    route: page.page === "bound-snapshot" ? undefined : boundRoute,
  });
  if (page.page === "bound-snapshot") return items;
  const simple: Partial<Record<typeof page.page, { label: string; tone: BreadcrumbItem["tone"] }>> = {
    // One label source with the page heading, so a Route cannot read two ways
    // depending on which band names it.
    schema: { label: icebergRouteTitle({ page: "schema" }, t), tone: "schema" },
    "partition-specs": { label: icebergRouteTitle({ page: "partition-specs" }, t), tone: "schema" },
    "sort-orders": { label: icebergRouteTitle({ page: "sort-orders" }, t), tone: "schema" },
    "manifest-occurrences": { label: icebergRouteTitle({ page: "manifest-occurrences" }, t), tone: "manifest" },
    "manifest-artifacts": { label: icebergRouteTitle({ page: "manifest-artifacts" }, t), tone: "manifest" },
    "file-identities": { label: icebergRouteTitle({ page: "file-identities" }, t), tone: "data-file" },
  };
  const direct = simple[page.page];
  if (direct) return [...items, { key: `iceberg-${page.page}`, ...direct }];
  if (page.page === "manifest-occurrence") {
    return [...items, {
      key: "iceberg-manifest-occurrences",
      label: icebergRouteTitle({ page: "manifest-occurrences" }, t),
      tone: "manifest",
      route: { root: "file", file: icebergRoute({ page: "manifest-occurrences" }) },
    }, {
      key: page.occurrenceRef,
      label: page.occurrenceRef,
      tone: "manifest",
    }];
  }
  if (page.page === "manifest" || page.page === "manifest-entry") {
    items.push({
      key: "iceberg-manifest-artifacts",
      label: icebergRouteTitle({ page: "manifest-artifacts" }, t),
      tone: "manifest",
      route: { root: "file", file: icebergRoute({ page: "manifest-artifacts" }) },
    }, {
      key: page.manifestRef,
      label: page.manifestRef,
      tone: "manifest",
      route: page.page === "manifest-entry"
        ? { root: "file", file: icebergRoute({ page: "manifest", manifestRef: page.manifestRef }) }
        : undefined,
    });
    if (page.page === "manifest-entry") {
      items.push({ key: page.entryRef, label: page.entryRef, tone: "data-file" });
    }
    return items;
  }
  if (page.page === "retained-value") {
    return [...items, {
      key: page.valueRef,
      label: icebergRouteTitle(page, t),
      tone: "page",
    }];
  }
  if (page.page !== "file-identity") return items;
  const memberRoute: InspectionRoute = {
    root: "file",
    file: icebergRoute({ ...page, within: null, physical: null }),
  };
  items.push({
    key: "iceberg-file-identities",
    label: icebergRouteTitle({ page: "file-identities" }, t),
    tone: "data-file",
    route: { root: "file", file: icebergRoute({ page: "file-identities" }) },
  }, {
    key: page.identityRef,
    label: page.fileName ?? page.identityRef,
    tone: "data-file",
    route: page.within || page.physical ? memberRoute : undefined,
  });
  if (page.physical?.kind === "orcFile") {
    const physical = page.physical.page;
    if (physical.page === "overview") return items;
    return [...items, {
      key: `iceberg-orc-${physical.page}`,
      // ORC's own nouns, from the keys the ORC views already use.
      label: physical.page === "schema"
        ? t("nav.schema")
        : "stripe" in physical
          ? t("orc.stripeLabel", { stripe: physical.stripe })
          : t("orc.stripes"),
      tone: "row-group",
    }];
  }
  if (page.physical?.kind === "avroFile") {
    const physical = page.physical.page;
    if (physical.page === "overview") return items;
    if (physical.page === "block-stored-payload") {
      return [...items, avroBreadcrumbItem({ page: "block", block: physical.block }, t), {
        key: `iceberg-avro-stored-${physical.block}`,
        label: t("pages.byteViewerStoredLayer"),
        tone: "page",
      }];
    }
    return [...items, avroBreadcrumbItem(physical, t)];
  }
  const within = addressedParquetPage(route);
  if (!within || !session.data.nested) return items;
  return [...items, ...parquetLevelBreadcrumbItems(
    within,
    session.data.nested,
    (nestedPage) => icebergRoute({ ...page, within: nestedPage, physical: null }),
    t,
  )];
}
