import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { flushSync } from "react-dom";
import type { WorkbenchProps } from "../../types";
import { nativeWindowLabel } from "../../api";
import { parentEditorWindowHost } from "../../editorWindows";
import { useI18n } from "../../i18n";
import { InspectorWorkbench } from "./InspectorWorkbench";
import { workbenchTabTitle } from "./workbenchTabPresentation";
import { preloadSqlEditor } from "../sql-editor/LazyCodeMirrorEditor";

export function EditorWindowApp({ id }: { id: string }) {
  const { t } = useI18n();
  const [props, setProps] = useState<WorkbenchProps | null>(null);
  const received = useRef<WorkbenchProps | null>(null);
  const [failed, setFailed] = useState(false);
  useEffect(() => {
    const host = parentEditorWindowHost();
    if (!host) { setFailed(true); return; }
    let disposed = false;
    let disconnect: (() => void) | undefined;
    const label = nativeWindowLabel();
    const closing = () => host.returnToMain(id, window);
    window.addEventListener("beforeunload", closing);
    // Preparation includes the child's editor module, not a second SQL
    // document or query. A later Query route must not lazy-load after drop.
    const ready = label ? preloadSqlEditor() : Promise.resolve();
    void ready.then(() => {
      if (disposed) return;
      disconnect = host.connect(id, window, (snapshot) => {
        const nextIds = new Set(snapshot?.panes.flatMap((pane) => pane.tabs.map((tab) => tab.tabId)) ?? []);
        const withdrawn = received.current?.panes.some((pane) => pane.tabs.some((tab) => !nextIds.has(tab.tabId)));
        received.current = snapshot;
        // Withdraw a moved Tab even when other Tabs remain in this source
        // window. The target must never appear before the old UI releases it.
        if (snapshot === null || withdrawn) flushSync(() => setProps(snapshot));
        else setProps(snapshot);
      }, { nativeLabel: label });
    }).catch(() => { if (!disposed) setFailed(true); });
    return () => {
      disposed = true;
      disconnect?.();
      window.removeEventListener("beforeunload", closing);
    };
  }, [id]);
  useLayoutEffect(() => {
    const pane = props?.panes.find((pane) => pane.id === props.activePaneId);
    const tab = pane?.tabs.find((tab) => tab.tabId === pane.activeTabId);
    document.title = tab ? t("app.editorWindowTitle", { title: workbenchTabTitle(tab, t) }) : t("app.title");
    // Hidden WKWebViews may not run animation frames. DOM layout commit is
    // the acknowledgement that the host can show this exact retained view.
    if (props) parentEditorWindowHost()?.didRender(id, window, props);
  }, [id, props, t]);
  return <div className="prototype-root editor-window-root">
    {props ? <InspectorWorkbench {...props} auxiliaryWindow />
      : <div className="empty-table" role="status">{t(failed ? "workspace.editorWindowUnavailable" : "workspace.editorWindowLoading")}</div>}
  </div>;
}
