import { useI18n } from "../../i18n";
import { Spinner } from "./Spinner";
import { WorkbenchIcon } from "./WorkbenchIcon";

interface DataActionButtonBaseProps {
  readonly busy: boolean;
  readonly disabled?: boolean;
  readonly unavailableReason?: string;
  readonly onInvoke: () => void;
}

export type DataActionButtonProps =
  | (DataActionButtonBaseProps & {
      readonly kind: "preview";
      readonly title?: never;
    })
  | (DataActionButtonBaseProps & {
      readonly kind: "introspect";
      readonly title?: never;
    })
  | (DataActionButtonBaseProps & {
      readonly kind: "run";
      readonly title?: string;
    });

/**
 * One control grammar with explicit domain variants.
 *
 * The variant owns its copy, icon, and accessibility relationship so a caller
 * cannot accidentally present a bounded File Preview as a SQL Query (or a Run
 * as a Preview). Preview remains File-Tab-owned; Introspect expands the
 * current physical Page and reveals its peer Physical entries Tool; Run
 * remains an immutable Execution Run action. This module shares presentation,
 * not lifecycle.
 */
export function DataActionButton(props: DataActionButtonProps) {
  const { t } = useI18n();
  const presentation = props.kind === "preview"
    ? {
        label: t("preview.action"),
        busyLabel: t("preview.actionBusy"),
        icon: "preview" as const,
        controls: "workbench-tool-view-preview",
      }
    : props.kind === "introspect"
      ? {
          label: t("introspect.action"),
          busyLabel: t("introspect.actionBusy"),
          icon: "introspect" as const,
          controls: undefined,
        }
      : {
          label: t("query.runObserve"),
          busyLabel: t("query.running"),
          icon: "run" as const,
          controls: undefined,
        };

  const label = props.busy ? presentation.busyLabel : presentation.label;

  return (
    <button
      type="button"
      className={`data-action-button is-${props.kind}`}
      data-data-action={props.kind}
      aria-busy={props.busy}
      aria-controls={presentation.controls}
      disabled={props.busy || props.disabled}
      // The label doubles as the tooltip, because the label is the first thing
      // a narrow pane takes away: collapsed to its icon in the identity bar,
      // this control has nothing left on screen to say what it does. It tracks
      // the busy state rather than the idle name so the tooltip never
      // contradicts the button under it. A Run that cannot run overrides both
      // with the reason, which is the more useful answer either way.
      title={props.unavailableReason ?? props.title ?? label}
      aria-description={props.disabled ? props.unavailableReason : undefined}
      onClick={() => { if (!props.busy && !props.disabled) props.onInvoke(); }}
    >
      {props.busy
        ? <Spinner />
        : <WorkbenchIcon name={presentation.icon} />}
      <span>{label}</span>
    </button>
  );
}
