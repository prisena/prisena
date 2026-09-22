import { Component, type ReactNode } from "react";
import { useI18n, type MessageKey } from "../../i18n";
import type { InspectionSessionBinding } from "../../types";
import { inspectionRouteKey } from "../../workbench/inspectionRoute";
import "./workbenchSurfaceBoundary.css";

type Surface = "file" | "run" | "tool";

const FAILURE_TITLE: Record<Surface, MessageKey> = {
  file: "surfaceFailure.fileTitle",
  run: "surfaceFailure.runTitle",
  tool: "surfaceFailure.toolTitle",
};

/** Presentation identity only: progress and hover updates must not retry a failed view. */
export function sessionPresentationResetKey(
  session: Pick<InspectionSessionBinding, "tab" | "route"> | null,
): string {
  if (session === null) return "no-session";
  const { tab, route } = session;
  return JSON.stringify([
    tab.tabId, tab.sessionId, tab.sourceRevision,
    tab.kind === "run" ? tab.runId : null,
    inspectionRouteKey(route),
  ]);
}

/** A local render retry owns no source, Job or Session actions. */
export function WorkbenchSurfaceBoundary({ surface, resetKey, children }: {
  surface: Surface;
  resetKey: string;
  children: ReactNode;
}) {
  const { t } = useI18n();
  return (
    <SurfaceBoundary
      resetKey={resetKey}
      fallback={(retry) => (
        <section className="workbench-surface-failure" data-surface-failure={surface} role="alert">
          <strong>{t(FAILURE_TITLE[surface])}</strong>
          <p>{t("surfaceFailure.body")}</p>
          <button type="button" onClick={retry}>{t("surfaceFailure.retry")}</button>
          <p className="workbench-surface-failure__hint">{t("surfaceFailure.retryHint")}</p>
        </section>
      )}
    >
      {children}
    </SurfaceBoundary>
  );
}

class SurfaceBoundary extends Component<{
  resetKey: string;
  fallback(retry: () => void): ReactNode;
  children: ReactNode;
}, { resetKey: string; failed: boolean }> {
  state = { resetKey: this.props.resetKey, failed: false };

  static getDerivedStateFromProps(
    props: { resetKey: string },
    state: { resetKey: string; failed: boolean },
  ) {
    return props.resetKey === state.resetKey ? null : { resetKey: props.resetKey, failed: false };
  }

  static getDerivedStateFromError() {
    // Arbitrary plugin exceptions can contain source data or paths. The UI
    // keeps only a failure bit; it never renders the thrown value or stack.
    return { failed: true };
  }

  render() {
    return this.state.failed
      ? this.props.fallback(() => this.setState({ failed: false }))
      : this.props.children;
  }
}
