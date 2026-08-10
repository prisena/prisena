import {
  useId,
  useState,
  type ReactNode,
} from "react";
import { useI18n } from "../i18n";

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
        <PanelDisclosureGlyph expanded={expanded} />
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
}: {
  title: string;
  subtitle?: string;
  actions?: ReactNode;
  children: ReactNode;
  flush?: boolean;
  className?: string;
  surface?: "metadata" | "data";
  presentation?: "island" | "editorSection";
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
    <section className={[
      "panel",
      flush ? "is-flush" : "",
      disclosure.expanded ? "" : "is-collapsed",
      surface ? `panel--${surface}` : "",
      presentation === "editorSection" ? "panel--editor-section" : "",
      className,
    ].filter(Boolean).join(" ")}>
      <CollapsiblePanelHeader
        title={title}
        subtitle={subtitle}
        actions={headerActions}
        bodyId={disclosure.bodyId}
        expanded={disclosure.expanded}
        onToggle={disclosure.toggle}
      />
      <div
        id={disclosure.bodyId}
        className="panel__collapsible-body panel__body"
        hidden={!disclosure.expanded}
      >
        {children}
      </div>
    </section>
  );
}

function PanelDisclosureGlyph({ expanded }: { expanded: boolean }) {
  return (
    <svg className="panel__disclosure-glyph" viewBox="0 0 16 16" aria-hidden="true">
      <path d={expanded ? "m4.5 6.5 3.5 3 3.5-3" : "m6.5 4.5 3 3.5-3 3.5"} />
    </svg>
  );
}
