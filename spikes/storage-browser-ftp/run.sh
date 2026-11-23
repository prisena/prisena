#!/bin/sh
# One-click WP11a-0 harness: builds the spike, starts vsftpd, Pure-FTPd and
# ProFTPD on 127.0.0.1, runs the functional matrix and the performance
# passes, then removes the containers, the fixture volume and the generated
# certificates/password. Pass --remove-images to also delete the images and
# --record results/<file>.json to keep the combined result.
set -eu
cd "$(dirname "$0")"
exec python3 -I harness/run.py all "$@"
