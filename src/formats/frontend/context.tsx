import {
  createContext,
  useContext,
  useSyncExternalStore,
  type ReactNode,
} from "react";
import type { FormatCapabilityRealmState, FormatCapabilityStore } from "./store";
import { FormatFrontendError, type FormatCapabilities, type FormatProviderSelection } from "./types";

/**
 * One observable capability store per renderer realm. The value has no
 * default: format-owned presentation must mount under a realm that owns its
 * own subscription to the native directory (or the Browser Mock's).
 */
const FormatCapabilityStoreContext = createContext<FormatCapabilityStore | null>(null);

export function FormatFrontendProvider({
  store,
  children,
}: {
  store: FormatCapabilityStore;
  children: ReactNode;
}) {
  return (
    <FormatCapabilityStoreContext.Provider value={store}>
      {children}
    </FormatCapabilityStoreContext.Provider>
  );
}

export function useFormatCapabilityStore(): FormatCapabilityStore {
  const store = useContext(FormatCapabilityStoreContext);
  if (store === null) {
    throw new FormatFrontendError(
      "missingCapabilityProvider",
      "Format presentation mounted outside a capability realm",
    );
  }
  return store;
}

const FormatProviderContext = createContext<FormatProviderSelection | null>(null);

/** Bind content to its Session producer; this never selects a new provider. */
export function FormatProviderScope({ provider, children }: {
  provider?: FormatProviderSelection | null;
  children: ReactNode;
}) {
  return <FormatProviderContext.Provider value={provider ?? null}>{children}</FormatProviderContext.Provider>;
}

/** The realm's whole current directory state, for the Status Bar surface. */
export function useFormatCapabilityRealm(): FormatCapabilityRealmState {
  const store = useFormatCapabilityStore();
  return useSyncExternalStore(store.subscribe, store.getSnapshot, store.getSnapshot);
}

/** The current facade shared by every route, Tool, Outline, Query and I/O consumer. */
export function useFormatCapabilities(): FormatCapabilities {
  const capabilities = useFormatCapabilityRealm().capabilities;
  const provider = useContext(FormatProviderContext);
  return provider === null ? capabilities : capabilities.forProvider(provider);
}
