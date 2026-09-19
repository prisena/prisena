#!/usr/bin/env bash

set -euo pipefail

prototype_dir="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"
cd "$prototype_dir"

if [[ -x "$prototype_dir/.venv/bin/python3" ]]; then
  export VIRTUAL_ENV="$prototype_dir/.venv"
  export PATH="$VIRTUAL_ENV/bin:$PATH"
fi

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
  echo "Installing prototype frontend dependencies..."
  if ! bun install --frozen-lockfile; then
    echo "Locked install failed: bun.lock does not match package.json dependencies." >&2
    echo "If the change was intentional, run 'bun install', commit bun.lock, and retry." >&2
    exit 1
  fi
fi

# The fixed Application Build Plan prepares the Worker package and helpers,
# then runs the development host against the frontend development server.
exec bun run prisena:dev -- "$@"
