import {
  createContext,
  useContext,
  useMemo,
  useReducer,
  type ReactNode,
} from "react";
import { useI18n } from "../../i18n";
import { WorkbenchIcon } from "../primitives/WorkbenchIcon";
import { DataToolFrame } from "./DataToolFrame";
import { ToolPage } from "./ToolPage";

const DEFAULT_METADATA_WIDTH = 280;
export type FileDataToolViewId = "preview" | "physicalEntries";

function metadataControlId(
  control: "columns" | "toggle",
  view: FileDataToolViewId,
) {
  return `file-data-tool-metadata-${control}-${view}`;
}

export function scheduleFileDataToolFocus(
  elementId: string,
  schedule: (callback: () => void) => void = (callback) => {
    window.requestAnimationFrame(callback);
  },
  find: (id: string) => { focus(): void } | null = (id) => (
    document.getElementById(id)
  ),
) {
  schedule(() => find(elementId)?.focus());
}

export interface FileDataToolPresentationState {
  readonly metadataVisible: boolean;
  readonly metadataColumnsVisible: boolean;
  readonly metadataWidth: number;
}

const INITIAL_PRESENTATION: FileDataToolPresentationState = {
  metadataVisible: true,
  metadataColumnsVisible: true,
  metadataWidth: DEFAULT_METADATA_WIDTH,
};

export type FileDataToolPresentationTransition =
  | { readonly type: "metadata.visibility.set"; readonly visible: boolean }
  | { readonly type: "metadata-columns.visibility.set"; readonly visible: boolean }
  | { readonly type: "metadata.width.set"; readonly width: number };

interface FileDataToolPresentation extends FileDataToolPresentationState {
  readonly setMetadataVisible: (visible: boolean) => void;
  readonly setMetadataColumnsVisible: (visible: boolean) => void;
  readonly resizeMetadata: (width: number) => void;
}

const FileDataToolPresentationContext = createContext<
  FileDataToolPresentation | null
>(null);

/**
 * Pure transition for the ephemeral Preview/Physical render preferences: the
 * metadata rail's geometry. Visibility changes deliberately retain the
 * requested width.
 */
export function transitionFileDataToolPresentation(
  state: FileDataToolPresentationState,
  transition: FileDataToolPresentationTransition,
): FileDataToolPresentationState {
  if (transition.type === "metadata.visibility.set") {
    return { ...state, metadataVisible: transition.visible };
  }
  if (transition.type === "metadata-columns.visibility.set") {
    return { ...state, metadataColumnsVisible: transition.visible };
  }
  return { ...state, metadataWidth: transition.width };
}

/**
 * Owns the application-session render preferences shared by the File-owned
 * Preview and Physical entries Tool Views: the metadata rail's geometry. It
 * never owns evidence, route identity, Tool placement, a read's lifecycle,
 * or persistence.
 */
export function FileDataToolPresentationProvider({
  children,
  initial = INITIAL_PRESENTATION,
}: {
  children: ReactNode;
  /** The preferences a new application session starts from. */
  initial?: FileDataToolPresentationState;
}) {
  const [state, dispatch] = useReducer(transitionFileDataToolPresentation, initial);
  const value = useMemo<FileDataToolPresentation>(() => ({
    ...state,
    setMetadataVisible: (visible) => dispatch({
      type: "metadata.visibility.set",
      visible,
    }),
    setMetadataColumnsVisible: (visible) => dispatch({
      type: "metadata-columns.visibility.set",
      visible,
    }),
    resizeMetadata: (width) => dispatch({
      type: "metadata.width.set",
      width,
    }),
  }), [state]);

  return (
    <FileDataToolPresentationContext.Provider value={value}>
      {children}
    </FileDataToolPresentationContext.Provider>
  );
}

/**
 * Controlled frame shared by the File-owned Preview and Physical entries.
 *
 * The metadata choices are one segmented group (`.segmented-control`), the
 * middle page's own vocabulary for what can be chosen and what is chosen.
 * Each toggle keeps one name and states its choice with `aria-pressed`; only
 * its tooltip names the action a click would take. It keeps its id across
 * the move between the rail and the compact strip, so focus follows it.
 */
export function FileDataToolFrame({
  view,
  kind,
  title,
  dismiss,
  rail,
  children,
}: {
  view: FileDataToolViewId;
  kind: string;
  title: string;
  dismiss?: ReactNode;
  rail: ReactNode;
  children: ReactNode;
}) {
  const { t } = useI18n();
  const presentation = useFileDataToolPresentation();
  const metadataLabel = t("dataTool.metadata");
  const metadataTitle = t(presentation.metadataVisible ? "dataTool.hideMetadata" : "dataTool.showMetadata");
  const columnsLabel = t("dataTool.metadataColumns");
  const columnsTitle = t(presentation.metadataColumnsVisible
    ? "dataTool.hideMetadataColumns"
    : "dataTool.showMetadataColumns");
  return (
    <ToolPage
      icon={view === "preview" ? "preview" : "introspect"}
      tone={view === "preview" ? "data" : "page"}
      kind={kind}
      title={title}
      dismiss={dismiss}
      actions={(
        <div className="segmented-control" {...(view === "preview"
          ? { role: "group", "aria-label": t("dataTool.metadataDisplay") }
          : {})}>
          <button
            id={metadataControlId("toggle", view)}
            type="button"
            className="file-data-tool-metadata-toggle"
            aria-label={metadataLabel}
            aria-pressed={presentation.metadataVisible}
            title={metadataTitle}
            onClick={() => {
              presentation.setMetadataVisible(!presentation.metadataVisible);
              scheduleFileDataToolFocus(metadataControlId("toggle", view));
            }}
          >
            <WorkbenchIcon name="secondarySidebar" />
            <span>{metadataLabel}</span>
          </button>
          {view === "preview" && <button
            id={metadataControlId("columns", view)}
            type="button"
            className="file-data-tool-metadata-columns-toggle"
            aria-pressed={presentation.metadataColumnsVisible}
            aria-label={columnsLabel}
            title={columnsTitle}
            onClick={() => presentation.setMetadataColumnsVisible(
              !presentation.metadataColumnsVisible,
            )}
          >
            <WorkbenchIcon name="columnChunk" />
            <span>{columnsLabel}</span>
          </button>}
        </div>
      )}
    >
      {(header) => (
        <DataToolFrame
          railHeader={header}
          rail={rail}
          railVisible={presentation.metadataVisible}
          requestedRailWidth={presentation.metadataWidth}
          onRailWidthChange={presentation.resizeMetadata}
          resizeLabel={t("dataTool.resizeContext")}
        >
          {children}
        </DataToolFrame>
      )}
    </ToolPage>
  );
}

export function useFileDataToolPresentation(): FileDataToolPresentation {
  const value = useContext(FileDataToolPresentationContext);
  if (!value) {
    throw new Error("File data Tool presentation is unavailable");
  }
  return value;
}
