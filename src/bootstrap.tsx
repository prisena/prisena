import { StrictMode, type ReactNode } from "react";
import { createRoot } from "react-dom/client";
import { App } from "./App";
import { EditorWindowApp } from "./components/workbench/EditorWindowApp";
import { editorWindowId } from "./editorWindows";
import {
  FormatFrontendProvider,
  FormatPluginStartupFailure,
  loadFormatPluginStartup,
  type FormatPluginStartup,
} from "./formats/frontend";
import { I18nProvider } from "./i18n";
import { ThemeProvider } from "./theme";

export interface PrisenaBootstrapDependencies {
  readonly loadStartup?: () => Promise<FormatPluginStartup>;
  readonly mount?: (content: ReactNode) => void;
  readonly currentEditorWindowId?: () => string | null;
}

/**
 * Hold the first React mount until this renderer realm has decoded the one
 * process startup result. Detached Editor realms call the same function and
 * construct their own immutable frontend registry from that result.
 */
export async function bootstrapPrisena(
  dependencies: PrisenaBootstrapDependencies = {},
): Promise<void> {
  const startup = await (dependencies.loadStartup ?? loadFormatPluginStartup)();
  const currentEditorWindowId = dependencies.currentEditorWindowId
    ?? editorWindowId;
  const content = startup.status === "ready"
    ? (
        <I18nProvider locale="en">
          <FormatFrontendProvider admitted={startup.admittedFormatFunctions}>
            <ThemeProvider>
              <ReadyApplication currentEditorWindowId={currentEditorWindowId} />
            </ThemeProvider>
          </FormatFrontendProvider>
        </I18nProvider>
      )
    : (
        <I18nProvider locale="en">
          <FormatPluginStartupFailure startup={startup} />
        </I18nProvider>
      );
  (dependencies.mount ?? mountRoot)(<StrictMode>{content}</StrictMode>);
}

function ReadyApplication({
  currentEditorWindowId,
}: {
  currentEditorWindowId(): string | null;
}) {
  const editorId = currentEditorWindowId();
  return editorId ? <EditorWindowApp id={editorId} /> : <App />;
}

function mountRoot(content: ReactNode): void {
  const root = document.getElementById("root");
  if (root === null) throw new Error("Prisena root element is missing");
  createRoot(root).render(content);
}
