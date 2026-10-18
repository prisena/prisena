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
  const clock = new Intl.DateTimeFormat(locale, {
    hour: "2-digit",
    minute: "2-digit",
    second: "2-digit",
    fractionalSecondDigits: 3,
    hourCycle: "h23",
  });
  const percentage = new Intl.NumberFormat(locale, { style: "percent", maximumFractionDigits: 1 });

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
    // A byte is whole: "4 B", never "4.00 B". Only a scaled unit has a fraction.
    const digits = unit === 0 || scaled >= 100 ? 0 : scaled >= 10 ? 1 : 2;
    return `${decimal(scaled, digits)} ${units[unit]}`;
  };
  const duration = (milliseconds: number) => {
    if (milliseconds < 1_000) return `${decimal(milliseconds, 0)} ms`;
    return `${decimal(milliseconds / 1_000, 2)} s`;
  };
  /** A multiplicative factor such as a compression ratio: `3.21×`. */
  const factor = (value: number) => Number.isFinite(value) ? `${decimal(value, 2)}×` : "—";
  const ratio = (numerator: number, denominator: number) => {
    if (!denominator) return "—";
    return factor(numerator / denominator);
  };
  /**
   * An engine time in nanoseconds, in the largest unit it fills: `83 ns`,
   * `943.04 µs`, `7.99 ms`, `1.37 s`. The exact nanoseconds stay the evidence;
   * this is their reading.
   */
  const nanoseconds = (value: bigint) => {
    if (value < 1_000n) return `${integer.format(value)} ns`;
    const scaled = Number(value);
    if (value < 1_000_000n) return `${decimal(scaled / 1e3, 2)} µs`;
    if (value < 1_000_000_000n) return `${decimal(scaled / 1e6, 2)} ms`;
    return `${decimal(scaled / 1e9, 2)} s`;
  };
  /** A share of a whole, 0–1: `42.1%`; a share too small to show reads `<0.1%`, never `0%`. */
  const percent = (fraction: number) => {
    if (!Number.isFinite(fraction)) return "—";
    if (fraction > 0 && fraction < 0.0005) return `<${percentage.format(0.001)}`;
    return percentage.format(fraction);
  };
  /**
   * A recorded instant's time of day to the millisecond, in the reader's
   * zone: `17:25:29.042`. Date reads milliseconds, so finer digits are only
   * in the exact RFC 3339 text the caller keeps beside it.
   */
  const clockTime = (rfc3339: string) => {
    const parsed = new Date(rfc3339.replace(/(\.\d{3})\d+/u, "$1"));
    return Number.isNaN(parsed.getTime()) ? rfc3339 : clock.format(parsed);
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
    nanoseconds,
    percent,
    clockTime,
    factor,
    ratio,
    sourceTime,
    sourceDateTime,
  };
}

export type Formatters = ReturnType<typeof createFormatters>;
