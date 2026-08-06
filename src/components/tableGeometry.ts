export const TABLE_HEIGHT = {
  virtual: 308,
  rawLines: 310,
  schema: 380,
  parquetMetadata: 354,
  parquetPages: 320,
  inlinePreview: 300,
  queryResults: 340,
  arrowBatches: 338,
  plan: 420,
} as const;

export const VIRTUAL_TABLE_OVERSCAN = 7;
export const VIRTUAL_LINES_OVERSCAN = 8;
