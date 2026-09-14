import {
  createContext,
  useContext,
  type ReactNode,
} from "react";
import { bundledFormatFrontends } from "./registry";
import type { AdmittedFormatFunctions } from "./types";

/**
 * The application admits one immutable format-function snapshot at startup.
 * #248 uses the statically bundled snapshot by default; #249 can replace the
 * value at this boundary after validating the native worker manifest.
 */
const FormatFrontendContext = createContext<AdmittedFormatFunctions>(
  bundledFormatFrontends,
);

export function FormatFrontendProvider({
  admitted = bundledFormatFrontends,
  children,
}: {
  admitted?: AdmittedFormatFunctions;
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
  return useContext(FormatFrontendContext);
}
