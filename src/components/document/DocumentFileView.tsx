import { useI18n } from "../../i18n";
import type { FormatFilePresentationInput } from "../../formats/frontend/types";
import { documentPageIdOfRoute, resolvedDocumentPage } from "../../formats/frontend/documentModel";
import { DocumentRenderer, type DocumentPageActions } from "./DocumentRenderer";

/**
 * One File Route of a document Session: the page it addresses, drawn by the
 * one Document renderer from the producer's own slots. A lost Session keeps
 * its last delivered pages and offers no read.
 */
export function DocumentFileView({ session, route }: FormatFilePresentationInput) {
  const { t } = useI18n();
  const view = session.data.document;
  if (!view) {
    return (
      <div className="empty-table document-state is-failed" role="alert">
        <p>{t("document.unavailable")}</p>
      </div>
    );
  }
  const pageId = documentPageIdOfRoute(route, view.overview);
  const resolved = pageId === null ? null : resolvedDocumentPage(view, pageId);
  if (!resolved) {
    return (
      <div className="empty-table document-state" role="status">
        <p>{t("document.pageUnknown")}</p>
      </div>
    );
  }
  const live = session.tab.presentation.state === "live" && session.tab.kind === "file";
  const { loadDocumentPage, loadDocumentRows } = session.actions;
  const actions: DocumentPageActions = live
    ? {
        ...(loadDocumentPage ? { loadPage: (blockIndex?: number) => void loadDocumentPage(resolved.declared.id, blockIndex) } : {}),
        ...(loadDocumentRows
          ? { loadRows: (blockIndex: number, offset: number) => void loadDocumentRows(resolved.declared.id, blockIndex, offset) }
          : {}),
      }
    : {};
  return (
    <DocumentRenderer
      view={view}
      declared={resolved.declared}
      page={resolved.page}
      state={resolved.state}
      landing={resolved.declared.id === view.overview.document.pages[0]?.id}
      actions={actions}
    />
  );
}
