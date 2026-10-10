import type { ApplicationSettingsView } from "./generated/wire/types";

/** Realm-local notification from validated settings, with no native listener or timer. */
export class RefreshPolicyChanges {
  #revision = -1;
  #value: boolean | undefined;
  #application: ApplicationSettingsView["appearance"]["highRefreshRateApplication"] | undefined;
  #applicationSequence = -1;
  readonly #listeners = new Set<() => void>();

  observe(view: Pick<ApplicationSettingsView, "documentRevision" | "appearance">): void {
    if (view.documentRevision < this.#revision) return;
    const next = view.appearance.highRefreshRate.value;
    if (view.documentRevision === this.#revision && next !== this.#value) return;
    const application = view.appearance.highRefreshRateApplication;
    const sequence = view.appearance.highRefreshRateApplicationSequence;
    if (view.documentRevision === this.#revision && (sequence < this.#applicationSequence
      || (sequence === this.#applicationSequence && application !== this.#application))) return;
    // Saving changes only next launch's preference. Returning from
    // restartRequired to applied can merely undo that edit, so it is not
    // evidence of a scheduling change. A successful startup-policy retry is.
    const changed = this.#value === undefined || (application === "applied"
      && (this.#application === "failed" || this.#application === "unavailable" || this.#application === "pending"));
    this.#revision = view.documentRevision;
    this.#value = next;
    this.#application = application;
    this.#applicationSequence = sequence;
    if (changed) for (const listener of [...this.#listeners]) {
      try { listener(); } catch { /* A diagnostic subscriber cannot reject settings. */ }
    }
  }

  subscribe(listener: () => void): () => void {
    this.#listeners.add(listener);
    return () => { this.#listeners.delete(listener); };
  }

  /** The Browser Mock begins a new in-memory settings document. */
  reset(): void {
    this.#revision = -1;
    this.#value = this.#application = undefined;
    this.#applicationSequence = -1;
  }
}

export const refreshPolicyChanges = new RefreshPolicyChanges();
