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
exec docker run --rm --network none \
  -v prisena-ftp-spike-fixtures:/srv/ftp \
  alpine:3.24@sha256:be2656061b536c1883c4034790e21d0a09c5aaaf51968b89368a3c0371ea2c9a \
  touch -m -t "$stamp" /srv/ftp/capture/change.bin
