import type { InspectionSessionBinding } from "../../types";
import { csvRoute } from "../../workbench/inspectionRoute";
import type {
  InspectionNavigationLabels,
  InspectionNavigationNode,
} from "../../components/workbench/inspectionNavigationModel";

export function projectCsvNavigation(
  session: InspectionSessionBinding,
  labels: InspectionNavigationLabels,
): InspectionNavigationNode {
  if (session.data.targetKind !== "csvFile") {
    throw new Error("CSV navigation cannot project another target kind");
  }
  return {
    id: "file",
    label: labels.fileOverview,
    route: { root: "file", file: csvRoute({ page: "overview" }) },
    children: [{
      id: "csv-contract",
      label: labels.csvContract,
      route: { root: "file", file: csvRoute({ page: "contract" }) },
      children: [],
    }],
  };
}
