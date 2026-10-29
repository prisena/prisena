#!/usr/bin/env bash
# One-shot WP10a-0 SFTP library spike run.
#
#   ./run.sh                 build, start the fixture, run every scenario, clean up
#   ./run.sh --keep-image    keep the built image (container and secrets are always removed)
#   ./run.sh --only list     run a single scenario group (auth|behaviors|list|cancel|channels|evil|cleanup|hostkey|systemssh)
#
# Everything secret (passwords, passphrases, private keys, host keys) is
# generated per run into a mktemp directory and deleted on exit. The container
# publishes its two sshd ports on 127.0.0.1 only and uses a tmpfs for /data.
set -euo pipefail

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
RESULTS="$HERE/results"
IMAGE="prisena-sftp-spike:openssh-10.3p1"
# Docker Desktop ships its credential helpers beside the CLI.
export PATH="/Applications/Docker.app/Contents/Resources/bin:$PATH"
DOCKER="$(command -v docker)"
KEEP_IMAGE=0
ONLY=""
while [ $# -gt 0 ]; do
    case "$1" in
        --keep-image) KEEP_IMAGE=1 ;;
        --only) ONLY="$2"; shift ;;
        *) echo "unknown argument $1" >&2; exit 2 ;;
    esac
    shift
done

WORK="$(mktemp -d "${TMPDIR:-/tmp}/prisena-sftp-spike.XXXXXX")"
CONTAINER="prisena-sftp-spike-$$"
cleanup() {
    "$DOCKER" rm -f -v "$CONTAINER" >/dev/null 2>&1 || true
    if [ "$KEEP_IMAGE" = 0 ]; then
        "$DOCKER" image rm "$IMAGE" >/dev/null 2>&1 || true
    fi
    rm -rf "$WORK"
}
trap cleanup EXIT

want() { [ -z "$ONLY" ] || [ "$ONLY" = "$1" ]; }

mkdir -p "$WORK/server" "$WORK/client" "$WORK/decoy-home/.ssh" "$RESULTS"
chmod 700 "$WORK"

# ---- generated test secrets -------------------------------------------------
rand() { head -c 24 /dev/urandom | base64 | tr -d '/+=' ; }
rand > "$WORK/client/password"
rand > "$WORK/client/passphrase"
cp "$WORK/client/password" "$WORK/server/password"
PASSPHRASE="$(cat "$WORK/client/passphrase")"
ssh-keygen -q -t ed25519 -N "$PASSPHRASE" -C prisena-spike -f "$WORK/client/id_ed25519"
ssh-keygen -q -t ecdsa -b 256 -N "$PASSPHRASE" -C prisena-spike -f "$WORK/client/id_ecdsa"
ssh-keygen -q -t rsa -b 3072 -N "$PASSPHRASE" -C prisena-spike -f "$WORK/client/id_rsa"
cat "$WORK"/client/id_*.pub > "$WORK/server/authorized_keys"
for k in ed25519 ecdsa rsa; do
    ssh-keygen -q -t "$k" -N '' -f "$WORK/server/ssh_host_${k}_key"
done
ssh-keygen -q -t rsa -b 3072 -N '' -f "$WORK/server/weak_host_rsa_key"
for k in ed25519 ecdsa rsa; do
    ssh-keygen -lf "$WORK/server/ssh_host_${k}_key.pub" | cut -d' ' -f2
done > "$WORK/client/host_fingerprints"
ssh-keygen -lf "$WORK/server/weak_host_rsa_key.pub" | cut -d' ' -f2 > "$WORK/client/weak_host_fingerprint"
chmod -R go-rwx "$WORK/client"
chmod 755 "$WORK/server"
chmod 644 "$WORK"/server/*

# ---- container ---------------------------------------------------------------
"$DOCKER" build -q -t "$IMAGE" "$HERE/harness" >/dev/null
# CAP_SYS_PTRACE lets the in-container probe (root) readlink the sftp-server
# processes' /proc/<pid>/fd entries; it grants nothing outside the container.
"$DOCKER" run -d --name "$CONTAINER" \
    --memory 6g \
    --cap-add SYS_PTRACE \
    --tmpfs /data:rw,size=1g,nr_inodes=3000000,mode=1777 \
    -v "$WORK/server:/secrets:ro" \
    -p 127.0.0.1::2222 -p 127.0.0.1::2223 \
    "$IMAGE" >/dev/null
ADDR="$("$DOCKER" port "$CONTAINER" 2222/tcp | head -n1)"
WEAK_ADDR="$("$DOCKER" port "$CONTAINER" 2223/tcp | head -n1)"
case "$ADDR" in 127.0.0.1:*) ;; *) echo "unexpected binding $ADDR" >&2; exit 1 ;; esac
case "$WEAK_ADDR" in 127.0.0.1:*) ;; *) echo "unexpected binding $WEAK_ADDR" >&2; exit 1 ;; esac
for _ in $(seq 1 60); do
    if nc -z 127.0.0.1 "${ADDR##*:}" 2>/dev/null && nc -z 127.0.0.1 "${WEAK_ADDR##*:}" 2>/dev/null; then break; fi
    sleep 0.5
done

FIXTURE_START=$(date +%s)
"$DOCKER" exec -u browse "$CONTAINER" python3 /opt/harness/fixtures.py > "$RESULTS/fixtures.json"
FIXTURE_SECONDS=$(( $(date +%s) - FIXTURE_START ))
python3 -I -c 'import json,sys; print(json.load(open(sys.argv[1]))["deepPath"])' "$RESULTS/fixtures.json" > "$WORK/client/deep_path"

# Decoys: a ~/.ssh tree that would redirect, mistrust or authenticate
# differently if any library read it, and an agent socket that counts connects.
ssh-keygen -q -t ed25519 -N '' -C decoy -f "$WORK/decoy-home/.ssh/id_ed25519"
printf 'Host *\n  HostName 192.0.2.1\n  Port 9\n  User decoy\n  IdentityFile ~/.ssh/id_ed25519\n' \
    > "$WORK/decoy-home/.ssh/config"
printf '[127.0.0.1]:%s %s\n' "${ADDR##*:}" "$(cut -d' ' -f1-2 "$WORK/decoy-home/.ssh/id_ed25519.pub")" \
    > "$WORK/decoy-home/.ssh/known_hosts"

# ---- build -------------------------------------------------------------------
( cd "$HERE" && cargo build --release --locked --quiet )
BIN="$HERE/target/release/prisena-storage-browser-sftp-spike"

export SB_ADDR="$ADDR" SB_WEAK_ADDR="$WEAK_ADDR" SB_USER=browse SB_SECRETS="$WORK/client"
export SB_CONTAINER="$CONTAINER" SB_DOCKER="$DOCKER"
# Each scenario is one process with a hard 300 s alarm. A failing or killed
# scenario is recorded beside its (possibly partial) output; the run goes on.
run() {
    local out="$1"; shift
    echo "  $out" >&2
    rm -f "$RESULTS/$out.failed.json"
    local rc=0
    perl -e 'alarm shift; exec @ARGV or die "exec: $!"' 300 "$BIN" "$@" > "$RESULTS/$out.json" || rc=$?
    if [ "$rc" -ne 0 ]; then
        echo "    exit $rc" >&2
        printf '{"scenarioExit": %d, "note": "process failed or hit the 300 s alarm"}\n' "$rc" \
            > "$RESULTS/$out.failed.json"
    fi
}

# ---- scenarios ---------------------------------------------------------------
echo "scenarios:" >&2
if want auth; then
    HOME="$WORK/decoy-home" SSH_AUTH_SOCK="$WORK/agent.sock" run auth auth
fi
if want behaviors; then
    for e in mini russh-sftp ssh2; do run "behaviors-$e" behaviors --engine "$e"; done
fi
if want list; then
    for d in d100k d1m; do
        for ra in 1 4 16; do run "list-$d-mini-ra$ra" list --engine mini --dir "/data/$d" --readahead "$ra"; done
        for ra in 1 4 16; do run "list-$d-russh-sftp-ra$ra" list --engine russh-sftp --dir "/data/$d" --readahead "$ra"; done
        run "list-$d-openssh-sftp" list --engine openssh-sftp --dir "/data/$d"
        run "list-$d-ssh2" list --engine ssh2 --dir "/data/$d"
    done
fi
if want cancel; then run cancel cancel; fi
if want channels; then run channels channels; fi
if want evil; then
    for u in evilbig evilcount evilhandle evilorder; do
        for e in mini russh-sftp openssh-sftp ssh2; do run "evil-$u-$e" evil --engine "$e" --user "$u"; done
    done
fi
if want cleanup; then run cleanup cleanup; fi
if want hostkey; then run hostkey-change hostkey-change; fi
if want systemssh; then
    # The process-based candidate (openssh crate) runs the system `ssh`. Even
    # with `-F /dev/null` it keeps ambient defaults; `-G` prints them without
    # connecting. The user's home directory is redacted to `~`.
    echo "  system-ssh-defaults" >&2
    {
        ssh -V 2>&1
        ssh -G -F /dev/null -p "${ADDR##*:}" -l browse 127.0.0.1 2>/dev/null \
            | grep -E '^(identityfile|userknownhostsfile|globalknownhostsfile|identityagent|stricthostkeychecking|batchmode|passwordauthentication|kbdinteractiveauthentication|updatehostkeys|addkeystoagent|identitiesonly|securitykeyprovider|hostkeyalgorithms) ' \
            | sed "s|$(cd ~ && pwd)|~|g"
    } > "$RESULTS/system-ssh-defaults.txt"
fi

# ---- environment record (no secrets) -------------------------------------------
python3 -I - "$RESULTS/environment.json" <<EOF
import json, sys
json.dump({
    "date": "$(date -u +%Y-%m-%dT%H:%M:%SZ)",
    "host": "$(uname -sm)",
    "macos": "$(sw_vers -productVersion 2>/dev/null || true)",
    "rustc": "$(rustc --version)",
    "docker": "$("$DOCKER" version --format '{{.Server.Version}}')",
    "image": "$IMAGE",
    "imageId": "$("$DOCKER" image inspect "$IMAGE" --format '{{.Id}}')",
    "openssh": "$("$DOCKER" exec "$CONTAINER" /usr/sbin/sshd -V 2>&1)",
    "fixtureSeconds": $FIXTURE_SECONDS,
    "bindings": ["127.0.0.1:2222->ephemeral", "127.0.0.1:2223->ephemeral"],
}, open(sys.argv[1], "w"), indent=2)
EOF
echo "results in $RESULTS" >&2
