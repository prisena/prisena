#!/bin/sh
# WP12c container fixture helper, invoked only by the ignored harness.
# All FTP listeners retain their read-only volume; no credential is needed
# here. Fixed fixture only, with no arbitrary path or shell argument.
set -eu
case "${1:-}" in
  reset) stamp=202001010000 ;;
  change) stamp=203001010000 ;;
  *) exit 2 ;;
esac
volume="${PRISENA_FTP_HARNESS_VOLUME:?fixture volume is required}"
owner="${PRISENA_FTP_HARNESS_OWNER:?fixture owner is required}"
case "$volume" in
  *[!a-z0-9-]*) exit 2 ;;
  prisena-ftp-spike-fixtures|prisena-ftp-spike-*-fixtures) ;;
  *) exit 2 ;;
esac
case "$owner" in *[!0-9a-f]*) exit 2 ;; esac
[ "${#owner}" -eq 32 ]
label=org.prisena.ftps-fixture.owner
actual="$(docker volume inspect --format '{{index .Labels "org.prisena.ftps-fixture.owner"}}' "$volume")"
if [ "$actual" != "$owner" ]; then
    echo "capture fixture volume belongs to a different run" >&2
    exit 1
fi
exec docker run --rm --network none --label "$label=$owner" \
  -v "$volume:/srv/ftp" \
  alpine:3.24@sha256:be2656061b536c1883c4034790e21d0a09c5aaaf51968b89368a3c0371ea2c9a \
  touch -m -t "$stamp" /srv/ftp/capture/change.bin
