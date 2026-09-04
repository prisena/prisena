import { useMemo } from "react";
import { useI18n } from "../../i18n";
import type { GenerationFormat, GenerationFormatOptions } from "../../types";
import type { GenerationDraft } from "../../generator/generationModel";
import {
  createDefaultGenerationFormatOptions, GENERATION_FORMAT_LABELS, GENERATION_OPTION_FIELDS,
  GENERATION_OPTION_NOTES, generationOptionId, readGenerationOption, setGenerationOption,
  type GenerationOptionField, type GenerationOptionProblem,
} from "../../generator/formatOptions";

export function GeneratorFormatOptions({ draft, problems, onEdit }: {
  draft: GenerationDraft;
  problems: readonly GenerationOptionProblem[];
  onEdit(change: (current: GenerationDraft) => GenerationDraft): void;
}) {
  const { t } = useI18n();
  const format = draft.format;
  const restore = () => onEdit((current) => ({
    ...current,
    formatOptions: { ...current.formatOptions, [format]: createDefaultGenerationFormatOptions()[format] },
    optionNumberInputs: Object.fromEntries(Object.entries(current.optionNumberInputs).filter(([key]) => !key.startsWith(`${format}.`))),
  }));
  return (
    <section id="generator-format-options" className="generator-sidebar__format-options" aria-labelledby="generator-format-options-heading">
      <header>
        <h3 id="generator-format-options-heading">{t("generator.options.formatLabel", { format: t(GENERATION_FORMAT_LABELS[format]) })}</h3>
        <button type="button" aria-label={t("generator.options.restoreFormat", { format: t(GENERATION_FORMAT_LABELS[format]) })} onClick={restore}>{t("generator.options.restore")}</button>
      </header>
      <p className="generator-sidebar__hint">{t(GENERATION_OPTION_NOTES[format])}</p>
      {GENERATION_OPTION_FIELDS[format].map((field) => (
        <OptionControl
          key={generationOptionId(format, field.key)}
          format={format}
          field={field}
          value={readGenerationOption(draft.formatOptions, format, field.key)}
          numberInput={draft.optionNumberInputs[generationOptionId(format, field.key)]}
          problems={problems.filter((problem) => problem.format === format && problem.key === field.key)}
          onChange={(value) => onEdit((current) => field.kind === "number" ? {
            ...current, optionNumberInputs: { ...current.optionNumberInputs, [generationOptionId(format, field.key)]: String(value) },
          } : {
            ...current, formatOptions: setGenerationOption(current.formatOptions, format, field.key, value),
          })}
        />
      ))}
    </section>
  );
}

function OptionControl({ format, field, value, numberInput, problems, onChange }: {
  format: GenerationFormat;
  field: GenerationOptionField;
  value: unknown;
  numberInput?: string;
  problems: readonly GenerationOptionProblem[];
  onChange(value: string | boolean): void;
}) {
  const { t, locale } = useI18n();
  const number = useMemo(() => new Intl.NumberFormat(locale, { maximumFractionDigits: 6 }), [locale]);
  const id = `generator-option-${format}-${field.key.replaceAll(".", "-")}`;
  const invalid = problems.length > 0;
  const describedBy = invalid ? `${id}-error` : undefined;
  return (
    <div className="generator-sidebar__option">
      {field.kind === "toggle" ? (
        <label className="generator-sidebar__option-toggle" htmlFor={id}>
          <input id={id} type="checkbox" checked={value === true} aria-invalid={invalid} aria-describedby={describedBy} onChange={(event) => onChange(event.target.checked)} />
          <span>{t(field.label)}</span>
        </label>
      ) : (
        <label className="generator-sidebar__field" htmlFor={id}>
          {t(field.label)}
          {field.kind === "number" ? (
            <input id={id} type="text" inputMode={field.integer && field.special !== -1 ? "numeric" : "decimal"} value={numberInput ?? String(value)} spellCheck={false} autoComplete="off" aria-invalid={invalid} aria-describedby={describedBy} onChange={(event) => onChange(event.target.value)} />
          ) : (
            <select id={id} value={typeof value === "string" ? value : ""} aria-invalid={invalid} aria-describedby={describedBy} onChange={(event) => {
              if (field.choices.some((choice) => choice.value === event.target.value)) onChange(event.target.value);
            }}>{field.choices.map((choice) => <option value={choice.value} key={choice.value}>{t(choice.label)}</option>)}</select>
          )}
        </label>
      )}
      {invalid ? <div id={describedBy} className="generator-sidebar__option-error">{problems.map((problem) => (
        <p key={problem.message}>{t(problem.message, {
          min: problem.min === undefined ? "" : number.format(problem.min),
          max: problem.max === undefined ? "" : number.format(problem.max),
          special: problem.special === undefined ? "" : number.format(problem.special),
        })}</p>
      ))}</div> : null}
    </div>
  );
}

/** Values come only from the accepted snapshot, never the subsequently edited draft. */
export function GeneratorFrozenOptions({ options, formats: selected }: { options: GenerationFormatOptions; formats: readonly GenerationFormat[] }) {
  const { t, locale } = useI18n();
  const number = useMemo(() => new Intl.NumberFormat(locale, { maximumSignificantDigits: 17 }), [locale]);
  return (
    <details className="generator-sidebar__frozen-options">
      <summary>{t("generator.options.frozenConfiguration")}</summary>
      {selected.map((format) => (
        <section key={format}>
          <h4>{t(GENERATION_FORMAT_LABELS[format])}</h4>
          <dl>{GENERATION_OPTION_FIELDS[format].map((field) => {
            const value = readGenerationOption(options, format, field.key);
            const display = field.kind === "toggle" ? t(value ? "generator.options.enabled" : "generator.options.disabled")
              : field.kind === "number" && typeof value === "number" ? number.format(value)
              : field.kind === "choice" ? t(field.choices.find((choice) => choice.value === value)?.label ?? "generator.options.invalidChoice") : "";
            return <div key={field.key}><dt>{t(field.label)}</dt><dd>{display}</dd></div>;
          })}</dl>
        </section>
      ))}
    </details>
  );
}
