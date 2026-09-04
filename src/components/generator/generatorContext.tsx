import { createContext, useContext, type ReactNode } from "react";
import type { GeneratorController } from "../../generator/useGenerator";

/**
 * The one generation controller a Window mounts, reachable from wherever a
 * generation is drawn — the sidebar flow and any generation Tab in any Pane.
 *
 * A context rather than a prop because a Tab is rendered by the Pane, six
 * components below where the controller lives, and none of them has any
 * business knowing what a generation is.
 */
const GeneratorControllerContext = createContext<GeneratorController | null>(null);

export function GeneratorControllerProvider({
  controller,
  children,
}: {
  controller: GeneratorController;
  children: ReactNode;
}) {
  return (
    <GeneratorControllerContext.Provider value={controller}>
      {children}
    </GeneratorControllerContext.Provider>
  );
}

export function useGeneratorController(): GeneratorController {
  const value = useContext(GeneratorControllerContext);
  if (!value) throw new Error("The generation controller is unavailable");
  return value;
}
