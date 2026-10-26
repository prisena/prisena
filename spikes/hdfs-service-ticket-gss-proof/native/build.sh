#!/usr/bin/env bash
set -euo pipefail
if [[ $# -ne 2 || "$1" != /* || "$2" != /* ]]; then
  echo 'usage: build.sh ABSOLUTE_MIT_PREFIX ABSOLUTE_OWNED_OUTPUT_DIRECTORY' >&2
  exit 64
fi
proof_mit_prefix=$1
proof_output=$2
proof_source=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)
mkdir -p -- "$proof_output"
cc -std=c11 -D_DARWIN_C_SOURCE -Wall -Wextra -Werror -O2 -fPIC \
  -I"$proof_mit_prefix/include" -c "$proof_source/bridge.c" -o "$proof_output/bridge.o"
cc -dynamiclib "$proof_output/bridge.o" -L"$proof_mit_prefix/lib" \
  -Wl,-rpath,"$proof_mit_prefix/lib" -lgssapi_krb5 -lkrb5 -lk5crypto -lcom_err \
  -install_name @rpath/libprisena_service_bridge.dylib -o "$proof_output/libprisena_service_bridge.dylib"
cc -std=c11 -D_DARWIN_C_SOURCE -Wall -Wextra -Werror -O2 \
  -I"$proof_source" "$proof_source/probe.c" -L"$proof_output" \
  -Wl,-rpath,"$proof_output" -lprisena_service_bridge -o "$proof_output/bridge-probe"
shasum -a 256 "$proof_source/bridge.c" "$proof_source/bridge.h" \
  "$proof_output/libprisena_service_bridge.dylib" "$proof_output/bridge-probe" \
  > "$proof_output/identities.sha256"
