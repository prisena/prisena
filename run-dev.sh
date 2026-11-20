#!/usr/bin/env bash

set -euo pipefail

repository_dir="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"
cd "$repository_dir"

if [[ "$(uname -s)" != "Darwin" ]]; then
  echo "Prisena's native development app requires macOS 26 or newer." >&2
  exit 1
fi

if ! command -v cargo >/dev/null 2>&1; then
  echo "Rust and Cargo are required. Install them with rustup and retry." >&2
  exit 1
fi

protoc_command="${PROTOC:-protoc}"
if ! command -v "$protoc_command" >/dev/null 2>&1 || ! "$protoc_command" --version >/dev/null; then
  echo "The Protobuf compiler is required. Install protoc (for example: brew install protobuf) and retry." >&2
  exit 1
fi

if ! command -v xcrun >/dev/null 2>&1 || ! xcrun --find actool >/dev/null 2>&1; then
  echo "Xcode 26.4 or newer is required to compile the app icon." >&2
  echo "Install Xcode and select its Developer directory with xcode-select, then retry." >&2
  exit 1
fi

# Read the pin without requiring a JavaScript runtime on a fresh checkout.
# The TypeScript check below still validates the manifest and selected binary.
required_bun_version="$(sed -nE 's/^[[:space:]]*"packageManager":[[:space:]]*"bun@([0-9]+\.[0-9]+\.[0-9]+)",?[[:space:]]*$/\1/p' package.json)"
if [[ -z "$required_bun_version" ]]; then
  echo "package.json must declare an exact Bun packageManager version." >&2
  exit 1
fi

install_pinned_bun() (
  set -euo pipefail
  case "$(uname -m)" in
    arm64) archive="bun-darwin-aarch64" ;;
    x86_64) archive="bun-darwin-x64" ;;
    *) echo "Unsupported macOS architecture for Bun: $(uname -m)" >&2; exit 1 ;;
  esac
  for tool in curl unzip; do
    if ! command -v "$tool" >/dev/null 2>&1; then
      echo "$tool is required to download bun@$required_bun_version." >&2
      exit 1
    fi
  done

  mkdir -p "$local_bun_dir/bin"
  bootstrap_dir="$(mktemp -d "$local_bun_dir/.download.XXXXXX")"
  trap 'rm -rf -- "$bootstrap_dir"' EXIT
  echo "Preparing bun@$required_bun_version in .scratch/dev-tools/..."
  curl --fail --location --retry 2 --connect-timeout 15 \
    --output "$bootstrap_dir/bun.zip" \
    "https://github.com/oven-sh/bun/releases/download/bun-v${required_bun_version}/${archive}.zip"
  unzip -p "$bootstrap_dir/bun.zip" "$archive/bun" > "$bootstrap_dir/bun"
  chmod +x "$bootstrap_dir/bun"
  if [[ "$("$bootstrap_dir/bun" --version)" != "$required_bun_version" ]]; then
    echo "The downloaded Bun does not match bun@$required_bun_version; startup stopped." >&2
    exit 1
  fi
  mv "$bootstrap_dir/bun" "$local_bun_dir/bin/bun"
)

if ! command -v bun >/dev/null 2>&1 || [[ "$(bun --version)" != "$required_bun_version" ]]; then
  local_bun_dir="$repository_dir/.scratch/dev-tools/bun-$required_bun_version"
  if [[ ! -x "$local_bun_dir/bin/bun" ]] || [[ "$("$local_bun_dir/bin/bun" --version)" != "$required_bun_version" ]]; then
    install_pinned_bun
  fi
  export PATH="$local_bun_dir/bin:$PATH"
fi

bun run scripts/check-bun-version.ts

# A rustup-managed Cargo installs the repository's pinned toolchain and its
# components on first use, without changing the user's default toolchain.
echo "Preparing the Rust toolchain selected by rust-toolchain.toml..."
if ! cargo --version; then
  echo "Rust toolchain preparation failed; resolve rustup's error above and retry." >&2
  exit 1
fi

# An existing node_modules may predate the current lockfile after a pull or
# branch switch. Bun checks freshness; never infer it from directory existence.
echo "Synchronizing frontend dependencies with bun.lock..."
if ! bun install --frozen-lockfile; then
  echo "Frontend dependency installation failed; see Bun's error above." >&2
  echo "Resolve the reported lockfile, network or filesystem error, then retry." >&2
  exit 1
fi

# Share the development selection with the Worker, Tauri hooks and Vite.
# An explicit configuration still overrides the all-format development default.
export PRISENA_BUILD_CONFIG="${PRISENA_BUILD_CONFIG-build-configs/all-formats-development.json}"

# Build the Worker for PRISENA_BUILD_CONFIG
# before the Tauri CLI starts: `tauri dev` waits only about three minutes for
# its development server, and a cold Worker compile can take longer. The
# `beforeDevCommand` repeats this build, which Cargo then finds fresh.
bun run scripts/build-worker.ts
# Run the CLI with Bun and the Host features of the same selection.
exec bun run scripts/selected-tauri.ts dev "$@"
