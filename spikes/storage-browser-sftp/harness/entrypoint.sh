#!/bin/sh
# Container entrypoint: create fixture accounts from the run's generated
# secrets (mounted read-only at /secrets), start syslog for sftp-server's
# INFO log, start the weak-algorithm and RSA-only sshd instances, then run
# the main sshd in front.
set -eu

S=/secrets
USERS="browse evilbig evilcount evilhandle evilorder evilskew evilstderr"

for u in $USERS; do
    adduser -D -s /bin/sh "$u"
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
    cp "$S/$k" "/etc/ssh/keys/$k"
    cp "$S/$k.pub" "/etc/ssh/keys/$k.pub"
done
chmod 600 /etc/ssh/keys/*_key

syslogd -O /var/log/messages

/usr/sbin/sshd -t -f /opt/harness/sshd_config
/usr/sbin/sshd -t -f /opt/harness/sshd_config_weak
/usr/sbin/sshd -t -f /opt/harness/sshd_config_rsa
/usr/sbin/sshd -f /opt/harness/sshd_config_weak -E /var/log/sshd-weak.log
/usr/sbin/sshd -f /opt/harness/sshd_config_rsa -E /var/log/sshd-rsa.log
exec /usr/sbin/sshd -D -e -f /opt/harness/sshd_config
