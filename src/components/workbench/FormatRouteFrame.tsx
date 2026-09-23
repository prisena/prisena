import type { ReactNode } from "react";
import type {
  InspectionPreviewScope,
  InspectionSessionBinding,
} from "../../types";
import {
  isRequestableCallability,
  type FormatNativeActionProjection,
} from "../../formats/frontend/types";
import { DataActionButton } from "../primitives/DataActionButton";
import { RouteActionScope } from "../primitives/AccountGridPage";
import { useI18n } from "../../i18n";
import { formatCallabilityMessageKey } from "./workerAvailabilityCopy";

/** Shared File-route chrome; format modules own the content and action meaning. */
export function FormatRouteFrame({
  scope,
  ui,
  actions,
  previewAdmission,
  introspect,
  showUnavailableActions = false,
  leadingActions,
  children,
}: {
  scope: InspectionPreviewScope;
  ui: InspectionSessionBinding["ui"];
  actions: InspectionSessionBinding["actions"];
  previewAdmission?: FormatNativeActionProjection<"preview">;
  introspect?: {
    admission?: FormatNativeActionProjection;
    busy: boolean;
    onInvoke(): void;
  };
  children: ReactNode;
  showUnavailableActions?: boolean;
  leadingActions?: ReactNode;
}) {
  const { t } = useI18n();
  const allowed = (action: FormatNativeActionProjection | undefined) => action === undefined
    || (action.kind === "function" && isRequestableCallability(action.callability));
  const reason = (action: FormatNativeActionProjection | undefined) => {
    if (allowed(action)) return undefined;
    return t(action?.kind === "function" ? formatCallabilityMessageKey(action.callability)
      : action?.kind === "notApplicable" ? "plugins.notApplicable" : "plugins.capabilityMissing");
  };
  const loading = ui.busy === "preview";
  const previewVisible = showUnavailableActions || formatActionIsPresented(previewAdmission);
  const introspectVisible = introspect !== undefined
    && (showUnavailableActions || formatActionIsPresented(introspect.admission));
  const routeActions = previewVisible || introspectVisible || leadingActions
    ? (
        <>
          {leadingActions}
          {previewVisible && (
            <DataActionButton
              kind="preview"
              busy={loading}
              disabled={(ui.busy !== null && !loading) || (showUnavailableActions && !allowed(previewAdmission))}
              unavailableReason={showUnavailableActions ? reason(previewAdmission) : undefined}
              onInvoke={() => void actions.loadPreview(scope, 0)}
            />
          )}
          {introspectVisible && introspect && (
            <DataActionButton
              kind="introspect"
              busy={introspect.busy}
              disabled={ui.busy === "opening" || ui.busy === "query" || (showUnavailableActions && !allowed(introspect.admission))}
              unavailableReason={showUnavailableActions ? reason(introspect.admission) : undefined}
              onInvoke={introspect.onInvoke}
            />
          )}
        </>
      )
    : null;
  return (
    <RouteActionScope actions={routeActions}>
      <div className="data-route-page">{children}</div>
    </RouteActionScope>
  );
}

/** Applicability and live Callability are separate from whether a slot exists. */
export function formatActionIsPresented(
  action: FormatNativeActionProjection | undefined,
): boolean {
  if (action === undefined) return true;
  if (action.kind === "function") return isRequestableCallability(action.callability);
  return action.kind === "unresolved";
}
