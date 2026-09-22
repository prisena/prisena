import type {
  InspectionRoute,
  InspectionSessionBinding,
} from "../../types";
import { avroRoute } from "../../workbench/inspectionRoute";
import type {
  InspectionNavigationLabels,
  InspectionNavigationNode,
} from "../../components/workbench/inspectionNavigationModel";

export function projectAvroNavigation(
  session: InspectionSessionBinding,
  labels: InspectionNavigationLabels,
): InspectionNavigationNode {
  if (session.data.targetKind !== "avroFile") {
    throw new Error("Avro navigation cannot project another target kind");
  }
  const page = session.route.root === "file" && session.route.file.kind === "avroFile"
    ? session.route.file.page
    : null;
  const block = page?.page === "block" || page?.page === "block-stored-payload"
    ? page.block
    : null;
  const blockChildren = block === null ? [] : [{
    id: `avro-block:${block}`,
    label: labels.avroBlock(block),
    route: { root: "file" as const, file: avroRoute({ page: "block", block }) },
    children: page?.page === "block-stored-payload"
      ? [leaf(
          `avro-block-stored:${block}`,
          labels.storedPayload,
          { root: "file", file: avroRoute(page) },
        )]
      : [],
  }];
  return {
    id: "file",
    label: labels.fileOverview,
    route: { root: "file", file: avroRoute({ page: "overview" }) },
    children: [
      leaf("avro-header", labels.avroHeader, {
        root: "file",
        file: avroRoute({ page: "header" }),
      }),
      leaf("schema", labels.schema, {
        root: "file",
        file: avroRoute({ page: "schema" }),
      }),
      {
        id: "avro-blocks",
        label: labels.avroBlocks,
        route: { root: "file", file: avroRoute({ page: "blocks" }) },
        children: blockChildren,
      },
    ],
  };
}

function leaf(
  id: string,
  label: string,
  route: InspectionRoute,
): InspectionNavigationNode {
  return { id, label, route, children: [] };
}
