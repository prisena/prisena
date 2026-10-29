#!/bin/sh
# Seeds the shared fixture volume (mounted at /srv/ftp) and prints the
# ground-truth manifest of /srv/ftp/small as "<hex name> <type>" lines.
# Runs inside the pinned Alpine image; names may be arbitrary bytes.
set -eu
umask 022
root=/srv/ftp
mkdir -p "$root/small/subdir" "$root/n100k" "$root/n1m"

cd "$root/small"
head -c 1234 /dev/zero > regular.parquet
: > 'name with spaces.txt'
: > 'semi;colon.txt'
: > "$(printf '\344\270\255\346\226\207\345\220\215.parquet')"
: > "$(printf 'latin1-\351.bin')"
: > .hidden
: > ' leading-space.txt'
: > 'trailing-space.txt '
: > "$(printf 'new\nline.txt')"
: > "$(printf 'tab\tname.txt')"
: > secret-hidden.txt
: > "$(head -c 255 /dev/zero | tr '\000' 'l')"
: > perm-000.txt
chmod 000 perm-000.txt
ln -s subdir link-to-subdir
ln -s does-not-exist dangling-link
: > subdir/inner.txt

name_list() {
  awk -v n="$1" 'BEGIN { for (i = 0; i < n; i++) printf "part-%07d-6f1d0c2e-1b7a-4b8e-9c3d-5a1f2e3d4c5b.parquet\n", i }'
}
cd "$root/n100k"
name_list 100000 | xargs touch
cd "$root/n1m"
name_list 1000000 | xargs touch

cd "$root/small"
find . -mindepth 1 -maxdepth 1 -exec sh -c '
  for path do
    name=${path#./}
    hex=$(printf %s "$name" | od -An -v -tx1 | tr -d " \n")
    if [ -L "$path" ]; then type=symlink
    elif [ -d "$path" ]; then type=dir
    else type=file; fi
    printf "%s %s\n" "$hex" "$type"
  done' sh {} +
printf 'count n100k %s\n' "$(find "$root/n100k" -mindepth 1 -maxdepth 1 | wc -l)" >&2
printf 'count n1m %s\n' "$(find "$root/n1m" -mindepth 1 -maxdepth 1 | wc -l)" >&2
