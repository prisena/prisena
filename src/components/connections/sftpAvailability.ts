import { useEffect, useState } from "react";
import { isTauri } from "../../api";
import { nativeStorageBrowserOptInEnabled } from "../../api/nativeInspectorApi";
import { storageBrowserPreviewPort } from "../../workbench/storageBrowserMock";

/**
 * Whether this process can create, edit, check and browse SFTP Connections
 * (WP10b): only the opt-in Storage Browser (`PRISENA_STORAGE_BROWSER=1`,
 * frozen at native startup) admits these protocols. The default Local/S3
 * Browser does not enable them. The Browser Mock shows the
 * forms only in its Storage Browser preview (`?storageBrowser=mock`), as a
 * presentation; it proves no native behavior.
 */
export function useSftpConnectionsAvailable(): boolean {
  const [available, setAvailable] = useState(() => !isTauri() && storageBrowserPreviewPort() !== null);
  useEffect(() => {
    if (!isTauri()) return;
    let live = true;
    void nativeStorageBrowserOptInEnabled()
      .then((enabled) => { if (live) setAvailable(enabled); })
      .catch(() => { if (live) setAvailable(false); });
    return () => { live = false; };
  }, []);
  return available;
}
