import { describe, expect, test } from "bun:test";
import { buildNativeFrontend } from "../scripts/build-native-frontend";

describe("native frontend build gate", () => {
  test("debug iteration emits the bundle without repeating type checking", () => {
    const called: string[] = [];
    const status = buildNativeFrontend("true", (script) => {
      called.push(script);
      return script === "typecheck" ? 23 : 0;
    });
    expect(status).toBe(0);
    expect(called).toEqual(["build:bundle"]);
  });

  test.each([undefined, "false", "1", ""])(
    "release or unknown debug value %p refuses emission after a type error",
    (debug) => {
      const called: string[] = [];
      const status = buildNativeFrontend(debug, (script) => {
        called.push(script);
        return 23;
      });
      expect(status).toBe(23);
      expect(called).toEqual(["typecheck"]);
    },
  );

  test("checked emission follows type checking and propagates the bundler failure", () => {
    const called: string[] = [];
    const status = buildNativeFrontend("false", (script) => {
      called.push(script);
      return script === "build:bundle" ? 17 : 0;
    });
    expect(status).toBe(17);
    expect(called).toEqual(["typecheck", "build:bundle"]);
  });
});
