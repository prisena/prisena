#!/bin/bash
set -euo pipefail

if [[ $# -lt 2 || $# -gt 3 || (${3-} != '' && ${3-} != '--asan') ]]; then
    echo "usage: $0 MIT_INSTALL_PREFIX EXISTING_TMP_OUTPUT_DIR [--asan]" >&2
    exit 2
fi
prefix=$(cd "$1" && pwd -P)
out=$(cd "$2" && pwd -P)
source_dir=$(cd "$(dirname "$0")" && pwd -P)
case "$out" in
    /private/tmp/*) ;;
    *) echo "output directory must be under /private/tmp" >&2; exit 2 ;;
esac
if [[ "$("$prefix/bin/krb5-config" --version)" != 'Kerberos 5 release 1.22.2' ]]; then
    echo "MIT Kerberos 1.22.2 is required" >&2
    exit 2
fi
flags=()
if [[ ${3-} == '--asan' ]]; then
    flags=(-fsanitize=address,undefined -fno-omit-frame-pointer -g)
fi
cc -std=c11 -Wall -Wextra -Werror -pedantic -pthread "${flags[@]}" \
    -I"$prefix/include" -I"$source_dir" \
    "$source_dir/immutable_profile.c" "$source_dir/test_profile.c" \
    -L"$prefix/lib" -Wl,-rpath,"$prefix/lib" \
    -lkrb5 -lk5crypto -lcom_err -o "$out/test_profile"
"$out/test_profile"
