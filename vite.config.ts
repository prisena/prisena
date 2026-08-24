import { realpathSync } from "node:fs";
import { defineConfig } from "vite";
import react from "@vitejs/plugin-react";

const repositoryRoot = realpathSync(".");
const dependencyRoot = realpathSync("node_modules");

export default defineConfig({
  plugins: [react()],
  resolve: {
    dedupe: [
      "@codemirror/language",
      "@codemirror/state",
      "@codemirror/view",
    ],
  },
  clearScreen: false,
  server: {
    host: "0.0.0.0",
    allowedHosts: ["macm2.sgponte"],
    fs: {
      // Linked worktrees share the owner's dependency tree. Keep the browser
      // fixture server confined to this repository and that exact real path.
      allow: [repositoryRoot, dependencyRoot],
    },
    port: 1420,
    strictPort: true,
    watch: {
      ignored: ["**/src-tauri/**"],
    },
  },
});
