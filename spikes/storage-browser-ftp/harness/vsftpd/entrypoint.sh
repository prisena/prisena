#!/bin/sh
# Three vsftpd listeners: explicit FTPS (21), implicit FTPS (990) and a
# TLS-disabled listener (2121) used only to observe a refused AUTH TLS.
set -eu
printf 'spike:%s\n' "$(cat /run/secrets/ftp_pass)" | chpasswd -c sha512 >/dev/null
vsftpd /etc/vsftpd/explicit.conf &
vsftpd /etc/vsftpd/implicit.conf &
vsftpd /etc/vsftpd/plain.conf &
wait
