/** Explicit native acceptance build flavor; absent in every ordinary build. */
declare const __PRISENA_HDFS_READER_ACCEPTANCE__: boolean;

export const HDFS_READER_ACCEPTANCE_ENABLED: boolean =
  typeof __PRISENA_HDFS_READER_ACCEPTANCE__ !== "undefined"
  && __PRISENA_HDFS_READER_ACCEPTANCE__;
