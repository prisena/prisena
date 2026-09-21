import type { InspectionSessionBinding } from "../../types";
import { orcRoute } from "../../workbench/inspectionRoute";
import type {
  BreadcrumbItem,
  Translate,
} from "../../components/workbench/PaneNavigation";

/** Standalone ORC Breadcrumb projection owned by its frontend module. */
export function projectOrcBreadcrumbs(
  session: InspectionSessionBinding,
  items: readonly BreadcrumbItem[],
  t: Translate,
): BreadcrumbItem[] {
  if (session.data.targetKind !== "orcFile") {
    throw new Error("ORC Breadcrumbs cannot project another target kind");
  }
  if (session.route.root !== "file") return [...items];
  const page = session.route.file.kind === "orcFile"
    ? session.route.file.page
    : null;
  if (!page || page.page === "overview") return [...items];
  if (page.page === "schema") {
    return [...items, { key: "schema", label: t("nav.schema"), tone: "schema" }];
  }
  const stripe = "stripe" in page ? page.stripe : null;
  const stream = page.page === "stream" || page.page === "stream-stored-payload"
    ? Object.values(session.data.streams)
      .flatMap((window) => window.items)
      .find((item) => (
        item.stripeOrdinal === page.stripe
        && item.streamOrdinal === page.stream
      ))
    : undefined;
  const column = page.page === "column" ? page.column : stream?.columnId;
  return [
    ...items,
    {
      key: "stripes",
      label: t("orc.stripes"),
      tone: "row-group",
      route: { root: "file", file: orcRoute({ page: "stripes" }) },
    },
    ...(stripe === null ? [] : [{
      key: `stripe-${stripe}`,
      label: t("orc.stripeLabel", { stripe }),
      tone: "row-group" as const,
      route: { root: "file" as const, file: orcRoute({ page: "stripe", stripe }) },
    }]),
    ...(column === undefined ? [] : [{
      key: `column-${column}`,
      label: t("orc.columnLabel", { column }),
      tone: "column-chunk" as const,
      route: {
        root: "file" as const,
        file: orcRoute({ page: "column", stripe: stripe ?? 0, column }),
      },
    }]),
    ...(page.page === "stream" || page.page === "stream-stored-payload" ? [{
      key: `stream-${page.stream}`,
      label: t("orc.streamLabel", { stream: page.stream }),
      tone: "page" as const,
      route: page.page === "stream-stored-payload"
        ? {
            root: "file" as const,
            file: orcRoute({
              page: "stream",
              stripe: page.stripe,
              stream: page.stream,
            }),
          }
        : undefined,
    }] : []),
    ...(page.page === "stream-stored-payload" ? [{
      key: `stream-stored-${page.stream}`,
      label: t("pages.byteViewerStoredLayer"),
      tone: "page" as const,
    }] : []),
  ];
}
