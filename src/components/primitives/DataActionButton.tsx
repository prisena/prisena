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
      readonly kind: "run";
      readonly title?: string;
    });

/**
 * One control grammar with two explicit domain variants.
 *
 * The variant owns its copy, icon, and accessibility relationship so a caller
 * cannot accidentally present a bounded File Preview as a SQL Query (or a Run
 * as a Preview). Preview remains File-Tab-owned; Run remains an immutable
 * Execution Run action. This module shares presentation, not lifecycle.
 */
export function DataActionButton(props: DataActionButtonProps) {
  const { t } = useI18n();
  const preview = props.kind === "preview";
  const label = t(preview ? "preview.action" : "query.runObserve");
  const busyLabel = t(preview ? "preview.actionBusy" : "query.running");

  return (
    <button
      type="button"
      className={`data-action-button is-${props.kind}`}
      data-data-action={props.kind}
      aria-busy={props.busy}
      aria-controls={preview ? "workbench-tool-view-preview" : undefined}
      disabled={props.busy || props.disabled}
      title={props.title}
      onClick={props.onInvoke}
    >
      {props.busy
        ? <Spinner />
        : <WorkbenchIcon name={preview ? "preview" : "run"} />}
      <span>{props.busy ? busyLabel : label}</span>
    </button>
  );
}
