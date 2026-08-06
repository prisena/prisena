import type { ButtonHTMLAttributes, ReactNode } from "react";
import { cx } from "../../shared/classNames";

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
      <i aria-hidden="true">›</i>
    </button>
  );
}
