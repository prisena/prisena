/**
 * The palette slots of plugin-declared structural levels (`levels` in a
 * `plugin.json`, such as Parquet's Row Group, Column Chunk and Page): a
 * plugin's first level takes `level-1`, and so on. Every surface that draws a
 * level has an `is-level-<n>` rule over `--level-<n>`; no surface carries a
 * format's own words.
 */
export const LEVEL_SLOTS = 4;

export type LevelTone = "level-1" | "level-2" | "level-3" | "level-4";

/** The tone of the slot a declared level's position takes, or null past the last slot. */
export function levelTone(position: number): LevelTone | null {
  return Number.isInteger(position) && position >= 0 && position < LEVEL_SLOTS
    ? `level-${position + 1}` as LevelTone
    : null;
}

export function isLevelTone(value: string): value is LevelTone {
  return /^level-[1-4]$/.test(value);
}
