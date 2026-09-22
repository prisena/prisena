import type {
  CsvFileRoute,
  CsvInspectorActions,
  CsvInspectorData,
  InspectionSessionBinding,
} from "../../types";
import type {
  FormatCapabilities,
  FormatNativeActionProjection,
} from "../../formats/frontend/types";
import { useQuickLookPicture } from "../quicklook/useQuickLookPicture";
import {
  FormatRouteFrame,
  formatActionIsPresented,
} from "../workbench/FormatRouteFrame";
import { CsvStructureView } from "./CsvStructureViews";
import { csvQuickLookSubject } from "./quickLookCsv";

export interface CsvFileRouteViewProps {
  ui: InspectionSessionBinding["ui"];
  data: CsvInspectorData;
  actions: CsvInspectorActions;
  page: CsvFileRoute;
  formatCapabilities: FormatCapabilities;
  projectPreview(
    capabilities: FormatCapabilities,
    route: CsvFileRoute,
  ): FormatNativeActionProjection<"preview">;
  projectQuickLook(
    capabilities: FormatCapabilities,
    route: CsvFileRoute,
  ): FormatNativeActionProjection<"quickLook">;
}

/** Complete standalone CSV File-route presentation owned by its module. */
export function CsvFileRouteView({
  ui,
  data,
  actions,
  page,
  formatCapabilities,
  projectPreview,
  projectQuickLook,
}: CsvFileRouteViewProps) {
  const quickLook = projectQuickLook(formatCapabilities, page);
  const picture = useQuickLookPicture({
    subject: formatActionIsPresented(quickLook)
      ? csvQuickLookSubject(page)
      : null,
    quickLook: data.quickLook,
    actions,
    expanded: ui.quickLookExpanded,
    hoverKey: ui.quickLookHover,
  });
  return (
    <FormatRouteFrame
      scope={{ kind: "file" }}
      ui={ui}
      actions={actions}
      previewAdmission={projectPreview(formatCapabilities, page)}
    >
      <CsvStructureView data={data} route={page} picture={picture} />
    </FormatRouteFrame>
  );
}
