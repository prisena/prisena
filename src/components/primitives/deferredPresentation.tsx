import { Suspense, use, type ReactNode } from "react";
import { useI18n, type MessageKey } from "../../i18n";
import { Spinner } from "./Spinner";

/**
 * A presentation module fetched after the Workbench's first paint (P07).
 *
 * Declarations, admission and pending content stay synchronous; only the
 * heavy view code arrives later, shared by every mount. The loader keeps no
 * Workbench, Session, Tab or Run scope: a view that unmounts while its module
 * loads publishes nothing, and a later mount renders its own current props.
 */
export interface DeferredPresentationModule<M> {
  /** The loaded module; an already-loaded view renders synchronously. */
  peek(): M | null;
  /** The one in-flight import, or the retained failure until an explicit retry. */
  load(): Promise<M>;
  /** Starts the import without letting a failure escape the caller's chain. */
  preload(): Promise<void>;
}

/** Only an import failure is carried; the rejected value is never rendered. */
export class DeferredPresentationLoadError extends Error {
  constructor() {
    super("A deferred view module could not be loaded");
    this.name = "DeferredPresentationLoadError";
  }
}

interface RetryableModule {
  reset(): void;
}

const failedModules = new Set<RetryableModule>();

/**
 * `load` must be a literal dynamic import so the bundler emits its own chunk.
 * Wrap each call site in a pure annotation so an unselected view is dropped.
 */
export function deferredPresentationModule<M>(load: () => Promise<M>): DeferredPresentationModule<M> {
  let loaded: M | null = null;
  let pending: Promise<M> | null = null;
  const retry: RetryableModule = {
    reset() {
      pending = null;
      failedModules.delete(retry);
    },
  };
  function start(): Promise<M> {
    pending ??= load().then(
      (module) => {
        loaded = module;
        return module;
      },
      () => {
        // The failure stays until an explicit local retry: a re-render must
        // show the failure surface, not loop through repeated imports.
        failedModules.add(retry);
        throw new DeferredPresentationLoadError();
      },
    );
    return pending;
  }
  return {
    peek: () => loaded,
    load: start,
    preload: () => start().then(() => undefined, () => undefined),
  };
}

/** Called only by an explicit display retry; it reopens every failed import. */
export function retryFailedDeferredPresentations(): number {
  const failed = [...failedModules];
  for (const module of failed) module.reset();
  return failed.length;
}

export function DeferredPresentation<M>({
  module,
  pendingLabel,
  render,
}: {
  module: DeferredPresentationModule<M>;
  pendingLabel: MessageKey;
  render(module: M): ReactNode;
}) {
  const loaded = module.peek();
  if (loaded) return <>{render(loaded)}</>;
  return (
    <Suspense fallback={<DeferredPresentationPending label={pendingLabel} />}>
      <LoadedPresentation module={module} render={render} />
    </Suspense>
  );
}

function LoadedPresentation<M>({
  module,
  render,
}: {
  module: DeferredPresentationModule<M>;
  render(module: M): ReactNode;
}) {
  return <>{render(use(module.load()))}</>;
}

/** Bounded pending content: one status line, no evidence and no controls. */
export function DeferredPresentationPending({ label }: { label: MessageKey }) {
  const { t } = useI18n();
  return (
    <div className="deferred-presentation-pending" role="status" aria-live="polite" aria-busy="true">
      <Spinner />
      <span>{t(label)}</span>
    </div>
  );
}
