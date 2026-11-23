#!/bin/sh
# Container entrypoint: create fixture accounts from the run's generated
# secrets (mounted read-only at /secrets), start syslog for sftp-server's
# INFO log, start the weak-algorithm, RSA-only and rekey sshd instances, then
# run the main sshd in front. It can run again on `docker start` (serve.sh's
# session-long server): existing accounts are kept, and so are the host keys
# already in /etc/ssh/keys, so a rotated key survives a restart.
set -eu

S=/secrets
USERS="browse evilbig evilcount evilhandle evilorder evilskew"

for u in $USERS; do
    id "$u" >/dev/null 2>&1 || adduser -D -s /bin/sh "$u"
done
PW=$(cat "$S/password")
for u in $USERS; do
    printf '%s:%s\n' "$u" "$PW" | chpasswd >/dev/null
done

mkdir -p /home/browse/.ssh
cp "$S/authorized_keys" /home/browse/.ssh/authorized_keys
chown -R browse:browse /home/browse/.ssh
chmod 700 /home/browse/.ssh
chmod 600 /home/browse/.ssh/authorized_keys

mkdir -p /etc/ssh/keys
for k in ssh_host_ed25519_key ssh_host_ecdsa_key ssh_host_rsa_key weak_host_rsa_key; do
    if [ ! -f "/etc/ssh/keys/$k" ]; then
        cp "$S/$k" "/etc/ssh/keys/$k"
        cp "$S/$k.pub" "/etc/ssh/keys/$k.pub"
    fi
done
chmod 600 /etc/ssh/keys/*_key

syslogd -O /var/log/messages

/usr/sbin/sshd -t -f /opt/harness/sshd_config
/usr/sbin/sshd -t -f /opt/harness/sshd_config_weak
/usr/sbin/sshd -t -f /opt/harness/sshd_config_rsa
/usr/sbin/sshd -t -f /opt/harness/sshd_config_rekey
/usr/sbin/sshd -f /opt/harness/sshd_config_weak -E /var/log/sshd-weak.log
/usr/sbin/sshd -f /opt/harness/sshd_config_rsa -E /var/log/sshd-rsa.log
/usr/sbin/sshd -f /opt/harness/sshd_config_rekey -E /var/log/sshd-rekey.log
main_config=/opt/harness/sshd_config
if [ "${SB_LAYOUT_TRACE:-0}" = 1 ]; then
    sed 's/sftp-server -l INFO /sftp-server -l DEBUG3 /' "$main_config" > /run/sshd-layout.conf
    main_config=/run/sshd-layout.conf
fi
exec /usr/sbin/sshd -D -e -f "$main_config"
