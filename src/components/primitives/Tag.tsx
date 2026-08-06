import type { ReactNode } from "react";

export type TagTone = "neutral" | "positive" | "accent" | "warning";

export function Tag({
  children,
  tone = "neutral",
}: {
  children: ReactNode;
  tone?: TagTone;
}) {
  return <span className={`tag tag--${tone}`}>{children}</span>;
}
