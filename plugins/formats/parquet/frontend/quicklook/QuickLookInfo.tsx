import { useEffect, useRef, useState } from "react";
import { useI18n } from "../../../../../src/i18n";
import { Popover } from "../../../../../src/components/overlays/Popover";

/**
 * The one ⓘ on a Quick Look card (ADR-0087, Phase 11).
 *
 * Everything the picture used to say about how to read itself lives behind this
 * trigger. The owner's reading of a 480px card was that the hints cost 180px of
 * preamble above the matrix and that none of them was a fact about THIS
 * account — they are the same five sentences on every picture — so the flow
 * kept the states (an absent metric, a fold, the notes, a pinned reading) and
 * the guidance moved one gesture away.
 *
 * The words are not this component's. `quickLookInfoParagraphs` composes them,
 * so a host that prints or exports a picture states the identical guide rather
 * than reassembling it out of six catalog keys.
 *
 * Hover and click are two different intents and the surface answers both. A
 * pointer resting on the trigger opens it — a hint you have to click for is a
 * hint nobody reads — and a click pins it, so a reader can move the pointer
 * onto the sentences, select one, or leave it up beside the picture while they
 * look. Only the pin survives the pointer leaving; Escape and a click outside
 * end both, which is Radix's own contract and not a second one.
 */

/** How long the pointer rests on the trigger before the popover opens. */
const QUICK_LOOK_INFO_OPEN_MS = 120;
/**
 * How long an unpinned popover survives the pointer leaving both surfaces. The
 * gap between the trigger and the content is a real distance to cross, and a
 * popover that closed the moment the trigger lost the pointer could not be
 * read.
 */
const QUICK_LOOK_INFO_CLOSE_MS = 200;

export function QuickLookInfo({
  /** The guide, already composed: one string per paragraph, in reading order. */
  paragraphs,
}: {
  paragraphs: readonly string[];
}) {
  const { t } = useI18n();
  const [open, setOpen] = useState(false);
  // Whether the reader asked for it rather than passed over it. A pinned
  // popover ignores the pointer entirely and waits for Escape, an outside
  // click, or a second click on the trigger.
  const [pinned, setPinned] = useState(false);
  const timer = useRef<ReturnType<typeof setTimeout> | null>(null);
  // A click on the trigger reaches this component before Radix's own toggle
  // does, because `pointerdown` precedes `click`. That order is the whole
  // reason the pin can be a pin: without it, clicking a popover that hover had
  // already opened would be Radix asking to close the thing the reader was
  // reaching for.
  const toggling = useRef(false);

  const clear = () => {
    if (timer.current === null) return;
    clearTimeout(timer.current);
    timer.current = null;
  };
  useEffect(() => clear, []);

  const settle = (next: boolean, delay: number) => {
    clear();
    timer.current = setTimeout(() => {
      timer.current = null;
      setOpen(next);
    }, delay);
  };

  const label = t("quickLook.infoLabel");

  return (
    // `pointerover` and `pointerout` bubble, and a React portal propagates
    // events up the React tree rather than the DOM one — so this single pair
    // covers the trigger and the portalled content both. Crossing from one to
    // the other schedules a close and then cancels it before it fires, which is
    // what makes the gap between them walkable.
    <span
      className="quick-look-info__host"
      onPointerOver={() => {
        if (open) {
          clear();
          return;
        }
        settle(true, QUICK_LOOK_INFO_OPEN_MS);
      }}
      onPointerOut={() => {
        if (pinned) return;
        settle(false, QUICK_LOOK_INFO_CLOSE_MS);
      }}
    >
      <Popover
        ariaLabel={label}
        contentClassName="quick-look-info"
        side="bottom"
        align="end"
        open={open}
        onOpenChange={(next) => {
          clear();
          if (toggling.current) {
            toggling.current = false;
            // The trigger's own click, whichever way Radix read it: what the
            // reader is toggling is the pin, and the pin is what decides
            // whether the surface stays.
            const nextPinned = !pinned;
            setPinned(nextPinned);
            setOpen(nextPinned);
            return;
          }
          // Escape, or a click outside. Both end the ask as well as the view.
          setOpen(next);
          if (!next) setPinned(false);
        }}
        trigger={(
          <button
            type="button"
            className="quick-look-info__trigger"
            aria-label={label}
            title={label}
            onPointerDown={() => {
              toggling.current = true;
            }}
          >
            {/* A typographic "i" in a CSS-drawn circle. The registry has no
              * `info` mark, and the accessible name is the button's own
              * label rather than this letter. */}
            <span aria-hidden="true">i</span>
          </button>
        )}
      >
        {paragraphs.map((paragraph) => (
          <p key={paragraph}>{paragraph}</p>
        ))}
      </Popover>
    </span>
  );
}
