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

const DEFAULT_METADATA_WIDTH = 280;
export type FileDataToolViewId = "preview" | "physicalEntries";

function metadataControlId(
  control: "columns" | "hide" | "restore",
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
  readonly physicalRowsNoticeDismissed: boolean;
  readonly logicalRowsNoticeDismissed: boolean;
}

export type FileDataToolPresentationTransition =
  | { readonly type: "metadata.visibility.set"; readonly visible: boolean }
  | { readonly type: "metadata-columns.visibility.set"; readonly visible: boolean }
  | { readonly type: "metadata.width.set"; readonly width: number }
  | {
      readonly type: "physical-rows-notice.dismissed.set";
      readonly dismissed: boolean;
    }
  | {
      readonly type: "logical-rows-notice.dismissed.set";
      readonly dismissed: boolean;
    };

interface FileDataToolPresentation extends FileDataToolPresentationState {
  readonly setMetadataVisible: (visible: boolean) => void;
  readonly setMetadataColumnsVisible: (visible: boolean) => void;
  readonly resizeMetadata: (width: number) => void;
  readonly setPhysicalRowsNoticeDismissed: (dismissed: boolean) => void;
  readonly setLogicalRowsNoticeDismissed: (dismissed: boolean) => void;
}

const FileDataToolPresentationContext = createContext<
  FileDataToolPresentation | null
>(null);

/**
 * Pure transition for the ephemeral Preview/Physical render preferences: the
 * metadata rail's geometry, and whether the Physical File Rows explainer has
 * been read. Visibility changes deliberately retain the requested width.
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
  if (transition.type === "physical-rows-notice.dismissed.set") {
    return { ...state, physicalRowsNoticeDismissed: transition.dismissed };
  }
  if (transition.type === "logical-rows-notice.dismissed.set") {
    return { ...state, logicalRowsNoticeDismissed: transition.dismissed };
  }
  return { ...state, metadataWidth: transition.width };
}

/**
 * Owns the application-session render preferences shared by the File-owned
 * Preview and Physical entries Tool Views: the metadata rail's geometry, and
 * whether the physical and logical row explainers have been read. It never owns evidence,
 * route identity, Tool placement, Introspect lifecycle, or persistence.
 */
export function FileDataToolPresentationProvider({
  children,
}: {
  children: ReactNode;
}) {
  const [state, dispatch] = useReducer(transitionFileDataToolPresentation, {
    metadataVisible: true,
    metadataColumnsVisible: true,
    metadataWidth: DEFAULT_METADATA_WIDTH,
    physicalRowsNoticeDismissed: false,
    logicalRowsNoticeDismissed: false,
  });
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
    setPhysicalRowsNoticeDismissed: (dismissed) => dispatch({
      type: "physical-rows-notice.dismissed.set",
      dismissed,
    }),
    setLogicalRowsNoticeDismissed: (dismissed) => dispatch({
      type: "logical-rows-notice.dismissed.set",
      dismissed,
    }),
  }), [state]);

  return (
    <FileDataToolPresentationContext.Provider value={value}>
      {children}
    </FileDataToolPresentationContext.Provider>
  );
}

/** Controlled frame shared by the File-owned Preview and Physical entries. */
export function FileDataToolFrame({
  view,
  rail,
  children,
}: {
  view: FileDataToolViewId;
  rail: ReactNode;
  children: ReactNode;
}) {
  const { t } = useI18n();
  const presentation = useFileDataToolPresentation();
  const hidePanelLabel = t("dataTool.hideMetadata");
  const columnsLabel = t("dataTool.metadataColumns");
  const columnsTitle = t(presentation.metadataColumnsVisible
    ? "dataTool.hideMetadataColumns"
    : "dataTool.showMetadataColumns");
  return (
    <DataToolFrame
      rail={(
        <div className="file-data-tool-metadata-rail">
          <div className="file-data-tool-metadata-rail__toolbar">
            <strong>
              <WorkbenchIcon name="secondarySidebar" />
              <span>{t("dataTool.metadata")}</span>
            </strong>
            <button
              id={metadataControlId("hide", view)}
              type="button"
              className="file-data-tool-metadata-toggle is-rail"
              aria-label={hidePanelLabel}
              title={hidePanelLabel}
              onClick={() => {
                presentation.setMetadataVisible(false);
                scheduleFileDataToolFocus(metadataControlId("restore", view));
              }}
            >
              <WorkbenchIcon name="secondarySidebar" />
            </button>
            <button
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
              <span className="file-data-tool-metadata-columns-toggle__state" aria-hidden="true">
                {presentation.metadataColumnsVisible && <WorkbenchIcon name="check" />}
              </span>
            </button>
          </div>
          <div className="file-data-tool-metadata-rail__body">{rail}</div>
        </div>
      )}
      railVisible={presentation.metadataVisible}
      requestedRailWidth={presentation.metadataWidth}
      onRailWidthChange={presentation.resizeMetadata}
      resizeLabel={t("dataTool.resizeContext")}
    >
      {children}
    </DataToolFrame>
  );
}

/** Restore only while hidden, without reserving space when expanded. */
export function FileDataToolMetadataToggle({
  view,
  placement = "header",
  active = true,
}: {
  view: FileDataToolViewId;
  placement?: "tab" | "header";
  active?: boolean;
}) {
  const { t } = useI18n();
  const presentation = useFileDataToolPresentation();
  if (presentation.metadataVisible) return null;
  const label = t("dataTool.showMetadata");
  return (
    <button
      id={metadataControlId("restore", view)}
      type="button"
      className={`file-data-tool-metadata-toggle is-${placement === "tab" ? "tab" : "restore"}`}
      tabIndex={active ? 0 : -1}
      aria-label={label}
      title={label}
      onClick={() => {
        presentation.setMetadataVisible(true);
        scheduleFileDataToolFocus(metadataControlId("columns", view));
      }}
    >
      <WorkbenchIcon name="secondarySidebar" />
      {placement === "header" && <span>{label}</span>}
    </button>
  );
}

export function useFileDataToolPresentation(): FileDataToolPresentation {
  const value = useContext(FileDataToolPresentationContext);
  if (!value) {
    throw new Error("File data Tool presentation is unavailable");
  }
  return value;
}
