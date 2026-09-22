import { BUILD_QUERY } from "../../buildSelection";
import type {
  InspectionRoute,
  InspectionSessionBinding,
} from "../../types";
import { inspectionRouteKey, avroRoute } from "../../workbench/inspectionRoute";
import { appendStandaloneAvroOutline } from "../../components/workbench/paimonOutlineStructureModel";
import type {
  InspectionOutlineLoad,
  InspectionOutlineRow,
} from "../../components/workbench/inspectionOutlineModel";
import type { InspectionNavigationLabels } from "../../components/workbench/inspectionNavigationModel";
import {
  formatFunctionIsRequestable,
  type FormatCapabilities,
} from "./types";

export function projectAvroOutline(
  session: InspectionSessionBinding,
  labels: InspectionNavigationLabels,
  expandedIds: ReadonlySet<string>,
): readonly InspectionOutlineRow[] {
  if (session.data.targetKind !== "avroFile") {
    throw new Error("Avro Outline cannot project another target kind");
  }
  const rows: InspectionOutlineRow[] = [];
  const currentKey = inspectionRouteKey(session.route);
  const append = (
    id: string,
    label: string,
    route: InspectionRoute,
    depth: number,
    expandable: boolean,
  ) => rows.push({
    id,
    label,
    route,
    depth,
    current: inspectionRouteKey(route) === currentKey,
    expandable,
    expanded: expandable && expandedIds.has(id),
  });
  append(
    "file",
    labels.fileOverview,
    { root: "file", file: avroRoute({ page: "overview" }) },
    0,
    true,
  );
  if (expandedIds.has("file")) {
    appendStandaloneAvroOutline({
      data: session.data,
      depth: 1,
      expandedIds,
      labels,
      currentKey,
      rows,
    });
  }
  append("revision", labels.revision, { root: "revision" }, 0, false);
  if (BUILD_QUERY) append("query", labels.query, { root: "query" }, 0, false);
  return rows;
}

export function avroOutlineAncestorIds(
  session: InspectionSessionBinding,
): readonly string[] {
  if (session.data.targetKind !== "avroFile" || session.route.root !== "file") {
    return [];
  }
  if (session.route.file.kind !== "avroFile") return [];
  const page = session.route.file.page;
  if (page.page === "overview") return [];
  if (page.page === "block") return ["file", "avro-blocks"];
  if (page.page === "block-stored-payload") {
    return ["file", "avro-blocks", `avro-block:${page.block}`];
  }
  return ["file"];
}

export function avroOutlineLoadIsAvailable(
  _load: InspectionOutlineLoad,
  _capabilities: FormatCapabilities,
): boolean {
  return true;
}

export function avroOutlineRouteAllowsExpansion(
  route: InspectionRoute | null,
  capabilities: FormatCapabilities,
): boolean {
  if (route?.root !== "file" || route.file.kind !== "avroFile") return true;
  switch (route.file.page.page) {
    case "overview":
      return formatFunctionIsRequestable(capabilities, "avro.header")
        || formatFunctionIsRequestable(capabilities, "avro.schema")
        || formatFunctionIsRequestable(capabilities, "avro.blocks");
    case "header": return formatFunctionIsRequestable(capabilities, "avro.header");
    case "schema": return formatFunctionIsRequestable(capabilities, "avro.schema");
    case "blocks": return formatFunctionIsRequestable(capabilities, "avro.blocks");
    case "block": return formatFunctionIsRequestable(capabilities, "avro.block-detail");
    case "block-stored-payload": return false;
  }
}
