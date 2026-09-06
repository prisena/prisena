import { useI18n, type MessageKey } from "../../i18n";
import { WorkbenchIcon, type WorkbenchIconName } from "../primitives/WorkbenchIcon";

const DECLARATIONS: Record<string, { icon: WorkbenchIconName; explanation: MessageKey }> = {
  REQUIRED: { icon: "fieldRequired", explanation: "schema.requiredMeaning" },
  OPTIONAL: { icon: "fieldOptional", explanation: "schema.optionalMeaning" },
  REPEATED: { icon: "fieldRepeated", explanation: "schema.repeatedMeaning" },
};

/** A neutral cardinality companion, never a success/warning judgement. */
export function ParquetRepetitionBadge({ value }: { value: string }) {
  const { t } = useI18n();
  const declaration = Object.hasOwn(DECLARATIONS, value) ? DECLARATIONS[value] : undefined;
  return (
    <span className="parquet-repetition" title={declaration ? `${value} · ${t(declaration.explanation)}` : value}>
      {declaration && <WorkbenchIcon name={declaration.icon} />}
      <span>{value}</span>
    </span>
  );
}
