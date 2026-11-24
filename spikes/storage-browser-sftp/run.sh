#!/usr/bin/env bash
# One-shot SFTP harness run: the WP10a-0 library spike, or (--driver) the
# formal WP10a Driver in prisena-core against the same disposable fixture.
#
#   ./run.sh                 build, start the fixture, run every prototype scenario, clean up
#   ./run.sh --keep-image    keep the built image (container and secrets are always removed)
#   ./run.sh --only list     run a single scenario group (auth|behaviors|list|cancel|channels|evil|cleanup|hostkey|systemssh;
#                            --driver also: capture, the WP12b captured-copy scenarios)
#   ./run.sh --lane-b        prototype lane B only (owned codec over russh): no
#                            russh-sftp/openssh-sftp-client/ssh2 build or scenarios;
#                            used to re-test a russh version (WP10a)
#   ./run.sh --driver --only layout  WP14 finite marker/request-count cases
#   ./run.sh --storage-access  exercise the current Host SFTP backend and Explorer
#   --debug-harness          layout protocol correctness only; default remains release
#   ./run.sh --driver        drive the formal Driver instead: release-build the
#                            prisena-core unit-test binary and run its ignored
#                            `driver::sftp::harness` scenarios, one process each,
#                            into results/driver/ (groups as for --only)
#   ./run.sh --results DIR   write JSON into DIR (relative to results/, or absolute)
#   ./run.sh --driver --fail-check --results DIR
#                            self-test of the failure path: every driver scenario
#                            adds one failing check, so the run must exit 1
#
# Everything secret (passwords, passphrases, private keys, host keys) is
# generated per run into a mktemp directory and deleted on exit. The container
# publishes its sshd ports on 127.0.0.1 only and uses a tmpfs for /data.
set -euo pipefail

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
if [[ -n "${CARGO_TARGET_DIR:-}" && "$CARGO_TARGET_DIR" != /* ]]; then
    export CARGO_TARGET_DIR="$(pwd -P)/$CARGO_TARGET_DIR"
fi
RESULTS=""
IMAGE="prisena-sftp-spike:openssh-10.3p1"
FIXTURE_RUN_ID="${PRISENA_FTP_FIXTURE_RUN_ID:-}"
if [ -n "$FIXTURE_RUN_ID" ]; then
    if [[ ! "$FIXTURE_RUN_ID" =~ ^[a-z0-9][a-z0-9-]{0,23}$ ]]; then
        echo "invalid PRISENA_FTP_FIXTURE_RUN_ID" >&2
        exit 2
    fi
    IMAGE="$IMAGE-$FIXTURE_RUN_ID"
fi
# Docker Desktop ships its credential helpers beside the CLI.
export PATH="/Applications/Docker.app/Contents/Resources/bin:$PATH"
DOCKER="$(command -v docker)"
KEEP_IMAGE=0
ONLY=""
DRIVER=0
STORAGE_ACCESS=0
FAIL_CHECK=0
DEBUG_HARNESS=0
DRIVER_PROFILE=release
DRIVER_PROFILE_ARGS=(--release)
DRIVER_BINARY_SHA=""
ENGINES="mini russh-sftp openssh-sftp ssh2"
CARGO_FEATURES=()
while [ $# -gt 0 ]; do
    case "$1" in
        --keep-image) KEEP_IMAGE=1 ;;
        --only) ONLY="$2"; shift ;;
        --lane-b) ENGINES="mini"; CARGO_FEATURES=(--no-default-features) ;;
        --driver) DRIVER=1 ;;
        --storage-access) STORAGE_ACCESS=1 ;;
        --debug-harness) DEBUG_HARNESS=1 ;;
        --fail-check) FAIL_CHECK=1 ;;
        --results)
            case "$2" in
                /*) RESULTS="$2" ;;
                *) RESULTS="$HERE/results/$2" ;;
            esac
            shift ;;
        *) echo "unknown argument $1" >&2; exit 2 ;;
    esac
    shift
done
if [ -z "$RESULTS" ]; then
    if [ "$DRIVER" = 1 ]; then RESULTS="$HERE/results/driver"; else RESULTS="$HERE/results"; fi
fi
if [ "$DEBUG_HARNESS" = 1 ]; then
    if [ "$DRIVER" != 1 ] || [ "$ONLY" != layout ]; then
        echo "--debug-harness is only for --driver --only layout protocol checks" >&2
        exit 2
    fi
    DRIVER_PROFILE=debug
    DRIVER_PROFILE_ARGS=()
fi
# WP13-M mode is explicit and can only drive the listing measurement group.
LIST_MODE="${SB_LIST_MODE:-complete}"
case "$LIST_MODE" in complete|production-slice) ;; *) echo "invalid SB_LIST_MODE" >&2; exit 2 ;; esac
if [ "$LIST_MODE" = production-slice ] && { [ "$DRIVER" != 1 ] || [ "$ONLY" != list ]; }; then
    echo "SB_LIST_MODE=production-slice requires --driver --only list" >&2
    exit 2
fi
if [ "$STORAGE_ACCESS" = 1 ] && { [ "$DRIVER" = 1 ] || [ -n "$ONLY" ]; }; then
    echo "--storage-access is a separate harness selection" >&2
    exit 2
fi
has_engine() { case " $ENGINES " in *" $1 "*) return 0 ;; *) return 1 ;; esac; }

RUN_OWNER="$(python3 -I -c 'import secrets; print(secrets.token_hex(16))')"
RUN_LABEL="org.prisena.sftp-fixture.owner=$RUN_OWNER"
IMAGE_LABEL=()
if [ "$KEEP_IMAGE" = 0 ]; then
    IMAGE="$IMAGE-$RUN_OWNER"
    IMAGE_LABEL=(--label "$RUN_LABEL")
fi
WORK="$(mktemp -d "${TMPDIR:-/tmp}/prisena-sftp-spike.XXXXXX")"
CONTAINER="prisena-sftp-spike${FIXTURE_RUN_ID:+-$FIXTURE_RUN_ID}-$RUN_OWNER"
. "$HERE/harness/cleanup.sh"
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
# 128 bcrypt rounds (the Driver's admitted maximum, about 0.9 s to decrypt):
# the driver auth scenario stops an authentication while this key decrypts.
ssh-keygen -q -t ed25519 -a 128 -N "$PASSPHRASE" -C prisena-spike -f "$WORK/client/id_ed25519_slow"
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
"$DOCKER" build -q ${IMAGE_LABEL[@]+"${IMAGE_LABEL[@]}"} -t "$IMAGE" "$HERE/harness" >/dev/null
# CAP_SYS_PTRACE lets the in-container probe (root) readlink the sftp-server
# processes' /proc/<pid>/fd entries; CAP_NET_ADMIN (driver runs only) lets
# `tc` add netem delay to the container's own interface. Neither reaches
# outside the container.
EXTRA_CAPS=()
if [ "$DRIVER" = 1 ]; then EXTRA_CAPS=(--cap-add NET_ADMIN); fi
if [ "$ONLY" = layout ]; then EXTRA_CAPS+=(--env SB_LAYOUT_TRACE=1); fi
CONTAINER_ID="$("$DOCKER" run -d --name "$CONTAINER" --label "$RUN_LABEL" \
    --memory 6g \
    --cap-add SYS_PTRACE ${EXTRA_CAPS[@]+"${EXTRA_CAPS[@]}"} \
    --tmpfs /data:rw,size=1g,nr_inodes=3000000,mode=1777 \
    -v "$WORK/server:/secrets:ro" \
    -p 127.0.0.1::2222 -p 127.0.0.1::2223 -p 127.0.0.1::2224 -p 127.0.0.1::2225 \
    "$IMAGE")"
ADDR="$("$DOCKER" port "$CONTAINER_ID" 2222/tcp | head -n1)"
WEAK_ADDR="$("$DOCKER" port "$CONTAINER_ID" 2223/tcp | head -n1)"
RSA_ADDR="$("$DOCKER" port "$CONTAINER_ID" 2224/tcp | head -n1)"
REKEY_ADDR="$("$DOCKER" port "$CONTAINER_ID" 2225/tcp | head -n1)"
for binding in "$ADDR" "$WEAK_ADDR" "$RSA_ADDR" "$REKEY_ADDR"; do
    if [[ ! "$binding" =~ ^127\.0\.0\.1:[0-9]+$ ]]; then
        echo "unexpected fixture binding $binding" >&2
        exit 1
    fi
done
for _ in $(seq 1 60); do
    if nc -z 127.0.0.1 "${ADDR##*:}" 2>/dev/null && nc -z 127.0.0.1 "${WEAK_ADDR##*:}" 2>/dev/null \
        && nc -z 127.0.0.1 "${RSA_ADDR##*:}" 2>/dev/null \
        && nc -z 127.0.0.1 "${REKEY_ADDR##*:}" 2>/dev/null; then break; fi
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

export SB_ADDR="$ADDR" SB_WEAK_ADDR="$WEAK_ADDR" SB_RSA_ADDR="$RSA_ADDR" SB_REKEY_ADDR="$REKEY_ADDR"
export SB_USER=browse SB_SECRETS="$WORK/client"
export SB_CONTAINER="$CONTAINER" SB_DOCKER="$DOCKER"

if [ "$STORAGE_ACCESS" = 1 ]; then
    DRIVER_PROFILE=debug
    REPO="$(cd "$HERE/../.." && pwd)"
    "$DOCKER" exec -u browse "$CONTAINER" mkdir /data/capture
    "$DOCKER" exec -i -u browse "$CONTAINER" sh -c 'cat > /data/capture/demo.parquet' \
        < "$REPO/test-data/prisena-demo.parquet"
    "$DOCKER" exec -u browse "$CONTAINER" python3 -c '
from pathlib import Path
base = Path("/data/capture")
payload = bytes(range(251)) * 6500
for name in ("large.bin", "changed.bin"):
    (base / name).write_bytes(payload)
with (base / "oversize.bin").open("wb") as file:
    file.truncate(512 * 1024 * 1024 + 1)
'
    (cd "$REPO" && cargo test -p prisena-storage-access --locked --features sftp \
        sftp::tests::stock_openssh_directory_operations_pin_trust_and_count_connection_attempts \
        -- --ignored --exact --nocapture) > "$RESULTS/storage-access.log" 2>&1
    if ! grep -q 'test result: ok. 1 passed; 0 failed' "$RESULTS/storage-access.log"; then
        echo "the Storage Access fixture test did not run" >&2
        exit 1
    fi
    (cd "$REPO" && cargo test -p prisena-core --locked --features sftp \
        workspace_browser::application::sftp_source::tests::sftp_mount_requires_confirmed_trust_and_browses_raw_names \
        -- --ignored --exact --nocapture) > "$RESULTS/sftp-explorer.log" 2>&1
    if ! grep -q 'test result: ok. 1 passed; 0 failed' "$RESULTS/sftp-explorer.log"; then
        echo "the SFTP Explorer fixture test did not run" >&2
        exit 1
    fi
    (cd "$REPO" && cargo test -p prisena-core --locked --features sftp \
        captured_copy::stock::stock_openssh_captures_and_fences_the_exact_file \
        -- --ignored --exact --nocapture) > "$RESULTS/sftp-capture.log" 2>&1
    if ! grep -q 'test result: ok. 1 passed; 0 failed' "$RESULTS/sftp-capture.log"; then
        echo "the SFTP captured-copy fixture test did not run" >&2
        exit 1
    fi
    DRIVER_COMMIT="$(cd "$REPO" && git rev-parse HEAD)"
    DRIVER_DIRTY="$(cd "$REPO" && git status --porcelain -- crates/prisena-storage-access crates/prisena-core Cargo.lock | wc -l | tr -d ' ')"
elif [ "$DRIVER" = 1 ]; then
    # ---- formal Driver (prisena-core, release unit-test binary) --------------
    REPO="$(cd "$HERE/../.." && pwd)"
    TEST_BIN="$(cd "$REPO" && cargo test -p prisena-core ${DRIVER_PROFILE_ARGS[@]+"${DRIVER_PROFILE_ARGS[@]}"} --locked --no-run --message-format=json 2>/dev/null \
        | python3 -I -c 'import json, sys
for line in sys.stdin:
    try:
        message = json.loads(line)
    except ValueError:
        continue
    if message.get("reason") == "compiler-artifact" and message.get("target", {}).get("name") == "prisena_core" \
            and message.get("profile", {}).get("test") and message.get("executable"):
        print(message["executable"])')"
    [ -x "$TEST_BIN" ] || { echo "prisena-core test binary not built" >&2; exit 1; }
    DRIVER_BINARY_SHA="$(shasum -a 256 "$TEST_BIN" | cut -d' ' -f1)"
    # One process per scenario (its own peak RSS) with a hard 600 s alarm. A
    # scenario fails when its process fails (each one asserts its semantic
    # checks after printing them) or its result cannot be read; the run goes
    # on, records every result and exits 1 at the end.
    DRIVER_FAILED=""
    driver_run() {
        local out="$1" test="$2"; shift 2
        echo "  driver/$out" >&2
        local rc=0 parsed=0
        env SB_FAIL_CHECK="$FAIL_CHECK" "$@" perl -e 'alarm shift; exec @ARGV or die "exec: $!"' 600 \
            /usr/bin/time -l "$TEST_BIN" --ignored --exact "workspace_browser::driver::sftp::harness::$test" \
            --nocapture --test-threads=1 > "$WORK/$out.log" 2> "$WORK/$out.err" || rc=$?
        python3 -I "$HERE/driver_result.py" "$WORK/$out.log" "$WORK/$out.err" "$rc" > "$RESULTS/$out.json" || parsed=$?
        if [ "$rc" -ne 0 ] || [ "$parsed" -ne 0 ]; then
            echo "    FAILED (process exit $rc, result check $parsed)" >&2
            DRIVER_FAILED="$DRIVER_FAILED $out"
        fi
    }
    # Server-egress netem delay for the capture measurements: applied with
    # `tc qdisc replace`, then read back; prints the qdisc in effect and
    # returns non-zero when it is not exactly the delay asked for (0: no
    # netem qdisc at all).
    netem_apply() {
        local delay="$1" qdisc
        if [ "$delay" = 0 ]; then
            "$DOCKER" exec "$CONTAINER" tc qdisc del dev eth0 root >/dev/null 2>&1 || true
        elif ! "$DOCKER" exec "$CONTAINER" tc qdisc replace dev eth0 root netem delay "${delay}ms" >/dev/null 2>&1; then
            return 1
        fi
        qdisc="$("$DOCKER" exec "$CONTAINER" tc qdisc show dev eth0 2>/dev/null)" || return 1
        if [ "$delay" = 0 ]; then
            case "$qdisc" in *netem*) return 1 ;; esac
        else
            case "$qdisc" in *netem*" delay ${delay}ms"*) ;; *) return 1 ;; esac
        fi
        printf '%s\n' "$qdisc"
    }
    netem_clear() {
        "$DOCKER" exec "$CONTAINER" tc qdisc del dev eth0 root >/dev/null 2>&1 || true
        netem_apply 0 >/dev/null
    }
    # A scenario that could not run as specified: recorded with passed: false
    # and counted as a failure of the run.
    unavailable() {
        local out="$1" reason="$2"
        printf '{"scenario": "%s", "passed": false, "unavailable": %s}\n' "$out" \
            "$(python3 -I -c 'import json,sys; print(json.dumps(sys.argv[1]))' "$reason")" > "$RESULTS/$out.json"
        echo "  driver/$out UNAVAILABLE ($reason)" >&2
        DRIVER_FAILED="$DRIVER_FAILED $out"
    }
    echo "driver scenarios:" >&2
    driver_run baseline harness_baseline
    if want auth; then
        driver_run auth harness_auth HOME="$WORK/decoy-home" SSH_AUTH_SOCK="$WORK/agent.sock"
    fi
    if want behaviors; then driver_run behaviors harness_behaviors; fi
    if [ "$ONLY" = layout ]; then driver_run layout harness_layout; fi
    if want list; then
        # Server-egress delay only. Read-back is mandatory; missing/foreign
        # qdisc state is a failed run, never evidence of the requested RTT.
        list_dirs="d100k d1m"; list_read_aheads="1 4 8"
        if [ "$LIST_MODE" = production-slice ]; then list_dirs=d1m; list_read_aheads=4; fi
        for netem in ${SB_LIST_NETEM_MS:-0}; do
            suffix=""
            if [ "$netem" != 0 ]; then suffix="-netem${netem}"; fi
            if [ "$LIST_MODE" = production-slice ]; then suffix="-production-slice$suffix"; fi
            if ! netem_apply "$netem" > "$RESULTS/netem${netem}.qdisc.txt"; then
                unavailable "list$suffix" "netem could not be applied and read back"
                continue
            fi
            for d in ${SB_LIST_DIRS:-$list_dirs}; do
                for ra in ${SB_LIST_READAHEADS:-$list_read_aheads}; do
                    driver_run "list-$d-ra$ra$suffix" harness_list SB_DIR="/data/$d" SB_READAHEAD="$ra" SB_LIST_MODE="$LIST_MODE"
                done
            done
            netem_clear || unavailable "list-netem-clear$suffix" "netem could not be removed and read back"
        done
    fi
    if want evil; then
        for u in evilbig evilcount evilhandle evilorder evilskew; do
            driver_run "evil-$u" harness_evil SB_EVIL_USER="$u"
        done
    fi
    if want cancel; then
        # Slow network: netem delay on the server's egress (25 ms per reply).
        NETEM="unavailable"
        if "$DOCKER" exec "$CONTAINER" tc qdisc add dev eth0 root netem delay 25ms >/dev/null 2>&1; then
            NETEM="$("$DOCKER" exec "$CONTAINER" tc qdisc show dev eth0)"
        fi
        driver_run cancel-slow harness_cancel SB_CANCEL_MODE=slow
        "$DOCKER" exec "$CONTAINER" tc qdisc del dev eth0 root >/dev/null 2>&1 || true
        printf '{"netem": %s}\n' "$(python3 -I -c 'import json,sys; print(json.dumps(sys.argv[1]))' "$NETEM")" \
            > "$RESULTS/cancel-slow.netem.json"
        for mode in exhausted stalled tight-bytes tight-deadline; do
            driver_run "cancel-$mode" harness_cancel SB_CANCEL_MODE="$mode"
        done
    fi
    if want cleanup; then driver_run cleanup harness_cleanup; fi
    if want channels; then driver_run channels harness_channels; fi
    if want capture; then
        # WP12b captured copies (ADR-0242). The scenarios create their files
        # under /data/capture; the port-2225 sshd re-keys after 1 MiB.
        driver_run capture-ok harness_capture_ok
        for change in append truncate touch rename rewrite-restore; do
            driver_run "capture-change-$change" harness_capture_change SB_CHANGE="$change"
        done
        # A delay scenario runs only once its netem qdisc is applied and read
        # back; otherwise it is recorded as unavailable (passed: false) and
        # the run fails. The scenarios also read the qdisc themselves.
        if netem_apply 25 >/dev/null; then
            driver_run capture-cancel-slow harness_capture_cancel SB_CANCEL_MODE=slow SB_NETEM_MS=25
        else
            unavailable capture-cancel-slow "netem delay 25ms could not be applied or read back"
        fi
        netem_clear || unavailable capture-netem-clear "netem could not be removed"
        driver_run capture-cancel-stalled harness_capture_cancel SB_CANCEL_MODE=stalled
        driver_run capture-rekey harness_capture_rekey
        # M2 (part): one 96 MiB copy per in-flight count under server-egress
        # netem delay (0 is no netem qdisc).
        for delay in 0 25 50; do
            if netem_apply "$delay" >/dev/null; then
                for inflight in 8 16 32 64; do
                    driver_run "capture-throughput-${delay}ms-if${inflight}" harness_capture_throughput \
                        SB_INFLIGHT="$inflight" SB_NETEM_MS="$delay"
                done
            else
                for inflight in 8 16 32 64; do
                    unavailable "capture-throughput-${delay}ms-if${inflight}" \
                        "netem delay ${delay}ms could not be applied or read back"
                done
            fi
        done
        netem_clear || unavailable capture-netem-clear "netem could not be removed"
    fi
    if want hostkey; then driver_run hostkey-change harness_hostkey_change; fi
    DRIVER_COMMIT="$(cd "$REPO" && git rev-parse HEAD)"
    DRIVER_DIRTY="$(cd "$REPO" && git status --porcelain -- crates/prisena-core Cargo.toml Cargo.lock | wc -l | tr -d ' ')"
else
    # ---- prototype (spike crate) -----------------------------------------------
    ( cd "$HERE" && cargo build --release --locked --quiet ${CARGO_FEATURES[@]+"${CARGO_FEATURES[@]}"} )
    BIN="${CARGO_TARGET_DIR:-$HERE/target}/release/prisena-storage-browser-sftp-spike"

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
            PROTOTYPE_FAILED="${PROTOTYPE_FAILED:-} $out"
            printf '{"scenarioExit": %d, "note": "process failed or hit the 300 s alarm"}\n' "$rc" \
                > "$RESULTS/$out.failed.json"
        fi
    }

    echo "scenarios:" >&2
    if want auth; then
        HOME="$WORK/decoy-home" SSH_AUTH_SOCK="$WORK/agent.sock" run auth auth
    fi
    if want behaviors; then
        for e in mini russh-sftp ssh2; do
            if has_engine "$e"; then run "behaviors-$e" behaviors --engine "$e"; fi
        done
    fi
    if want list; then
        for d in d100k d1m; do
            for ra in 1 4 16; do run "list-$d-mini-ra$ra" list --engine mini --dir "/data/$d" --readahead "$ra"; done
            if has_engine russh-sftp; then
                for ra in 1 4 16; do run "list-$d-russh-sftp-ra$ra" list --engine russh-sftp --dir "/data/$d" --readahead "$ra"; done
            fi
            if has_engine openssh-sftp; then run "list-$d-openssh-sftp" list --engine openssh-sftp --dir "/data/$d"; fi
            if has_engine ssh2; then run "list-$d-ssh2" list --engine ssh2 --dir "/data/$d"; fi
        done
    fi
    if want cancel; then run cancel cancel; fi
    if want channels; then run channels channels; fi
    if want evil; then
        for u in evilbig evilcount evilhandle evilorder; do
            for e in mini russh-sftp openssh-sftp ssh2; do
                if has_engine "$e"; then run "evil-$u-$e" evil --engine "$e" --user "$u"; fi
            done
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
    DRIVER_COMMIT=""
    DRIVER_DIRTY=""
fi

# ---- environment record (no secrets) -------------------------------------------
python3 -I - "$RESULTS/environment.json" <<EOF
import hashlib, json, pathlib, sys
spike = pathlib.Path("$HERE")
root = spike.parents[1]
paths = [spike / name for name in ("Cargo.toml", "Cargo.lock", "run.sh")]
paths += list((spike / "src").rglob("*.rs"))
paths += [path for path in (spike / "harness").rglob("*")
    if path.is_file() and "__pycache__" not in path.parts]
if "$DRIVER" == "1":
    paths += list((root / "crates/prisena-core/src/workspace_browser").rglob("*.rs"))
    paths += [root / p for p in ["Cargo.toml", "Cargo.lock", "crates/prisena-core/src/workspace_root.rs",
        "crates/prisena-format-plugin-host/src/recognition.rs", "src-tauri/src/format_plugin_runtime.rs"]]
if "$STORAGE_ACCESS" == "1":
    paths += list((root / "crates/prisena-storage-access/src").rglob("*.rs"))
    paths += list((root / "crates/prisena-core/src").rglob("*.rs"))
    paths += [root / p for p in ("Cargo.lock", "crates/prisena-storage-access/Cargo.toml",
        "crates/prisena-core/Cargo.toml")]
base = root if "$DRIVER" == "1" or "$STORAGE_ACCESS" == "1" else spike
json.dump({
    "date": "$(date -u +%Y-%m-%dT%H:%M:%SZ)",
    "host": "$(uname -sm)",
    "macos": "$(sw_vers -productVersion 2>/dev/null || true)",
    "rustc": "$(rustc --version)",
    "docker": "$("$DOCKER" version --format '{{.Server.Version}}')",
    "image": "$IMAGE",
    "containerId": "$CONTAINER_ID",
    "imageId": "$("$DOCKER" inspect "$CONTAINER_ID" --format '{{.Image}}')",
    "openssh": "$("$DOCKER" exec "$CONTAINER" /usr/sbin/sshd -V 2>&1)",
    "fixtureSeconds": $FIXTURE_SECONDS,
    "bindings": {"2222/tcp": "$ADDR", "2223/tcp": "$WEAK_ADDR", "2224/tcp": "$RSA_ADDR", "2225/tcp": "$REKEY_ADDR"},
    "driverCommit": "$DRIVER_COMMIT",
    "driverProfile": "$DRIVER_PROFILE",
    "driverBinarySha256": "$DRIVER_BINARY_SHA",
    "sourceSha256": {str(p.relative_to(base)): hashlib.sha256(p.read_bytes()).hexdigest() for p in sorted(paths)},
    "driverUncommittedPaths": "$DRIVER_DIRTY",
}, open(sys.argv[1], "w"), indent=2)
EOF
echo "results in $RESULTS" >&2
if [ -n "${DRIVER_FAILED:-}" ]; then
    echo "failed driver scenarios:$DRIVER_FAILED" >&2
    exit 1
fi
if [ -n "${PROTOTYPE_FAILED:-}" ]; then
    echo "failed prototype scenarios:$PROTOTYPE_FAILED" >&2
    exit 1
fi
