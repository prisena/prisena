import type { ReactNode } from "react";
import { cx } from "../../shared/classNames";
import { WorkbenchIcon, type WorkbenchIconName } from "../primitives/WorkbenchIcon";

/** The tone of the Tool's emblem: the kind of evidence the Tool presents. */
export type ToolPageTone = "data" | "page";

/**
 * The subject and controls inside a Tool's Tab page. Callers retain all
 * evidence, actions and lifecycle ownership; this shell only composes them.
 *
 * The subject speaks the Document's identity grammar (`AccountSubjectBar`):
 * an emblem tinted in the Tool's tone, the Tool's kind as an eyebrow, and the
 * subject's name as the heading. The name never depends on how the Tool was
 * opened, so the same window is always called the same thing.
 */
export function ToolPage({
  kind,
  title,
  titleHint,
  source,
  icon,
  tone = "data",
  actions,
  dismiss,
  children,
}: {
  /** What kind of Tool this is. Omitted when the title already says it. */
  kind?: string;
  title: string;
  titleHint?: string;
  /** The source, where nothing else on the page states it. */
  source?: string;
  icon: WorkbenchIconName;
  tone?: ToolPageTone;
  actions?: ReactNode;
  /** A trailing control that closes what the page shows, beside its name. */
  dismiss?: ReactNode;
  children: ReactNode | ((header: ReactNode) => ReactNode);
}) {
  // Each word is said once: a kind the title already says, or a source the
  // title already names (a file's own landing page), is not repeated.
  const statedKind = kind && kind.toLocaleLowerCase() !== title.toLocaleLowerCase() ? kind : undefined;
  const statedSource = source && source !== title ? source : undefined;
  const header = (
    <header className="tool-page__header">
      <div className={cx("tool-page__subject", `is-${tone}`)}>
        <span className="tool-page__emblem" aria-hidden="true">
          <WorkbenchIcon name={icon} />
        </span>
        <span className="tool-page__copy">
          {statedKind && <span className="eyebrow">{statedKind}</span>}
          <h2 title={titleHint ?? title}>{title}</h2>
          {statedSource && <span className="tool-page__source" title={statedSource}>{statedSource}</span>}
        </span>
        {dismiss}
      </div>
      {actions && <div className="tool-page__actions">{actions}</div>}
    </header>
  );
  const splitPage = typeof children === "function";
  return (
    <div className={cx("tool-page", splitPage && "is-split-page")}>
      {!splitPage && header}
      <div className="tool-page__content">
        {typeof children === "function" ? children(header) : children}
      </div>
    </div>
  );
}
