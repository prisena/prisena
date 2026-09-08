import { useI18n } from "../../i18n";
import type { InspectionPreviewScope, PaimonPreviewScopeDisplay } from "../../types";
import {
  WorkbenchIcon,
  type WorkbenchIconName,
} from "../primitives/WorkbenchIcon";

type ScopeTone = "file" | "coordinate" | "schema" | "row-group" | "column-chunk" | "page";

interface ScopeSegment {
  readonly key: string;
  readonly label: string;
  readonly icon: WorkbenchIconName;
  readonly tone: ScopeTone;
}

/**
 * One compact grammar for a format-native address shown beside Preview evidence.
 * Each segment preserves its structural kind instead of flattening the address
 * into an ambiguous sentence.
 */
export function PreviewScopeTrail({
  scope,
  fileName,
  scopeDisplay,
}: {
  scope: InspectionPreviewScope;
  fileName?: string | null;
  scopeDisplay?: PaimonPreviewScopeDisplay;
}) {
  const { formats, t } = useI18n();
  const segments: ScopeSegment[] = [];

  if (scope.kind === "paimon") {
    segments.push({ key: "table", label: t("preview.scopePaimonTable"), icon: "paimon", tone: "file" });
    if (scope.scope.kind !== "table") {
      if (scope.scope.kind === "partition" || scopeDisplay?.partitionLabel !== undefined) {
        segments.push({
          key: "partition",
          label: scopeDisplay?.partitionLabel !== undefined
            ? t("preview.scopeNamedPaimonPartition", { name: scopeDisplay.partitionLabel })
            : t("preview.scopePaimonPartition"),
          icon: "partition",
          tone: "coordinate",
        });
      }
      if (scope.scope.kind === "bucket") {
        segments.push({
          key: "bucket",
          label: scopeDisplay?.bucketId !== undefined
            ? t("preview.scopeNamedPaimonBucket", { bucket: formats.number(scopeDisplay.bucketId) })
            : t("preview.scopePaimonBucket"),
          icon: "bucket",
          tone: "coordinate",
        });
      }
    }
  } else if (scope.kind === "file") {
    segments.push({
      key: "file",
      label: fileName
        ? t("preview.scopeNamedFile", { name: fileName })
        : t("preview.scopeFile"),
      icon: "dataFile",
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

  if (scope.kind !== "paimon" && scope.kind !== "file" && fileName) {
    segments.unshift({
      key: "file",
      label: t("preview.scopeNamedFile", { name: fileName }),
      icon: "dataFile",
      tone: "file",
    });
  }

  return (
    <div className="preview-scope-trail" aria-label={t("preview.scope")}>
      <ol className="preview-scope-trail__list">
        {segments.map((segment, index) => (
          <li
            key={segment.key}
            className="preview-scope-trail__part"
            data-scope-depth={index}
            data-scope-kind={segment.key}
          >
            {index > 0 && (
              <WorkbenchIcon name="chevron" />
            )}
            <span className={`preview-scope-trail__segment is-${segment.tone}`} title={segment.label}>
              <WorkbenchIcon name={segment.icon} />
              <span>{segment.label}</span>
            </span>
          </li>
        ))}
      </ol>
    </div>
  );
}
