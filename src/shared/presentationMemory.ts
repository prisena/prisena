import { useCallback, useSyncExternalStore } from "react";

/**
 * Remembered presentation choices (ADR-0173): how the reader last set a view
 * control — how a picture is coloured, how far a map is zoomed, whether a
 * rail is shown — kept across restarts by the Workbench State Document.
 *
 * A choice is a short token its owner validates against its own closed set,
 * so a value this build does not know, or one a later build no longer offers,
 * falls back to the owner's default instead of reaching the view. Choices are
 * presentation only: nothing here reads a source, names a Tab or Session, or
 * changes evidence.
 *
 * A memory is scoped: the Workbench hands each surface the part it owns
 * (`workbench.…`, or a plugin's own block kind), so one owner never reads or
 * overwrites another's choices.
 */
export interface PresentationMemory {
  /** The token remembered under `name`, or `null`. */
  read(name: string): string | null;
  /** Remember `choice` under `name`, or forget it with `null`. */
  remember(name: string, choice: string | null): void;
  subscribe(listener: () => void): () => void;
}

const scopes = new WeakMap<PresentationMemory, Map<string, PresentationMemory>>();

/**
 * The part of `memory` under `scope`: `name` becomes `scope.name`. The same
 * scope of the same memory is one object, so a subscriber keeps it across
 * renders.
 */
export function scopePresentationMemory(
  memory: PresentationMemory,
  scope: string,
): PresentationMemory {
  let byScope = scopes.get(memory);
  if (byScope === undefined) {
    byScope = new Map();
    scopes.set(memory, byScope);
  }
  const known = byScope.get(scope);
  if (known !== undefined) return known;
  const scoped: PresentationMemory = Object.freeze({
    read: (name: string) => memory.read(`${scope}.${name}`),
    remember: (name: string, choice: string | null) => memory.remember(`${scope}.${name}`, choice),
    subscribe: (listener: () => void) => memory.subscribe(listener),
  });
  byScope.set(scope, scoped);
  return scoped;
}

/**
 * A memory that lives as long as the object: for a surface drawn outside the
 * Workbench, and for tests. It still answers, so its controls still work.
 */
export function createPresentationMemory(
  initial: Readonly<Record<string, string>> = {},
): PresentationMemory {
  const choices = new Map(Object.entries(initial));
  const listeners = new Set<() => void>();
  return Object.freeze({
    read: (name: string) => choices.get(name) ?? null,
    remember(name: string, choice: string | null) {
      if ((choices.get(name) ?? null) === choice) return;
      if (choice === null) choices.delete(name);
      else choices.set(name, choice);
      for (const listener of [...listeners]) listener();
    },
    subscribe(listener: () => void) {
      listeners.add(listener);
      return () => {
        listeners.delete(listener);
      };
    },
  });
}

/**
 * The memory of a surface drawn outside a Tab: it answers for the realm's
 * lifetime and keeps nothing across restarts.
 */
export const DETACHED_PRESENTATION_MEMORY: PresentationMemory = createPresentationMemory();

/** The remembered token for `name`, re-read whenever the memory changes. */
function useRememberedToken(memory: PresentationMemory, name: string): string | null {
  const read = useCallback(() => memory.read(name), [memory, name]);
  return useSyncExternalStore(memory.subscribe, read, read);
}

/**
 * One of a closed set of choices. A remembered token outside `choices` reads
 * as `fallback`; choosing remembers the token.
 */
export function usePresentationChoice<T extends string>(
  memory: PresentationMemory,
  name: string,
  choices: readonly T[],
  fallback: T,
): readonly [T, (choice: T) => void] {
  const token = useRememberedToken(memory, name);
  const value = token !== null && (choices as readonly string[]).includes(token) ? token as T : fallback;
  const choose = useCallback((choice: T) => memory.remember(name, choice), [memory, name]);
  return [value, choose] as const;
}

/** The two tokens of a remembered switch. */
export type PresentationSwitch = "on" | "off";
const SWITCH: readonly PresentationSwitch[] = ["on", "off"];

/** A remembered on/off switch. */
export function usePresentationSwitch(
  memory: PresentationMemory,
  name: string,
  fallback: boolean,
): readonly [boolean, (on: boolean) => void] {
  const [choice, choose] = usePresentationChoice(memory, name, SWITCH, fallback ? "on" : "off");
  const set = useCallback((on: boolean) => choose(on ? "on" : "off"), [choose]);
  return [choice === "on", set] as const;
}

/**
 * A remembered whole number within `[minimum, maximum]`, such as a zoom
 * percentage or a rail width. A token that is not one, or lies outside the
 * bounds, reads as `fallback`.
 */
export function usePresentationInteger(
  memory: PresentationMemory,
  name: string,
  bounds: { readonly minimum: number; readonly maximum: number },
  fallback: number,
): readonly [number, (value: number) => void] {
  const token = useRememberedToken(memory, name);
  const value = decodePresentationInteger(token, bounds) ?? fallback;
  const { minimum, maximum } = bounds;
  const set = useCallback((next: number) => {
    const rounded = Math.round(next);
    if (Number.isFinite(rounded) && rounded >= minimum && rounded <= maximum) {
      memory.remember(name, String(rounded));
    }
  }, [maximum, memory, minimum, name]);
  return [value, set] as const;
}

/** A canonical decimal integer token within the bounds, or `null`. */
export function decodePresentationInteger(
  token: string | null,
  bounds: { readonly minimum: number; readonly maximum: number },
): number | null {
  if (token === null || !/^(0|[1-9][0-9]{0,8})$/.test(token)) return null;
  const value = Number(token);
  return value >= bounds.minimum && value <= bounds.maximum ? value : null;
}
