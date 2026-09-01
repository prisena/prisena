// Candidate redraws for the one collision no Render Profile can fix.
//
// `parquet.Page.dataPageV1` and `dataPageV2` measure 13% apart at 32px and 18%
// at 12px, against a 25% floor. The cause is exact: V1's ink is a strict subset
// of V2's, so everything separating them rests on V2's extra header band, and
// that band is 1.7 units — 1.275px once the icon is drawn at 12px.
//
// Thickening the band is not a fix. Taking it from 1.7 to 2.6 units was measured
// and moved the pair by under a point, because a superset is still a superset.
// What a candidate has to produce is mutual difference: ink V1 has that V2 lacks
// AND ink V2 has that V1 lacks, each above the ~2-unit floor.
//
// Markup here is plain SVG with kebab-case attributes, injected into the family's
// own `<g fill="none" stroke="currentColor" stroke-width="1.25">`. Use
// `fill="currentColor" stroke="none"` for solid area.

export const PAGE_FRAME = '<rect x="3" y="2.25" width="10" height="11.5" rx="1" />';

export type Candidate = {
  id: string;
  name: string;
  angle: string;
  v1: string;
  v2: string;
  thesis: string;
  v1Unique: string;
  v2Unique: string;
  semanticArgument: string;
  weakness: string;
};

/** What ships today, kept first so every candidate is read against it. */
export const CURRENT: Candidate = {
  id: "current",
  name: "Current — band added above the rule",
  angle: "shipped",
  v1: `${PAGE_FRAME}<path d="M3 5.5h10" /><path d="M4.8 7.2h6.4v5H4.8z" fill="currentColor" stroke="none" />`,
  v2: `${PAGE_FRAME}<path d="M3 5.5h10" /><path d="M4.4 3.1h7.2v1.7H4.4z" fill="currentColor" stroke="none" /><path d="M4.8 7.2h6.4v5H4.8z" fill="currentColor" stroke="none" />`,
  thesis: "V2 is V1 plus a header band.",
  v1Unique: "Nothing. V1 is a strict subset of V2.",
  v2Unique: "The header band, 1.7 units tall — 1.275px at 12px.",
  semanticArgument: "The levels move into the page header, so the mark puts ink where V1 has none.",
  weakness: "A subset cannot be told from its superset except by the superset's extra part, and that part does not survive 12px.",
};

export const CANDIDATES: Candidate[] = [];
