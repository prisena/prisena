import { expect, test } from "bun:test";
import { editableCopy } from "../src/shared/editable";

test("editable copies retain a nonempty tuple while owning nested changes", () => {
  const original: readonly [{ readonly host: string }, ...readonly { readonly host: string }[]] = [
    { host: "nn.example" },
    { host: "dn.example" },
  ];
  const copy = editableCopy(original);
  // This assignment must compile: an ordinary array loses the first member.
  const admitted: typeof original = copy;
  copy[0].host = "other.example";
  copy.push({ host: "extra.example" });
  expect(admitted[0].host).toBe("other.example");
  expect(original[0].host).toBe("nn.example");
  expect(original).toHaveLength(2);
  expect(copy).toHaveLength(3);
});
