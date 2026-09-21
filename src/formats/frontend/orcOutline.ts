import { BUILD_QUERY } from "../../buildSelection";
import type {
  InspectionRoute,
  InspectionSessionBinding,
} from "../../types";
import {
  inspectionRouteKey,
  orcRoute,
} from "../../workbench/inspectionRoute";
import { appendStandaloneOrcOutline } from "../../components/workbench/paimonOutlineStructureModel";
import type {
  InspectionOutlineLoad,
  InspectionOutlineRow,
} from "../../components/workbench/inspectionOutlineModel";
import type { InspectionNavigationLabels } from "../../components/workbench/inspectionNavigationModel";
import {
  formatFunctionIsRequestable,
  type FormatCapabilities,
} from "./types";

/** Standalone ORC's complete bounded/lazy Outline projection. */
export function projectOrcOutline(
  session: InspectionSessionBinding,
  labels: InspectionNavigationLabels,
  expandedIds: ReadonlySet<string>,
): readonly InspectionOutlineRow[] {
  if (session.data.targetKind !== "orcFile") {
    throw new Error("ORC Outline cannot project another target kind");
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
    { root: "file", file: orcRoute({ page: "overview" }) },
    0,
    true,
  );
  if (expandedIds.has("file")) {
    appendStandaloneOrcOutline({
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

export function orcOutlineAncestorIds(
  session: InspectionSessionBinding,
): readonly string[] {
  if (session.data.targetKind !== "orcFile" || session.route.root !== "file") {
    return [];
  }
  if (session.route.file.kind !== "orcFile") return [];
  const page = session.route.file.page;
  if (page.page === "overview") return [];
  if (page.page === "schema" || page.page === "stripes") return ["file"];
  const ancestors = ["file", "orc-stripes", `orc-stripe:${page.stripe}`];
  if (page.page === "stripe") return ["file", "orc-stripes"];
  if (page.page === "column" || page.page === "stripe-streams") return ancestors;
  const stream = Object.values(session.data.streams)
    .flatMap((window) => window.items)
    .find((candidate) => (
      candidate.stripeOrdinal === page.stripe
      && candidate.streamOrdinal === page.stream
    ));
  if (stream) ancestors.push(`orc-column:${page.stripe}:${stream.columnId}`);
  if (page.page === "stream-stored-payload" || page.page === "stream-entries") {
    ancestors.push(`orc-stream:${page.stripe}:${page.stream}`);
  }
  return ancestors;
}

export function orcOutlineLoadIsAvailable(
  load: InspectionOutlineLoad,
  capabilities: FormatCapabilities,
): boolean {
  switch (load.kind) {
    case "orcSchema":
      return formatFunctionIsRequestable(capabilities, "orc.schema");
    case "orcStripes":
      return formatFunctionIsRequestable(capabilities, "orc.stripes");
    case "orcColumns":
    case "orcStreams":
      return formatFunctionIsRequestable(capabilities, "orc.streams");
    default:
      return true;
  }
}

export function orcOutlineRouteAllowsExpansion(
  route: InspectionRoute | null,
  capabilities: FormatCapabilities,
): boolean {
  if (route?.root !== "file" || route.file.kind !== "orcFile") return true;
  switch (route.file.page.page) {
    case "overview":
      return formatFunctionIsRequestable(capabilities, "orc.schema")
        || formatFunctionIsRequestable(capabilities, "orc.stripes");
    case "schema":
      return formatFunctionIsRequestable(capabilities, "orc.schema");
    case "stripes":
      return formatFunctionIsRequestable(capabilities, "orc.stripes");
    case "stripe":
    case "stripe-streams":
    case "column":
      return formatFunctionIsRequestable(capabilities, "orc.streams");
    case "stream":
      return formatFunctionIsRequestable(capabilities, "orc.stream-introspect");
    case "stream-entries":
    case "stream-stored-payload":
      return false;
  }
}
