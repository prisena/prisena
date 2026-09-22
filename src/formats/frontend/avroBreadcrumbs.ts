import type {
  AvroFileRoute,
  InspectionSessionBinding,
} from "../../types";
import { avroRoute } from "../../workbench/inspectionRoute";
import type {
  BreadcrumbItem,
  Translate,
} from "../../components/workbench/PaneNavigation";

export function projectAvroBreadcrumbs(
  session: InspectionSessionBinding,
  items: readonly BreadcrumbItem[],
  t: Translate,
): BreadcrumbItem[] {
  if (session.data.targetKind !== "avroFile") {
    throw new Error("Avro Breadcrumbs cannot project another target kind");
  }
  if (session.route.root !== "file" || session.route.file.kind !== "avroFile") {
    return [...items];
  }
  const page = session.route.file.page;
  if (page.page === "overview") return [...items];
  if (page.page === "block-stored-payload") {
    return [...items, {
      ...avroBreadcrumbItem({ page: "block", block: page.block }, t),
      route: {
        root: "file",
        file: avroRoute({ page: "block", block: page.block }),
      },
    }, {
      key: `avro-block-stored-${page.block}`,
      label: t("pages.byteViewerStoredLayer"),
      tone: "page",
    }];
  }
  return [...items, avroBreadcrumbItem(page, t)];
}

/** Shared vocabulary for standalone and private-child Avro routes. */
export function avroBreadcrumbItem(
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
