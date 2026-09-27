import type { MessageKey } from "../../i18n";
import type {
  GenerationFormat,
  GenerationOptionValues,
} from "../../types";

interface FieldBase {
  key: string;
  label: MessageKey;
}

export type GenerationOptionField = FieldBase & (
  | { kind: "number"; min: number; max: number; integer: boolean; special?: number }
  | { kind: "choice"; choices: readonly { value: string; label: MessageKey }[] }
  | { kind: "toggle" }
);

export interface GenerationOptionIssue {
  readonly key: string;
  readonly message: MessageKey;
  readonly min?: number;
  readonly max?: number;
  readonly special?: number;
}

/**
 * One format's Generator options. The contribution alone knows its options'
 * precise shape; shared code reads and writes them only through `fields`.
 */
export interface FormatGeneratorContribution<
  Format extends GenerationFormat = GenerationFormat,
  Options extends GenerationOptionValues = GenerationOptionValues,
> {
  readonly format: Format;
  readonly label: MessageKey;
  readonly note: MessageKey;
  readonly fields: readonly GenerationOptionField[];
  createDefaultOptions(): Options;
  validate(options: Options): readonly GenerationOptionIssue[];
}

export type AnyFormatGeneratorContribution = FormatGeneratorContribution;

export const numberField = (
  key: string,
  label: MessageKey,
  min: number,
  max: number,
  special?: number,
): GenerationOptionField => ({
  key,
  label,
  kind: "number",
  min,
  max,
  integer: true,
  special,
});

export const choiceField = (
  key: string,
  label: MessageKey,
  values: readonly (readonly [string, MessageKey])[],
): GenerationOptionField => ({
  key,
  label,
  kind: "choice",
  choices: values.map(([value, choiceLabel]) => ({ value, label: choiceLabel })),
});
