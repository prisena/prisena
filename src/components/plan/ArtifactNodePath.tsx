import { useEffect, useRef } from "react";
import { useI18n } from "../../i18n";
import type { PlanMapSelectedPath } from "./planMapModel";

export function ArtifactNodePath({
  path,
  onNavigate,
}: {
  path: PlanMapSelectedPath;
  onNavigate(nodeId: string): void;
}) {
  const { formats, t } = useI18n();
  const pathNavigationRef = useRef<HTMLElement | null>(null);
  const currentNodeRef = useRef<HTMLSpanElement | null>(null);

  useEffect(() => {
    if (path.kind !== "capturedPath") return;
    const currentNode = currentNodeRef.current;
    const navigation = pathNavigationRef.current;
    if (!currentNode || !navigation) return;
    const revealCurrentNode = () => currentNode.scrollIntoView({
      block: "nearest",
      inline: "nearest",
    });
    revealCurrentNode();
    const observer = new ResizeObserver(revealCurrentNode);
    observer.observe(navigation);
    return () => observer.disconnect();
  }, [path]);

  if (path.kind === "none") {
    return (
      <div className="plan-map-path" data-plan-map-path="none">
        <span className="plan-map-path__meta">
          <strong className="plan-map-path__title">{t("plan.mapPathTitle")}</strong>
        </span>
        <span className="plan-map-path__message">{t("plan.mapPathNoSelection")}</span>
      </div>
    );
  }

  if (path.kind === "unavailable") {
    return (
      <div className="plan-map-path is-unavailable" data-plan-map-path="unavailable">
        <span className="plan-map-path__meta">
          <strong className="plan-map-path__title">{t("plan.mapPathTitle")}</strong>
        </span>
        <span className="plan-map-path__message">{t("plan.mapPathUnavailable")}</span>
      </div>
    );
  }

  return (
    <div className="plan-map-path" data-plan-map-path="capturedPath">
      {/* A narrow Map gives way the row's title; it stays the meta's hover and the path's name. */}
      <span className="plan-map-path__meta" title={t("plan.mapPathTitle")}>
        <strong className="plan-map-path__title">{t("plan.mapPathTitle")}</strong>
        <span
          className={`plan-map-path__completeness is-${path.completeness}`}
          data-plan-path-completeness={path.completeness}
          aria-label={path.completeness === "truncated"
            ? t("plan.mapPathTruncated")
            : t("plan.complete")}
          title={path.completeness === "truncated" ? t("plan.mapPathTruncated") : undefined}
        >
          {t(path.completeness === "complete" ? "plan.complete" : "plan.truncated")}
        </span>
      </span>
      <nav
        ref={pathNavigationRef}
        className="plan-map-path__nav"
        aria-label={t("plan.mapPathAria")}
      >
        <ol>
          {path.tokens.map((token, index) => token.kind === "gap" ? (
            <li className="plan-map-path__gap" key={`gap-${index}`}>
              <span
                data-plan-path-gap={token.omittedCount}
                aria-label={t("plan.mapPathOmitted", {
                  count: formats.number(token.omittedCount),
                })}
              >
                … +{formats.number(token.omittedCount)}
              </span>
            </li>
          ) : (
            <li key={token.nodeId}>
              {token.current ? (
                <span
                  ref={currentNodeRef}
                  className="plan-map-path__node is-current"
                  aria-current="location"
                  aria-label={t("plan.mapPathCurrent", {
                    operator: token.nativeKind,
                    label: token.nativeLabel,
                    current: formats.number(token.position),
                    total: formats.number(path.totalCount),
                  })}
                  data-plan-path-node={token.nodeId}
                  data-plan-path-current="true"
                  title={`${token.nativeKind} · ${token.nativeLabel}`}
                >
                  {/* Its own box, so a long kind ellipsizes rather than being cut. */}
                  <span className="plan-map-path__name">{token.nativeKind}</span>
                </span>
              ) : (
                <button
                  type="button"
                  className="plan-map-path__node"
                  aria-label={t("plan.mapPathNavigate", {
                    operator: token.nativeKind,
                    label: token.nativeLabel,
                    current: formats.number(token.position),
                    total: formats.number(path.totalCount),
                  })}
                  data-plan-path-node={token.nodeId}
                  title={`${token.nativeKind} · ${token.nativeLabel}`}
                  onClick={() => onNavigate(token.nodeId)}
                >
                  <span className="plan-map-path__name">{token.nativeKind}</span>
                </button>
              )}
            </li>
          ))}
        </ol>
      </nav>
    </div>
  );
}
