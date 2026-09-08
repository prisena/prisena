import { useI18n } from "../../i18n";
import { WorkbenchIcon } from "../primitives/WorkbenchIcon";
import { pageMarks, pageWindow } from "../../shared/paging";

/**
 * The control that moves a bounded window.
 *
 * It offers the windows themselves rather than page ordinals, and labels each
 * one with the offset it opens — the same number the rows carry, the same
 * number `onPageChange` receives. "Page 4" would have been a fifth unit in a
 * product that already counts rows four ways; `150` is a place in the sequence
 * the reader is looking at.
 *
 * It states no range of its own. Every surface that hosts a table already
 * declares its window — a card's coverage chip, a panel's subtitle — and a
 * second reading of the same thing beside the first is how the two came to
 * disagree. `compact` is the exception, for the one surface with no such
 * declaration and no room for marks.
 */
export function Pager({
  offset,
  limit,
  total,
  totalIsExact = true,
  itemCount,
  previousOffset,
  nextOffset,
  nextUnavailableReason,
  disabled = false,
  subject,
  compact = false,
  onPageChange,
}: {
  offset: number;
  limit: number;
  total: number;
  /** A bounded lookahead may establish only a lower bound. */
  totalIsExact?: boolean;
  itemCount: number;
  previousOffset?: number | null;
  nextOffset?: number | null;
  nextUnavailableReason?: string;
  disabled?: boolean;
  /**
   * What this window is a window onto — "Row Groups", "ORC Stripes". The steps
   * name it because a page can hold several collections and "Next page" would
   * be the same accessible name on all of them.
   *
   * One subject rather than two written-out labels. Twenty-four message keys
   * spelled "Previous X page" and "Next X page" for what is one sentence with
   * a hole in it, and every new collection added two more — two of which had
   * already outlived the control they were written for.
   */
  subject: string;
  /**
   * The stepped form: two controls around the range in words, no window marks.
   * For a surface that must state its own window and cannot afford marks.
   */
  compact?: boolean;
  onPageChange(offset: number): void;
}) {
  const { t, formats } = useI18n();
  const window = pageWindow({ offset, limit, total, itemCount, previousOffset, nextOffset });
  const safeLimit = Math.max(1, limit);
  // A lower bound cannot justify page marks, even for a non-compact caller.
  const stepped = compact || !totalIsExact;

  // A sequence with nowhere else to go draws no control. Four surfaces each
  // answered this differently — one omitted the Pager, one fabricated a full
  // page so it would be inert, one tested `total > limit` at the call site,
  // one rendered it disabled — and the answer belongs here, once, because
  // whether a window can move is a property of the window.
  //
  // Nothing is lost by leaving: the card header already states `complete · 3`
  // where a moving window would say `window 0–49 of 320`, so the reader is
  // told which case they are in without a control that offers only the place
  // they already are. `compact` is the exception, because its range readout is
  // the only window declaration its surface makes.
  if (!stepped && !window.hasPrevious && !window.hasNext) return null;

  const range = window.isEmpty
    ? t(totalIsExact ? "table.windowRangeEmpty" : "table.windowRangeEmptyMore", { total: formats.number(total) })
    : t(totalIsExact ? "table.windowRange" : "table.windowRangeMore", {
        first: formats.number(window.first),
        last: formats.number(window.last),
        total: formats.number(total),
      });

  return (
    <div className="pager">
      <button
        type="button"
        className="pager__step"
        aria-label={t("table.previousWindow", { subject })}
        disabled={disabled || !window.hasPrevious}
        onClick={() => onPageChange(window.previousOffset)}
      >
        <WorkbenchIcon name="chevronLeft" />
      </button>

      {stepped
        ? <span className="pager__range">{range}</span>
        : (
            <span className="pager__marks">
              {pageMarks(window.page, window.pageCount).map((mark, index) => {
                if (mark === "gap") {
                  return (
                    <span
                      key={`gap-${index}`}
                      className="pager__gap"
                      aria-hidden="true"
                    >
                      ⋯
                    </span>
                  );
                }
                const markOffset = (mark - 1) * safeLimit;
                const markLast = Math.min(markOffset + safeLimit, total) - 1;
                const current = mark === window.page;
                return (
                  <button
                    key={mark}
                    type="button"
                    className="pager__mark"
                    // The words name the rows; the digits name the offset. A
                    // reader who cannot see the row labels still learns which
                    // part of the sequence this opens.
                    aria-label={t("table.openWindow", {
                      first: formats.number(markOffset),
                      last: formats.number(Math.max(markOffset, markLast)),
                      total: formats.number(total),
                    })}
                    aria-current={current ? "true" : undefined}
                    disabled={disabled}
                    onClick={() => onPageChange(markOffset)}
                  >
                    {formats.number(markOffset)}
                  </button>
                );
              })}
            </span>
          )}

      <button
        type="button"
        className="pager__step"
        aria-label={t("table.nextWindow", { subject })}
        title={!window.hasNext ? nextUnavailableReason : undefined}
        disabled={disabled || !window.hasNext}
        onClick={() => onPageChange(window.nextOffset)}
      >
        <WorkbenchIcon name="chevron" />
      </button>

      {/* Moving a window used to be silent: the only feedback was rows
        * changing, which a reader who cannot see them never gets. */}
      {!window.hasNext && nextUnavailableReason && <span className="pager__range" role="note">{nextUnavailableReason}</span>}
      {!stepped && (
        <span className="visually-hidden" role="status">{range}</span>
      )}
    </div>
  );
}
