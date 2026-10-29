#!/bin/sh
set -eu
printf 'spike:%s\n' "$(cat /run/secrets/ftp_pass)" | chpasswd -c sha512 >/dev/null
exec proftpd --nodaemon --config /etc/proftpd/spike.conf
