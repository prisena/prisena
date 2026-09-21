import type { MessageKey } from "../../i18n";
import type {
  GenerationFormat,
  GenerationFormatOptions,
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

export interface FormatGeneratorContribution<
  Format extends GenerationFormat = GenerationFormat,
> {
  readonly format: Format;
  readonly label: MessageKey;
  readonly note: MessageKey;
  readonly fields: readonly GenerationOptionField[];
  createDefaultOptions(): GenerationFormatOptions[Format];
  validate(
    options: GenerationFormatOptions[Format],
  ): readonly GenerationOptionIssue[];
}

export type AnyFormatGeneratorContribution = {
  [Format in GenerationFormat]: FormatGeneratorContribution<Format>;
}[GenerationFormat];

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
