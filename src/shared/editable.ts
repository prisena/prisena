/**
 * A deep, editable copy's type of a readonly wire value.
 *
 * The generated wire types are readonly because a value that crossed the
 * boundary is evidence. Only code that owns a copy it built itself — the
 * Browser Mock's in-memory registry, a test fixture — edits one, and says so
 * with this type.
 */
// A homomorphic mapped type retains tuple positions and nonempty/rest bounds.
// Rebuilding an array from its element union would erase those wire constraints.
export type Editable<T> = T extends object
  ? { -readonly [Key in keyof T]: Editable<T[Key]> }
  : T;

/** A deep copy of a value its caller now owns and may edit. */
export function editableCopy<T>(value: T): Editable<T> {
  return structuredClone(value) as Editable<T>;
}
