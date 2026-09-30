import {
  useId,
  useState,
  type ReactNode,
} from "react";
import { useI18n } from "../../i18n";
import { cx } from "../../shared/classNames";
import { DisclosureGlyph } from "./Glyphs";

export function usePanelDisclosure(defaultExpanded = true) {
  const bodyId = `${useId()}-panel-body`;
  const [expanded, setExpanded] = useState(defaultExpanded);

  return {
    bodyId,
    expanded,
    toggle() {
      setExpanded((current) => !current);
    },
  };
}

export function CollapsiblePanelHeader({
  title,
  subtitle,
  actions,
  actionsClassName = "",
  bodyId,
  expanded,
  onToggle,
  className = "",
}: {
  title: ReactNode;
  subtitle?: ReactNode;
  actions?: ReactNode;
  actionsClassName?: string;
  bodyId: string;
  expanded: boolean;
  onToggle(): void;
  className?: string;
}) {
  return (
    <div className={`panel__header ${className}`.trim()}>
      <button
        type="button"
        className="panel__collapse-trigger"
        data-panel-disclosure="true"
        aria-expanded={expanded}
        aria-controls={bodyId}
        onClick={onToggle}
      >
        <DisclosureGlyph expanded={expanded} className="panel__disclosure-glyph" />
        <span className="panel__collapse-copy">
          <span className="panel__collapse-title" role="heading" aria-level={2}>
            {title}
          </span>
          {subtitle && <span className="panel__collapse-subtitle">{subtitle}</span>}
        </span>
      </button>
      {actions && (
        <div className={`panel__actions ${actionsClassName}`.trim()}>
          {actions}
        </div>
      )}
    </div>
  );
}

export function Panel({
  title,
  subtitle,
  actions,
  children,
  flush = false,
  className = "",
  surface,
  presentation = "island",
  collapsible = true,
}: {
  title: string;
  subtitle?: string;
  actions?: ReactNode;
  children: ReactNode;
  flush?: boolean;
  className?: string;
  surface?: "metadata" | "data";
  presentation?: "island" | "editorSection";
  /**
   * Whether the reader can fold the body away. A surface that is the whole
   * of its page — the Query editor, whose title only names the box under it —
   * has nothing to fold into, so its title is a plain heading.
   */
  collapsible?: boolean;
}) {
  const { t } = useI18n();
  const disclosure = usePanelDisclosure();
  const surfaceLabel = surface
    ? t(surface === "metadata" ? "surface.metadata" : "surface.data")
    : null;
  const headerActions = surfaceLabel || actions
    ? (
        <>
          {surfaceLabel && (
            <span className={`panel__semantic-label panel__semantic-label--${surface}`}>
              {surfaceLabel}
            </span>
          )}
          {actions}
        </>
      )
    : undefined;

  return (
    <section className={cx(
      "panel",
      flush && "is-flush",
      !disclosure.expanded && "is-collapsed",
      surface && `panel--${surface}`,
      presentation === "editorSection" && "panel--editor-section",
      className,
    )}>
      {collapsible
        ? (
          <CollapsiblePanelHeader
            title={title}
            subtitle={subtitle}
            actions={headerActions}
            bodyId={disclosure.bodyId}
            expanded={disclosure.expanded}
            onToggle={disclosure.toggle}
          />
        )
        : (
          <div className="panel__header">
            <div className="panel__heading">
              <h2>{title}</h2>
              {subtitle && <p>{subtitle}</p>}
            </div>
            {headerActions && <div className="panel__actions">{headerActions}</div>}
          </div>
        )}
      <div
        id={disclosure.bodyId}
        className={collapsible ? "panel__collapsible-body panel__body" : "panel__body"}
        hidden={collapsible && !disclosure.expanded}
      >
        {children}
      </div>
    </section>
  );
}
