import { measureUiAction } from "../../performance/uiActionPerformance";
import { useI18n } from "../../i18n";
import { titleWithShortcut, type ControlShortcut } from "./controlShortcut";
import { Spinner } from "./Spinner";
import { WorkbenchIcon } from "./WorkbenchIcon";

export interface DataActionButtonProps {
  /** The operation the control starts: an immutable Execution Run. */
  readonly kind: "run";
  readonly busy: boolean;
  readonly disabled?: boolean;
  readonly unavailableReason?: string;
  readonly title?: string;
  /** The key that starts the same operation, named by its tooltip while it would. */
  readonly shortcut?: ControlShortcut;
  readonly onInvoke: () => void;
}

/**
 * The control that starts an operation reading a source. It owns its copy,
 * icon and busy state so a caller cannot present a Run as anything else; the
 * Document renderer's own reads (Read rows, Read into Preview, a page's
 * Read and Read detail) are document actions, not this control. This module shares
 * presentation, not lifecycle.
 */
export function DataActionButton(props: DataActionButtonProps) {
  const { t } = useI18n();
  const label = props.busy ? t("query.running") : t("query.runObserve");
  const actionable = !props.busy && !props.disabled;

  return (
    <button
      type="button"
      className={`data-action-button is-${props.kind}`}
      data-data-action={props.kind}
      aria-busy={props.busy}
      aria-keyshortcuts={props.shortcut?.ariaKeyShortcuts}
      disabled={props.busy || props.disabled}
      // The label doubles as the tooltip, because the label is the first thing
      // a narrow pane takes away. It tracks the busy state rather than the idle
      // name so the tooltip never contradicts the button under it, and names
      // the key only while the key would start the operation. A Run that
      // cannot run overrides both with the reason, which is the more useful
      // answer either way.
      title={props.unavailableReason ?? props.title
        ?? (props.shortcut && actionable ? titleWithShortcut(label, props.shortcut, t) : label)}
      aria-description={props.disabled ? props.unavailableReason : undefined}
      onClick={(event) => { if (actionable) measureUiAction("execute", event.nativeEvent, () => props.onInvoke()); }}
    >
      {props.busy ? <Spinner /> : <WorkbenchIcon name="run" />}
      <span>{label}</span>
    </button>
  );
}
