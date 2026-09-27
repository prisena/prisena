#!/usr/bin/env bash

set -euo pipefail

repository_dir="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"
cd "$repository_dir"

if ! command -v bun >/dev/null 2>&1; then
  echo "Bun is required. Install it from https://bun.sh and retry." >&2
  exit 1
fi

bun run scripts/check-bun-version.ts

if ! command -v cargo >/dev/null 2>&1; then
  echo "Rust and Cargo are required. Install them with rustup and retry." >&2
  exit 1
fi

if [[ ! -d node_modules ]]; then
  echo "Installing frontend dependencies..."
  if ! bun install --frozen-lockfile; then
    echo "Locked install failed: bun.lock does not match package.json dependencies." >&2
    echo "If the change was intentional, run 'bun install', commit bun.lock, and retry." >&2
    exit 1
  fi
fi

# Build the Worker for PRISENA_BUILD_CONFIG (default build-configs/default.json)
# before the Tauri CLI starts: `tauri dev` waits only about three minutes for
# its development server, and a cold Worker compile can take longer. The
# `beforeDevCommand` repeats this build, which Cargo then finds fresh.
bun run scripts/build-worker.ts
exec ./node_modules/.bin/tauri dev "$@"
