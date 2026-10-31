#!/usr/bin/env bash
# Session-long SFTP server for the WP10b owner smoke. `run.sh` is one-shot
# and removes its container, image and secrets on exit; this keeps one
# server up until `down`. It uses its own names (prisena-sftp-owner*) and a
# fixed loopback port, so it never collides with a `run.sh` run (container
# prisena-sftp-spike-<pid>, ephemeral ports).
#
#   ./serve.sh up [--port N]        build the image, generate work/, start the server, seed /data
#   ./serve.sh check                one scripted SFTP session with the unprotected test key
#   ./serve.sh rotate               replace the host keys (WP10b step 7); prints the new fingerprints
#   ./serve.sh status
#   ./serve.sh down [--remove-image]
#
# The secrets are synthetic and live in the Git-ignored work/ directory until
# `down` removes it. /data is a Docker volume, so `docker stop` / `docker start`
# keep the fixtures, the accounts and a rotated host key.
set -euo pipefail

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
WORK="$HERE/work"
NAME="prisena-sftp-owner"
IMAGE="prisena-sftp-owner:openssh-10.3p1"
VOLUME="prisena-sftp-owner-data"
# Docker Desktop ships its credential helpers beside the CLI.
export PATH="/Applications/Docker.app/Contents/Resources/bin:$PATH"
DOCKER="$(command -v docker || true)"

usage() {
    cat >&2 <<'EOF'
usage: ./serve.sh up [--port N]          build the image, generate work/, start the server, seed /data
       ./serve.sh check                  one scripted SFTP session with the unprotected test key
       ./serve.sh rotate                 replace the host keys (WP10b step 7); prints the new fingerprints
       ./serve.sh status
       ./serve.sh down [--remove-image]  remove the container, the volume and work/ (and the image)
EOF
}

require_docker() {
    if [ -z "$DOCKER" ] || ! "$DOCKER" version --format '{{.Server.Version}}' >/dev/null 2>&1; then
        echo "Docker is not available: start Docker Desktop, then retry. Nothing was changed." >&2
        exit 1
    fi
}

known_hosts() {
    local port="$1" key
    : > "$WORK/known_hosts"
    for key in ssh_host_ed25519_key ssh_host_ecdsa_key ssh_host_rsa_key; do
        printf '[127.0.0.1]:%s %s\n' "$port" \
            "$("$DOCKER" exec "$NAME" cut -d' ' -f1-2 "/etc/ssh/keys/$key.pub")" >> "$WORK/known_hosts"
    done
}

fingerprints() {
    local key
    for key in ssh_host_ed25519_key ssh_host_ecdsa_key ssh_host_rsa_key; do
        "$DOCKER" exec "$NAME" ssh-keygen -lf "/etc/ssh/keys/$key.pub" | cut -d' ' -f2,4
    done
}

up() {
    local port=2222
    while [ $# -gt 0 ]; do
        case "$1" in
            --port) port="$2"; shift ;;
            *) echo "unknown argument $1" >&2; exit 2 ;;
        esac
        shift
    done
    require_docker
    if [ -n "$("$DOCKER" ps -aq --filter "name=^/${NAME}\$")" ]; then
        echo "$NAME already exists; run ./serve.sh down first" >&2
        exit 1
    fi
    if ! python3 -I -c 'import socket, sys; socket.create_server(("127.0.0.1", int(sys.argv[1]))).close()' \
        "$port" 2>/dev/null; then
        echo "127.0.0.1:$port is in use; choose another with --port" >&2
        exit 1
    fi
    rm -rf "$WORK"
    mkdir -m 700 "$WORK"
    mkdir "$WORK/server" "$WORK/client"
    local rand
    for rand in password passphrase; do
        head -c 24 /dev/urandom | base64 | tr -d '/+=' > "$WORK/client/$rand"
    done
    cp "$WORK/client/password" "$WORK/server/password"
    ssh-keygen -q -t ed25519 -N "$(cat "$WORK/client/passphrase")" -C prisena-owner -f "$WORK/client/id_ed25519"
    ssh-keygen -q -t ed25519 -N '' -C prisena-owner-check -f "$WORK/client/id_ed25519_plain"
    ssh-keygen -q -t rsa -b 3072 -N '' -C prisena-owner -f "$WORK/client/id_rsa"
    ln -s id_ed25519 "$WORK/client/link-to-key"
    head -c 20000 /dev/urandom > "$WORK/client/over-16k"
    cat "$WORK/client/id_ed25519.pub" "$WORK/client/id_ed25519_plain.pub" > "$WORK/server/authorized_keys"
    local k
    for k in ed25519 ecdsa rsa; do
        ssh-keygen -q -t "$k" -N '' -f "$WORK/server/ssh_host_${k}_key"
    done
    ssh-keygen -q -t rsa -b 3072 -N '' -f "$WORK/server/weak_host_rsa_key"
    chmod -R go-rwx "$WORK/client"
    chmod 755 "$WORK/server"
    chmod 644 "$WORK"/server/*
    echo "$port" > "$WORK/port"

    "$DOCKER" build -q -t "$IMAGE" "$HERE/harness" >/dev/null
    "$DOCKER" volume create "$VOLUME" >/dev/null
    "$DOCKER" run -d --name "$NAME" --restart no \
        -v "$VOLUME:/data" -v "$WORK/server:/secrets:ro" \
        -p "127.0.0.1:$port:2222" "$IMAGE" >/dev/null
    local _
    for _ in $(seq 60); do
        if "$DOCKER" exec "$NAME" id browse >/dev/null 2>&1; then break; fi
        if [ "$("$DOCKER" inspect -f '{{.State.Running}}' "$NAME" 2>/dev/null)" != "true" ]; then break; fi
        sleep 0.5
    done
    if ! "$DOCKER" exec "$NAME" id browse >/dev/null 2>&1; then
        echo "the server did not start; its log ends with:" >&2
        "$DOCKER" logs --tail 30 "$NAME" >&2 || true
        echo "run ./serve.sh down before trying again" >&2
        exit 1
    fi
    if ! "$DOCKER" exec "$NAME" test -d /data/small; then
        echo "seeding /data (100,000 and 1,000,000-entry directories take a while)..." >&2
        "$DOCKER" exec "$NAME" chmod 1777 /data
        "$DOCKER" exec -u browse "$NAME" python3 /opt/harness/fixtures.py > "$WORK/fixtures.json"
    fi
    known_hosts "$port"
    local ready=0
    for _ in $(seq 60); do
        if ssh-keyscan -T 2 -p "$port" 127.0.0.1 2>/dev/null | grep -q ssh-ed25519; then ready=1; break; fi
        sleep 0.5
    done
    if [ "$ready" != 1 ]; then
        echo "sshd did not answer on 127.0.0.1:$port; see docker logs $NAME" >&2
        exit 1
    fi
    cat <<EOF
SFTP server up: host 127.0.0.1, port $port, user browse
  private key (passphrase-protected): $WORK/client/id_ed25519
  its passphrase:                     $WORK/client/passphrase
  password:                           $WORK/client/password
  for WP10b step 2:                   $WORK/client/id_rsa, link-to-key, over-16k
  server log:                         docker logs -f $NAME
Host keys (this client prefers Ed25519, so the trust panel should show the first):
$(fingerprints | sed 's/^/  /')
EOF
}

check() {
    local port
    port="$(cat "$WORK/port")"
    # No user configuration, agent, default key or known_hosts: only the
    # unprotected test key and the server's current host keys.
    local options=(-F /dev/null -o IdentityAgent=none -o IdentitiesOnly=yes -o BatchMode=yes
        -o PasswordAuthentication=no -o KbdInteractiveAuthentication=no
        -o GlobalKnownHostsFile=/dev/null -o "UserKnownHostsFile=$WORK/known_hosts"
        -o StrictHostKeyChecking=yes -o ConnectTimeout=10)
    printf 'ls -1 /data/small\nls -1 /data/lookup\n' | sftp "${options[@]}" -P "$port" \
        -i "$WORK/client/id_ed25519_plain" -b - browse@127.0.0.1
}

rotate() {
    "$DOCKER" exec "$NAME" /bin/sh /opt/harness/rotate_host_keys.sh >/dev/null
    sleep 1
    known_hosts "$(cat "$WORK/port")"
    echo "Host keys replaced; new fingerprints (Ed25519 first):"
    fingerprints | sed 's/^/  /'
}

status() {
    "$DOCKER" ps -a --filter "name=^/${NAME}\$" --format '{{.Names}}  {{.Status}}  {{.Ports}}'
    "$DOCKER" volume ls -q --filter "name=^${VOLUME}\$"
    if [ -d "$WORK" ]; then echo "work: $WORK (port $(cat "$WORK/port" 2>/dev/null || echo ?))"; fi
}

down() {
    local remove_image=0
    if [ "${1:-}" = "--remove-image" ]; then remove_image=1; fi
    "$DOCKER" rm -f -v "$NAME" >/dev/null 2>&1 || true
    "$DOCKER" volume rm -f "$VOLUME" >/dev/null 2>&1 || true
    if [ "$remove_image" = 1 ]; then
        "$DOCKER" image rm "$IMAGE" >/dev/null 2>&1 || true
    fi
    rm -rf "$WORK"
    local containers volumes
    containers="$("$DOCKER" ps -aq --filter "name=^/${NAME}\$")"
    volumes="$("$DOCKER" volume ls -q --filter "name=^${VOLUME}\$")"
    echo "leftover containers: ${containers:-none}; volumes: ${volumes:-none}; work/ removed"
}

command="${1:-}"
[ $# -gt 0 ] && shift
case "$command" in
    up) up "$@" ;;
    check) require_docker; check ;;
    rotate) require_docker; rotate ;;
    status) require_docker; status ;;
    down) require_docker; down "$@" ;;
    *) usage; exit 2 ;;
esac
