import { useMemo } from "react";
import { useI18n } from "../../i18n";
import {
  documentFunctionIsRequestable,
  documentOperationClass,
  useFormatCapabilities,
  type FormatCapabilities,
  type FormatFrontendModule,
} from "../../formats/frontend";
import {
  documentPageIdOfRoute,
  landingPageId,
  resolveDocumentPage,
} from "../../formats/frontend/documentModel";
import type {
  DocumentOperationRef,
  DocumentReadRefusal,
  FileRoute,
  InspectionSessionBinding,
} from "../../types";
import { documentBytesPlaces } from "../../workbench/documentBytesPlace";
import { isRemoteLiveSource } from "../../workbench/sourceAccessPresentation";
import { documentBytesSelectionPort } from "../../workbench/documentBytesSelection";
import { documentPagePointer } from "../../workbench/documentPointer";
import { workbenchPresentationMemory } from "../../workbenchState";
import type { DocumentBlockRenderer } from "./documentBlockRenderer";
import { DocumentBytesPage } from "./DocumentBytesPage";
import { DocumentRenderer, type DocumentPageActions } from "./DocumentRenderer";

const NO_RENDERERS: Readonly<Record<string, DocumentBlockRenderer>> = Object.freeze({});

/** Whether a File Tab's Session can still read: live, not closing, and a File Tab. */
export function documentSessionCanRead(session: InspectionSessionBinding): boolean {
  return session.tab.kind === "file" && session.tab.presentation.state === "live" && !session.tab.closing;
}

/**
 * The Session producer's capabilities and frontend module: a Session always
 * reads through the plugin that opened it, never the new-request default.
 * The module is null when this build presents no producer for the target.
 */
export function useDocumentProducer(session: InspectionSessionBinding): {
  readonly capabilities: FormatCapabilities;
  readonly module: FormatFrontendModule | null;
} {
  const current = useFormatCapabilities();
  const overview = session.document.overview;
  const producer = session.producer ?? overview.worker ?? null;
  const capabilities = producer ? current.forProvider(producer) : current;
  let module: FormatFrontendModule | null;
  try {
    module = capabilities.frontendModule(overview.targetKind);
  } catch {
    module = null;
  }
  return { capabilities, module };
}

/**
 * Whether the Session may ask its producer for one operation its document
 * names: the Session can read, and the producer declares the Function and can
 * take a request now. Native admission still decides every call.
 */
export function documentOperationReadable(
  session: InspectionSessionBinding,
  capabilities: FormatCapabilities,
  module: FormatFrontendModule | null,
  operation: DocumentOperationRef,
): boolean {
  return documentSessionCanRead(session) && module !== null
    && documentFunctionIsRequestable(capabilities, module, operation.functionId);
}

/**
 * Why one of the Session's operations cannot run now although its producer
 * serves it: the Session's own Query holds its Worker lane, and live reads
 * (anything but a retained projection, by the producer's directory) wait for
 * it, as the Session I/O refuses them. `null` when it may run.
 */
export function documentReadWait(
  session: InspectionSessionBinding,
  capabilities: FormatCapabilities,
  operation: DocumentOperationRef,
): DocumentReadRefusal | null {
  return liveReadWait(session.ui.busy === "query", capabilities, operation);
}

function liveReadWait(
  queryRunning: boolean,
  capabilities: FormatCapabilities,
  operation: DocumentOperationRef,
): DocumentReadRefusal | null {
  return queryRunning && documentOperationClass(capabilities, operation.functionId) !== "retainedProjection"
    ? "queryRunning" : null;
}

/**
 * Whether the Workbench runs one of the Session's reads without the reader
 * asking, as the Session I/O decides it: a retained projection on any source,
 * a live read on a local one. Navigation on a remote source performs no
 * network I/O, so its live reads wait for the reader's Read (ADR-0160,
 * ADR-0179).
 */
export function documentReadRunsUnasked(
  session: InspectionSessionBinding,
  capabilities: FormatCapabilities,
  operation: DocumentOperationRef,
): boolean {
  return documentOperationClass(capabilities, operation.functionId) === "retainedProjection"
    || !isRemoteLiveSource(session.document.overview.sourceAccess);
}

/**
 * One File Route of a Session: the page of its Inspection Document the route
 * addresses, drawn by the one Document renderer. A page whose projection has
 * not been read says whether reading it costs a source read; a read the
 * producer cannot serve now says so instead of offering it; a live read waits
 * while the Session's Query runs, and says so; a lost Session keeps its last
 * delivered pages and offers no read.
 */
export function DocumentFileView({ session, route }: {
  session: InspectionSessionBinding;
  route: FileRoute;
}) {
  const { t } = useI18n();
  const view = session.document;
  const overview = view.overview;
  const pageId = documentPageIdOfRoute(route, overview, view.descriptors);
  const resolved = pageId === null ? null : resolveDocumentPage(view, pageId);
  const { capabilities, module } = useDocumentProducer(session);
  const readable = documentSessionCanRead(session);
  const load = resolved?.load ?? null;
  const detail = resolved?.page?.detail ?? null;
  const readCost = load === null ? null : documentOperationClass(capabilities, load.functionId);
  const { actions: sessionActions } = session;
  const queryRunning = session.ui.busy === "query";
  // Where the reader points is shared with the Outline whether or not the
  // Session can still read: it is presentation, never a read. So are where
  // the reader was on the page's Bytes page and the bytes selected there,
  // which the Selected bytes Tool states (ADR-0178).
  const pointer = documentPagePointer(session.tab.tabId);
  const memory = workbenchPresentationMemory;
  const { tabId, sessionId } = session.tab;
  const bytesPlace = useMemo(
    () => pageId === null ? undefined : documentBytesPlaces(tabId, sessionId, pageId),
    [pageId, sessionId, tabId],
  );
  const bytesSelection = useMemo(
    () => pageId === null ? undefined : documentBytesSelectionPort(tabId, sessionId, pageId),
    [pageId, sessionId, tabId],
  );
  const presentation = useMemo(() => ({
    ...(bytesPlace === undefined ? {} : { bytesPlace }),
    ...(bytesSelection === undefined ? {} : { bytesSelection }),
  }), [bytesPlace, bytesSelection]);
  const actions = useMemo((): DocumentPageActions => {
    if (!readable || pageId === null) return { pointer, memory, ...presentation };
    const canRead = (operation: DocumentOperationRef) => module !== null
      && documentFunctionIsRequestable(capabilities, module, operation.functionId);
    const waitFor = (operation: DocumentOperationRef) => liveReadWait(queryRunning, capabilities, operation);
    return {
      ...(load !== null && canRead(load) ? { readPage: () => void sessionActions.loadDocumentPage(pageId) } : {}),
      ...(detail !== null && canRead(detail) ? { readDetail: () => void sessionActions.readPageDetail(pageId) } : {}),
      canRead,
      waitFor,
      pageTable: (blockIndex, direction) => void sessionActions.loadDocumentPage(pageId, { blockIndex, direction }),
      loadRows: (blockIndex, offset) => void sessionActions.loadDocumentRows(pageId, blockIndex, offset),
      readPreview: (blockIndex) => void sessionActions.readPreview(pageId, { kind: "block", blockIndex }, 0),
      openLink: (target, label) => sessionActions.openDocumentLink(pageId, target, label),
      project: (operation) => sessionActions.projectDocument(operation),
      rows: (operation, offset, limit) => sessionActions.readDocumentRows(operation, offset, limit),
      bytes: (view, window) => sessionActions.readDocumentBytes(view, window),
      pointer,
      memory,
      ...presentation,
    };
  }, [capabilities, detail, load, memory, module, pageId, pointer, presentation, queryRunning, readable, sessionActions]);
  if (!resolved || pageId === null) {
    return (
      <div className="empty-table document-state" role="status">
        <p>{t("document.pageUnknown")}</p>
      </div>
    );
  }
  // The page's Bytes page is the same page, its bytes block browsed whole.
  if (route.view === "bytes") {
    return (
      <DocumentBytesPage view={view} page={resolved} landing={pageId === landingPageId(overview)}
        actions={actions} readCost={readCost} />
    );
  }
  return (
    <DocumentRenderer
      view={view}
      page={resolved}
      landing={pageId === landingPageId(overview)}
      actions={actions}
      renderers={module?.blockRenderers ?? NO_RENDERERS}
      sessionKey={session.tab.sessionId}
      readCost={readCost}
    />
  );
}
