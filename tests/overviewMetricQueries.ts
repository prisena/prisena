import { elements, elementsWith, textOf } from "./markupQueries";

/** The visible bottom caption of every summary metric, preserving empty slots. */
export function overviewMetricCaptions(markup: string): string[] {
  return elementsWith(markup, "role", "listitem")
    .filter((element) => /^<[^>]*class="[^"]*\boverview-metric\b/.test(element))
    .map((metric) => {
      const caption = elements(metric, (tag) => tag.startsWith("<small"))[0];
      return caption === undefined ? "" : textOf(caption);
    });
}
