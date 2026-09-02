import type { ButtonHTMLAttributes, ReactNode } from "react";
import { cx } from "../../shared/classNames";
import { WorkbenchIcon } from "./WorkbenchIcon";

export function DrillLink({
  children,
  className,
  ...buttonProps
}: Omit<ButtonHTMLAttributes<HTMLButtonElement>, "type"> & {
  children: ReactNode;
}) {
  return (
    <button
      {...buttonProps}
      type="button"
      className={cx("table-drill-link", className)}
    >
      {children}
      <WorkbenchIcon name="chevron" />
    </button>
  );
}
