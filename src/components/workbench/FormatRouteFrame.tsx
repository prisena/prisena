import type { ReactNode } from "react";
import type {
  InspectionPreviewScope,
  InspectionSessionBinding,
} from "../../types";
import {
  isRequestableCallability,
  type FormatNativeActionProjection,
} from "../../formats/frontend";
import { DataActionButton } from "../primitives/DataActionButton";
import { RouteActionScope } from "../primitives/AccountGridPage";

/** Shared File-route chrome; format modules own the content and action meaning. */
export function FormatRouteFrame({
  scope,
  ui,
  actions,
  previewAdmission,
  introspect,
  children,
}: {
  scope: InspectionPreviewScope;
  ui: InspectionSessionBinding["ui"];
  actions: InspectionSessionBinding["actions"];
  previewAdmission?: FormatNativeActionProjection<"preview">;
  introspect?: {
    admission?: FormatNativeActionProjection<"pageIntrospect">;
    busy: boolean;
    onInvoke(): void;
  };
  children: ReactNode;
}) {
  const loading = ui.busy === "preview";
  const previewVisible = formatActionIsPresented(previewAdmission);
  const introspectVisible = introspect !== undefined
    && formatActionIsPresented(introspect.admission);
  const routeActions = previewVisible || introspectVisible
    ? (
        <>
          {previewVisible && (
            <DataActionButton
              kind="preview"
              busy={loading}
              disabled={ui.busy !== null && !loading}
              onInvoke={() => void actions.loadPreview(scope, 0)}
            />
          )}
          {introspectVisible && introspect && (
            <DataActionButton
              kind="introspect"
              busy={introspect.busy}
              disabled={ui.busy === "opening" || ui.busy === "query"}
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
