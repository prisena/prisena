import {
  createContext,
  useContext,
  type ReactNode,
} from "react";
import { FormatFrontendError, type AdmittedFormatFunctions } from "./types";

/**
 * The application admits one immutable format-function snapshot at startup.
 * The value has no default. Every renderer realm must finish strict startup
 * decoding before it can mount format-owned presentation.
 */
const FormatFrontendContext = createContext<AdmittedFormatFunctions | null>(null);

export function FormatFrontendProvider({
  admitted,
  children,
}: {
  admitted: AdmittedFormatFunctions;
  children: ReactNode;
}) {
  return (
    <FormatFrontendContext.Provider value={admitted}>
      {children}
    </FormatFrontendContext.Provider>
  );
}

/** The exact startup snapshot shared by Editor and Workbench projections. */
export function useAdmittedFormatFunctions(): AdmittedFormatFunctions {
  const admitted = useContext(FormatFrontendContext);
  if (admitted === null) {
    throw new FormatFrontendError(
      "missingStartupProvider",
      "Format presentation mounted before startup admission",
    );
  }
  return admitted;
}
