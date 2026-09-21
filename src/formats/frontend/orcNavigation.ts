import type {
  InspectionRoute,
  InspectionSessionBinding,
} from "../../types";
import { orcRoute } from "../../workbench/inspectionRoute";
import type {
  InspectionNavigationLabels,
  InspectionNavigationNode,
} from "../../components/workbench/inspectionNavigationModel";

/** Standalone ORC's format-native Quick Navigation tree. */
export function projectOrcNavigation(
  session: InspectionSessionBinding,
  labels: InspectionNavigationLabels,
): InspectionNavigationNode {
  if (session.data.targetKind !== "orcFile") {
    throw new Error("ORC navigation cannot project another target kind");
  }
  const page = session.route.root === "file" && session.route.file.kind === "orcFile"
    ? session.route.file.page
    : null;
  const stripeChildren: InspectionNavigationNode[] = [];
  if (page && (
    page.page === "stripe"
    || page.page === "column"
    || page.page === "stream"
    || page.page === "stream-stored-payload"
  )) {
    const stream = page.page === "stream" || page.page === "stream-stored-payload"
      ? Object.values(session.data.streams)
        .flatMap((window) => window.items)
        .find((item) => (
          item.stripeOrdinal === page.stripe
          && item.streamOrdinal === page.stream
        ))
      : undefined;
    const column = page.page === "column" ? page.column : stream?.columnId;
    const streamChildren = page.page === "stream" || page.page === "stream-stored-payload"
      ? [{
          id: `orc-stream:${page.stripe}:${page.stream}`,
          label: labels.orcStream(page.stream),
          route: {
            root: "file" as const,
            file: orcRoute({ page: "stream", stripe: page.stripe, stream: page.stream }),
          },
          children: page.page === "stream-stored-payload"
            ? [leaf(
                `orc-stream-stored:${page.stripe}:${page.stream}`,
                labels.storedPayload,
                { root: "file", file: orcRoute(page) },
              )]
            : [],
        }]
      : [];
    const columnChildren = column === undefined ? streamChildren : [{
      id: `orc-column:${page.stripe}:${column}`,
      label: labels.orcColumn(column),
      route: {
        root: "file" as const,
        file: orcRoute({ page: "column", stripe: page.stripe, column }),
      },
      children: streamChildren,
    }];
    stripeChildren.push({
      id: `orc-stripe:${page.stripe}`,
      label: labels.orcStripe(page.stripe),
      route: { root: "file", file: orcRoute({ page: "stripe", stripe: page.stripe }) },
      children: columnChildren,
    });
  }
  return {
    id: "file",
    label: labels.fileOverview,
    route: { root: "file", file: orcRoute({ page: "overview" }) },
    children: [
      leaf("schema", labels.schema, { root: "file", file: orcRoute({ page: "schema" }) }),
      {
        id: "orc-stripes",
        label: labels.orcStripes,
        route: { root: "file", file: orcRoute({ page: "stripes" }) },
        children: stripeChildren,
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
