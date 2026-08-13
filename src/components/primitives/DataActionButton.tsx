import { useI18n } from "../../i18n";
import { Spinner } from "./Spinner";
import { WorkbenchIcon } from "./WorkbenchIcon";

interface DataActionButtonBaseProps {
  readonly busy: boolean;
  readonly disabled?: boolean;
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

  return (
    <button
      type="button"
      className={`data-action-button is-${props.kind}`}
      data-data-action={props.kind}
      aria-busy={props.busy}
      aria-controls={presentation.controls}
      disabled={props.busy || props.disabled}
      title={props.title}
      onClick={props.onInvoke}
    >
      {props.busy
        ? <Spinner />
        : <WorkbenchIcon name={presentation.icon} />}
      <span>{props.busy ? presentation.busyLabel : presentation.label}</span>
    </button>
  );
}
