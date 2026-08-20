import { describe, expect, test } from "bun:test";
import { errorMessage } from "../src/shared/errors";

describe("safe error message projection", () => {
  test("preserves Error and string messages", () => {
    expect(errorMessage(new Error("Native request failed safely"))).toBe(
      "Native request failed safely",
    );
    expect(errorMessage("Native request failed safely")).toBe(
      "Native request failed safely",
    );
  });

  test("extracts only the safe message from a structured Tauri rejection", () => {
    const rejection = {
      code: "permissionDenied",
      message: "Bucket Discovery is not permitted",
      requestId: "request-7",
      secretSentinel: "must-never-be-rendered",
    };

    expect(errorMessage(rejection)).toBe(
      "Bucket Discovery is not permitted",
    );
  });

  test("does not stringify arbitrary rejection objects", () => {
    expect(errorMessage({
      code: "permissionDenied",
      secretSentinel: "must-never-be-rendered",
    })).toBe("Request failed");
    expect(errorMessage(null)).toBe("Request failed");
    expect(errorMessage(["must-never-be-rendered"])).toBe("Request failed");
  });
});
