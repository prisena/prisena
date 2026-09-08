/** Shared frontend Preview limits; format adapters keep their native scopes. */
export const DEFAULT_INSPECTION_PREVIEW_LIMIT = 50;
export const MAX_INSPECTION_PREVIEW_LIMIT = 100;
export const MAX_INSPECTION_PREVIEW_COLUMNS = 64;
export const MAX_INSPECTION_PREVIEW_CELL_CHARS = 4_096;

/** Offset admission for reread-based Paimon logical Preview (ADR-0112). */
export const MAX_PAIMON_PREVIEW_OFFSET = 500;
