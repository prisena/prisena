declare const __PRISENA_REACT_PROFILING__: boolean;
/** Explicit build flavor, independent of capture's runtime gate. */
export const REACT_PROFILING = typeof __PRISENA_REACT_PROFILING__ !== "undefined"
  && __PRISENA_REACT_PROFILING__;
