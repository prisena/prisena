#!/bin/sh
# -Y 3: TLS required on control and data. -L <files>:<depth> is the listing
# limit (default 2000:5) whose MLSD truncation the harness observes.
set -eu
printf 'spike:%s\n' "$(cat /run/secrets/ftp_pass)" | chpasswd -c sha512 >/dev/null
server=pure-ftpd
if [ "${CAPTURE_NO_SIZE:-0}" = 1 ]; then server=pure-ftpd-no-size; fi
set --
# Upstream non-DEBUG parser masks PASS when -d logs commands. Opt-in only:
# WP14 exports numeric verb counts and never copies this disposable log.
if [ "${LAYOUT_TRACE:-0}" = 1 ]; then
  syslogd -O /var/log/layout.log -s 0
  set -- -d
fi
exec "$server" "$@" \
  -l unix -A -E -H \
  -Y 3 -2 /tls/server.pem,/tls/server.key \
  -p "${PASV_MIN}:${PASV_MAX}" -P 127.0.0.2 \
  -L "${LIST_LIMIT}" \
  -c 32 -C 32 \
  -S 0.0.0.0,21
