/**
 * The Open admission bounds this frontend mirrors, in one place.
 *
 * `prisena_model` is authoritative: the native Window owner enforces these even
 * if the renderer submits more, and the Browser Mock is a fixture rather than a
 * second authority. What the frontend needs them for is refusing a click it
 * knows will be refused and saying so, which is worth exactly one copy — these
 * were three bare literals across the reducer and the mock, and a change to the
 * Rust constant would have left each of them answering differently.
 *
 * Keep in step with `crates/prisena-model/src/lib.rs`.
 */
export const MAX_ACTIVE_OPENS = 2;
export const MAX_WINDOW_PENDING_OPENS = 32;
