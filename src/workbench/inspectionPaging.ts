import { evidenceWindowRows } from "../evidenceWindow";

/**
 * The window every bounded structure read asks for.
 *
 * Each structure listing used to carry its own constant of 100 — Row Groups,
 * Column Chunks and Parquet Pages among them — which meant as many places to
 * disagree and no way for a reader to change any of them. They are one answer
 * now, and that answer is the Evidence window length setting.
 *
 * A function rather than a constant because a default parameter and a module
 * constant are evaluated once at load; the setting has to be read when the
 * request is built.
 */
export function structureWindowRows(): number {
  return evidenceWindowRows();
}

/**
 * Preview rows are not an evidence window.
 *
 * Preview reads bounded Physical File Rows through its own budget, which is a
 * different bound with a different owner, so it does not follow the Evidence
 * window setting.
 */
export const INLINE_PREVIEW_PAGE_SIZE = 50;
