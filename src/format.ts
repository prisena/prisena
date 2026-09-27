export function createFormatters(locale: string) {
  const integer = new Intl.NumberFormat(locale);
  const compact = new Intl.NumberFormat(locale, {
    notation: "compact",
    maximumFractionDigits: 1,
  });
  const fixed = [0, 1, 2].map(
    (digits) => new Intl.NumberFormat(locale, {
      minimumFractionDigits: digits,
      maximumFractionDigits: digits,
    }),
  );
  const time = new Intl.DateTimeFormat(locale, {
    hour: "2-digit",
    minute: "2-digit",
    second: "2-digit",
  });
  const dateTime = new Intl.DateTimeFormat(locale, {
    dateStyle: "medium",
    timeStyle: "medium",
  });

  const decimal = (value: number, digits = 2) => fixed[Math.min(2, Math.max(0, digits))].format(value);
  const number = (value: number) => integer.format(value);
  /** An exact integer reading, including 64-bit values that exceed a JS number. */
  const wholeNumber = (value: number | bigint) => integer.format(value);
  const compactNumber = (value: number) => compact.format(value);
  const bytes = (value: number) => {
    if (!Number.isFinite(value) || value <= 0) return value === 0 ? "0 B" : "—";
    const units = ["B", "KiB", "MiB", "GiB", "TiB"];
    const unit = Math.min(Math.floor(Math.log(value) / Math.log(1024)), units.length - 1);
    const scaled = value / 1024 ** unit;
    const digits = scaled >= 100 ? 0 : scaled >= 10 ? 1 : 2;
    return `${decimal(scaled, digits)} ${units[unit]}`;
  };
  const duration = (milliseconds: number) => {
    if (milliseconds < 1_000) return `${decimal(milliseconds, 0)} ms`;
    return `${decimal(milliseconds / 1_000, 2)} s`;
  };
  const ratio = (numerator: number, denominator: number) => {
    if (!denominator) return "—";
    return `${decimal(numerator / denominator, 2)}×`;
  };
  const sourceTime = (value: string) => {
    const parsed = new Date(value);
    return Number.isNaN(parsed.getTime()) ? value : time.format(parsed);
  };
  const sourceDateTime = (value: string) => {
    const parsed = new Date(value);
    return Number.isNaN(parsed.getTime()) ? value : dateTime.format(parsed);
  };

  return {
    number,
    wholeNumber,
    compact: compactNumber,
    decimal,
    bytes,
    duration,
    ratio,
    sourceTime,
    sourceDateTime,
  };
}

export type Formatters = ReturnType<typeof createFormatters>;
