export function SearchGlyph() {
  return <svg viewBox="0 0 16 16" aria-hidden="true"><circle cx="7" cy="7" r="4" /><path d="m10 10 3 3" /></svg>;
}

export function CollapseGlyph() {
  return <svg viewBox="0 0 16 16" aria-hidden="true"><path d="M3 5h10M5 8h6M7 11h2" /></svg>;
}

export function ExpandGlyph() {
  return <svg viewBox="0 0 16 16" aria-hidden="true"><path d="M7 3h2v10H7zM3 7h10v2H3z" /></svg>;
}

export function FitGlyph() {
  return <svg viewBox="0 0 16 16" aria-hidden="true"><path d="M6 3H3v3M10 3h3v3M6 13H3v-3M10 13h3v-3" /></svg>;
}

export function OperatorGlyph() {
  return (
    <svg viewBox="0 0 16 16" aria-hidden="true">
      <rect x="2.5" y="3" width="11" height="10" rx="2" />
      <path d="M5 6h6M5 9h4" />
    </svg>
  );
}
