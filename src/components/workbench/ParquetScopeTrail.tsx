import { useI18n } from "../../i18n";
import type { ParquetPreviewScope } from "../../types";
import {
  WorkbenchIcon,
  type WorkbenchIconName,
} from "../primitives/WorkbenchIcon";

type ScopeTone = "file" | "schema" | "row-group" | "column-chunk" | "page";

interface ScopeSegment {
  readonly key: string;
  readonly label: string;
  readonly icon: WorkbenchIconName;
  readonly tone: ScopeTone;
}

/**
 * One compact grammar for the Parquet address shown beside Preview evidence.
 * Each segment preserves its structural kind instead of flattening the address
 * into an ambiguous sentence.
 */
export function ParquetScopeTrail({
  scope,
  fileName,
}: {
  scope: ParquetPreviewScope;
  fileName?: string | null;
}) {
  const { t } = useI18n();
  const segments: ScopeSegment[] = [];

  if (scope.kind === "file") {
    segments.push({
      key: "file",
      label: fileName
        ? t("preview.scopeNamedFile", { name: fileName })
        : t("preview.scopeFile"),
      icon: "parquet",
      tone: "file",
    });
  } else if (scope.kind === "schemaField") {
    segments.push({
      key: "schema",
      label: t("nav.schema"),
      icon: "schema",
      tone: "schema",
    }, {
      key: "field",
      label: scope.fieldPath,
      icon: "columnChunk",
      tone: "schema",
    });
  } else {
    segments.push({
      key: "row-group",
      label: t("inspector.rowGroup", { rowGroup: scope.rowGroup }),
      icon: "rowGroup",
      tone: "row-group",
    });
    if (scope.kind === "columnChunk" || scope.kind === "page") {
      segments.push({
        key: "column-chunk",
        label: t("workspace.outlineColumnChunk", { column: scope.column }),
        icon: "columnChunk",
        tone: "column-chunk",
      });
    }
    if (scope.kind === "page") {
      segments.push({
        key: "page",
        label: t("workspace.outlinePage", { ordinal: scope.page }),
        icon: "page",
        tone: "page",
      });
    }
  }

  return (
    <div className="parquet-scope-trail" aria-label={t("preview.scope")}>
      <ol className="parquet-scope-trail__list">
        {segments.map((segment, index) => (
          <li
            key={segment.key}
            className="parquet-scope-trail__part"
            data-scope-depth={index}
          >
            {index > 0 && (
              <WorkbenchIcon name="chevron" />
            )}
            <span className={`parquet-scope-trail__segment is-${segment.tone}`} title={segment.label}>
              <WorkbenchIcon name={segment.icon} />
              <span>{segment.label}</span>
            </span>
          </li>
        ))}
      </ol>
    </div>
  );
}
