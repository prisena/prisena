/**
 * A runtime list of every member of the string union `T`, checked both ways:
 * a member missing from the list, or a value foreign to `T`, fails the type
 * check. Used where a generated wire union also needs a runtime membership
 * test.
 */
export function everyMember<T extends string>() {
  return <const Values extends readonly T[]>(
    values: Values & (Exclude<T, Values[number]> extends never ? unknown : { readonly missing: Exclude<T, Values[number]> }),
  ): Values => Object.freeze(values);
}
