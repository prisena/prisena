#!/bin/sh
# Seeds the shared fixture volume (mounted at /srv/ftp) and prints the
# ground-truth manifest of /srv/ftp/small as "<hex name> <type>" lines on
# stdout; the /srv/ftp/skips manifest goes to stderr as "skips <hex> <type>".
# Runs inside the pinned Alpine image; names may be arbitrary bytes.
set -eu
umask 022
root=/srv/ftp
mkdir -p "$root/small/subdir" "$root/skips/subdir" "$root/n100k" "$root/n1m" "$root/locked"
# WP14: listing-only table-layout observations; no table data or copy source.
mkdir -p "$root/t/_delta_log" "$root/t/metadata" "$root/t/schema" "$root/t/.hoodie" \
  "$root/s" "$root/u/_DELTA_LOG" "$root/f"
ln -s ../t/_delta_log "$root/s/_delta_log"
: > "$root/f/_delta_log"
# WP12c finite capture fixtures: bytes are never parsed as a format. The
# servers keep the volume read-only; the isolated change helper changes
# only change.bin's mtime between the capture's two observations.
mkdir -p "$root/capture"
for name in ok change cancel; do
  head -c 1048576 /dev/zero > "$root/capture/$name.bin"
done
touch -m -t 202001010000 "$root/capture/change.bin"
if [ -f /seed-prisena-demo.parquet ]; then
  mkdir -p "$root/parquet-copy"
  cp /seed-prisena-demo.parquet "$root/parquet-copy/demo.parquet"
fi
# WP11b MLST probe: a directory the FTP user cannot search or read, with a
# child it therefore cannot stat (MLST answers 550 for the child; the
# directory itself is typed, then MLSD answers 550).
: > "$root/locked/child.txt"
chmod 000 "$root/locked"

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

# /skips: entries a server may silently omit (ProFTPD HideFiles, a dangling
# symlink) but no name that splits an MLSD line, so its end is ServerReported.
cd "$root/skips"
head -c 10 /dev/zero > visible.parquet
: > visible.txt
: > secret-hidden.txt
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
cd "$root/skips"
find . -mindepth 1 -maxdepth 1 -exec sh -c '
  for path do
    name=${path#./}
    hex=$(printf %s "$name" | od -An -v -tx1 | tr -d " \n")
    if [ -L "$path" ]; then type=symlink
    elif [ -d "$path" ]; then type=dir
    else type=file; fi
    printf "skips %s %s\n" "$hex" "$type" >&2
  done' sh {} +
printf 'count n100k %s\n' "$(find "$root/n100k" -mindepth 1 -maxdepth 1 | wc -l)" >&2
printf 'count n1m %s\n' "$(find "$root/n1m" -mindepth 1 -maxdepth 1 | wc -l)" >&2
