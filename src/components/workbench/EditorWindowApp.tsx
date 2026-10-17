import { EditorProjectionReceiver } from "../../performance/editorProjectionPerformance";
import { PerformanceProfiler } from "../../performance/PerformanceProfiler";
import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { flushSync } from "react-dom";
import type { WorkbenchProps } from "../../types";
import { performanceCaptureClient } from "../../api/performanceCapture";
import { nativeWindowLabel } from "../../api";
import { parentEditorWindowHost } from "../../editorWindows";
import { useI18n } from "../../i18n";
import { InspectorWorkbench } from "./InspectorWorkbench";
import { workbenchTabTitle } from "./workbenchTabPresentation";
import { focusSqlEditor, preloadSqlEditor } from "../sql-editor/LazyCodeMirrorEditor";
import { preloadDeferredPresentations } from "./deferredPresentations";
import { deliverQueryMenuCommand } from "../../nativeQueryMenu";

/**
 * How long a window that is already on screen stays a bare themed surface. The
 * reveal is ordered as soon as the Tab leaves its source, so the first frames
 * are a blank themed window — which reads as the window arriving — whereas a
 * message reads as a stall. Only a wait longer than this is worth explaining
 * (ADR-0125).
 */
export const EDITOR_WINDOW_EXPLANATION_DELAY_MS = 400;

export interface EditorWindowTimers {
  setTimeout(run: () => void, delay: number): number;
  clearTimeout(handle: number): void;
}

/**
 * The delayed explanation, without React's scheduling, so the delay itself can
 * be exercised. Nothing is scheduled until the owner says this window has been
 * presented: a warm document nobody can see has no wait to explain. Returns the
 * same disposal the effect returns.
 */
export function explainEditorWindowWaitAfterDelay(
  presented: boolean,
  explain: () => void,
  timers: EditorWindowTimers = window,
): (() => void) | undefined {
  if (!presented) return undefined;
  const handle = timers.setTimeout(explain, EDITOR_WINDOW_EXPLANATION_DELAY_MS);
  return () => timers.clearTimeout(handle);
}

export function EditorWindowApp({ id }: { id: string }) {
  const { t } = useI18n();
  const [props, setProps] = useState<WorkbenchProps | null>(null);
  const received = useRef<WorkbenchProps | null>(null);
  const projection = useRef<EditorProjectionReceiver | null>(null);
  if (!projection.current) projection.current = new EditorProjectionReceiver();
  const [failed, setFailed] = useState(false);
  const [presented, setPresented] = useState(false);
  const [explaining, setExplaining] = useState(false);
  useEffect(() => explainEditorWindowWaitAfterDelay(presented, () => setExplaining(true)), [presented]);
  useEffect(() => {
    const host = parentEditorWindowHost();
    if (!host) { setFailed(true); return; }
    let disposed = false;
    let disconnect: (() => void) | undefined;
    const label = nativeWindowLabel();
    // Closing this window closes its Tabs, as closing an upstream auxiliary
    // window closes its editors (ADR-0172); dragging a Tab out keeps it.
    const closing = () => host.windowClosing(id, window);
    window.addEventListener("beforeunload", closing);
    // Preparation includes the child's editor and deferred view modules, not a
    // second SQL document, query or Run read. A moved Query, Plans or Generate
    // route must not lazy-load after the drop.
    const ready = label
      ? Promise.all([preloadSqlEditor(), preloadDeferredPresentations()])
      : Promise.resolve();
    void ready.then(() => {
      if (disposed) return;
      disconnect = host.connect(id, window, (snapshot, token) => {
        projection.current?.receive(snapshot,token);
        const nextIds = new Set(snapshot?.panes.flatMap((pane) => pane.tabs.map((tab) => tab.tabId)) ?? []);
        const withdrawn = received.current?.panes.some((pane) => pane.tabs.some((tab) => !nextIds.has(tab.tabId)));
        received.current = snapshot;
        // Withdraw a moved Tab even when other Tabs remain in this source
        // window. The target must never appear before the old UI releases it.
        if (snapshot === null || withdrawn) flushSync(() => setProps(snapshot));
        else setProps(snapshot);
      }, {
        nativeLabel: label, onPresented: () => setPresented(true),
        onPerformanceState: state => { void performanceCaptureClient.start(state); }, focusSqlEditor,
        // A native Query menu command the owner received for this window, which
        // this window's Workbench decides against its own active Tab (#658 D3).
        queryMenuCommand: deliverQueryMenuCommand,
      });
      if (label) void performanceCaptureClient.start();
    }).catch(() => { if (!disposed) setFailed(true); });
    return () => {
      disposed = true;
      projection.current?.cancel();
      performanceCaptureClient.dispose();
      disconnect?.();
      window.removeEventListener("beforeunload", closing);
    };
  }, [id]);
  useLayoutEffect(() => {
    const pane = props?.panes.find((pane) => pane.id === props.activePaneId);
    const tab = pane?.tabs.find((tab) => tab.tabId === pane.activeTabId);
    document.title = tab ? t("app.editorWindowTitle", { title: workbenchTabTitle(tab, t) }) : t("app.title");
    // Hidden WKWebViews may not run animation frames. DOM layout commit is the
    // acknowledgement that this exact retained view arrived in the window the
    // owner already revealed for it (ADR-0125).
    if (props) {
      const host = parentEditorWindowHost();
      try {
        const token = projection.current?.committed(props);
        if (token) host?.didCommitProjection?.(id,window,props,token);
      } catch { /* diagnostics cannot suppress the Tab's business acknowledgement */ }
      host?.didRender(id, window, props);
    }
  }, [id, props, t]);
  return <div className="app-root editor-window-root">
    {props ? <PerformanceProfiler region="EditorProjection"><InspectorWorkbench {...props} auxiliaryWindow /></PerformanceProfiler>
      : failed || explaining ? <div className="empty-table" role="status">{t(failed ? "workspace.editorWindowUnavailable" : "workspace.editorWindowLoading")}</div>
      : null}
  </div>;
}
