import { Spinner } from "../primitives/Spinner";

export function WorkbenchLoadingState({
  title,
  message,
  className,
}: {
  title: string;
  message: string;
  className?: string;
}) {
  return (
    <div
      className={["workbench-loading-state", className].filter(Boolean).join(" ")}
      role="status"
      aria-live="polite"
      aria-busy="true"
    >
      <div className="workbench-loading-state__card">
        <div className="workbench-loading-state__heading">
          <span className="workbench-loading-state__spinner"><Spinner /></span>
          <div>
            <strong>{title}</strong>
            <p>{message}</p>
          </div>
        </div>
        <div className="workbench-loading-state__skeleton" aria-hidden="true">
          <span />
          <span />
          <span />
        </div>
      </div>
    </div>
  );
}
