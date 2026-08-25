/**
 * The commit policy behind a typed settings field.
 *
 * Settings auto-commit, so a typed value must never depend on the user
 * blurring the field: it commits on its own after a pause, and closing the
 * surface flushes whatever is still pending instead of dropping it. Keeping
 * that rule here — free of React and of the real clock — is what lets the
 * invariants be asserted directly.
 */

export interface CommitTimer {
  set(run: () => void, delayMs: number): number;
  clear(handle: number): void;
}

export const browserCommitTimer: CommitTimer = {
  set: (run, delayMs) => window.setTimeout(run, delayMs),
  clear: (handle) => window.clearTimeout(handle),
};

export class PendingCommit<T> {
  readonly #timer: CommitTimer;
  readonly #delayMs: number;
  readonly #commit: (value: T) => void;
  #scheduled: { handle: number; value: T } | null = null;

  constructor(
    commit: (value: T) => void,
    delayMs: number,
    timer: CommitTimer = browserCommitTimer,
  ) {
    this.#commit = commit;
    this.#delayMs = delayMs;
    this.#timer = timer;
  }

  get pending(): boolean {
    return this.#scheduled !== null;
  }

  /** Replaces any pending value; only the latest one ever commits. */
  schedule(value: T): void {
    this.#cancelTimer();
    const handle = this.#timer.set(() => {
      this.#scheduled = null;
      this.#commit(value);
    }, this.#delayMs);
    this.#scheduled = { handle, value };
  }

  /** Commits a pending value now. A no-op when nothing is pending. */
  flush(): void {
    const scheduled = this.#scheduled;
    if (!scheduled) return;
    this.#cancelTimer();
    this.#scheduled = null;
    this.#commit(scheduled.value);
  }

  /** Drops a pending value without committing it. */
  cancel(): void {
    this.#cancelTimer();
    this.#scheduled = null;
  }

  #cancelTimer(): void {
    if (this.#scheduled) this.#timer.clear(this.#scheduled.handle);
  }
}
