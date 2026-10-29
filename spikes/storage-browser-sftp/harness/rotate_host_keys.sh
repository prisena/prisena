#!/bin/sh
# Replace the main endpoint's host keys and make sshd (PID 1) re-exec with
# them. Prints the new SHA-256 fingerprints, one per line.
set -eu
cd /etc/ssh/keys
rm -f ssh_host_ed25519_key ssh_host_ed25519_key.pub \
      ssh_host_ecdsa_key ssh_host_ecdsa_key.pub \
      ssh_host_rsa_key ssh_host_rsa_key.pub
ssh-keygen -q -t ed25519 -N '' -f ssh_host_ed25519_key
ssh-keygen -q -t ecdsa -b 256 -N '' -f ssh_host_ecdsa_key
ssh-keygen -q -t rsa -b 3072 -N '' -f ssh_host_rsa_key
kill -HUP 1
sleep 1
for k in ssh_host_ed25519_key ssh_host_ecdsa_key ssh_host_rsa_key; do
    ssh-keygen -lf "$k.pub" | cut -d' ' -f2
done
