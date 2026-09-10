import { useEffect, useState } from "react";
import type { WorkbenchProps } from "../../types";
import { parentEditorWindowHost } from "../../editorWindows";
import { useI18n } from "../../i18n";
import { InspectorWorkbench } from "./InspectorWorkbench";
import { workbenchTabTitle } from "./workbenchTabPresentation";

export function EditorWindowApp({ id }: { id: string }) {
  const { t } = useI18n();
  const [props, setProps] = useState<WorkbenchProps | null>(null);
  const [failed, setFailed] = useState(false);
  useEffect(() => {
    const host = parentEditorWindowHost();
    if (!host) { setFailed(true); return; }
    try {
      const disconnect = host.connect(id, window, setProps);
      const closing = () => host.returnToMain(id, window);
      window.addEventListener("beforeunload", closing);
      return () => { disconnect(); window.removeEventListener("beforeunload", closing); };
    } catch { setFailed(true); }
  }, [id]);
  useEffect(() => {
    const pane = props?.panes.find((pane) => pane.id === props.activePaneId);
    const tab = pane?.tabs.find((tab) => tab.tabId === pane.activeTabId);
    document.title = tab ? t("app.editorWindowTitle", { title: workbenchTabTitle(tab, t) }) : t("app.title");
  }, [props, t]);
  return <div className="prototype-root editor-window-root">
    {props ? <InspectorWorkbench {...props} auxiliaryWindow />
      : <div className="empty-table" role="status">{t(failed ? "workspace.editorWindowUnavailable" : "workspace.editorWindowLoading")}</div>}
  </div>;
}
