import { realpathSync } from "node:fs";
import { describe, expect, test } from "bun:test";
import viteConfig from "../vite.config";

describe("Vite development boundary", () => {
  test("admits the exact shared dependency root used by a linked worktree", () => {
    const dependencyRoot = realpathSync(new URL("../node_modules", import.meta.url));

    expect(viteConfig.server?.fs?.allow).toContain(dependencyRoot);
    expect(viteConfig.server?.fs?.allow).toHaveLength(2);
  });
});
