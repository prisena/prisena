#!/usr/bin/env bash
set -euo pipefail

# Audit the exact macOS application bytes that will be delivered. The current
# Tauri configuration ships only an `.app`; add a separately reviewed archive
# inventory before accepting another bundle target.

SCRIPT_DIRECTORY=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd -P)
REPOSITORY_ROOT=$(CDPATH= cd -- "$SCRIPT_DIRECTORY/../.." && pwd -P)
TAURI_CONFIG="$REPOSITORY_ROOT/src-tauri/tauri.conf.json"
PIN_FILE="$REPOSITORY_ROOT/tests/silo/pin.toml"
SENTINEL_FILE="$REPOSITORY_ROOT/crates/prisena-core/tests/fixtures/credential-sentinels.json"
AUDIT_ROOT=$(mktemp -d "${TMPDIR:-/tmp}/prisena-release-audit.XXXXXXXX")

cleanup() {
  local status=$?
  trap - EXIT INT TERM
  case "$(basename -- "$AUDIT_ROOT")" in
    prisena-release-audit.*) rm -rf -- "$AUDIT_ROOT" ;;
    *)
      echo "refusing to remove unexpected audit path: $AUDIT_ROOT" >&2
      status=1
      ;;
  esac
  exit "$status"
}
trap cleanup EXIT INT TERM

fail() {
  echo "release artifact audit failed: $*" >&2
  exit 1
}

for command in cargo codesign file jq otool plutil shasum spctl stat; do
  command -v "$command" >/dev/null 2>&1 || fail "required command is unavailable: $command"
done

[[ $(uname -s) == Darwin ]] || fail "this release audit must run in the clean macOS packaging job"
[[ $# -gt 0 ]] || fail "pass each exact delivered .app path as an argument"

if ! jq -e '
  .identifier == "app.prisena.desktop" and
  .bundle.targets == ["app"] and
  .bundle.resources == {"icons/Assets.car": "Assets.car"} and
  .bundle.icon == ["icons/AppIcon.icns"] and
  ((.bundle.externalBin // []) | length == 0)
' "$TAURI_CONFIG" >/dev/null; then
  fail "Tauri bundle inputs differ from the reviewed positive allowlist"
fi

CARGO_TREE="$AUDIT_ROOT/application-dependencies.txt"
(CDPATH= cd -- "$REPOSITORY_ROOT" && cargo tree -p prisena --locked --edges normal,build) >"$CARGO_TREE"
if grep -Eiq '(^|[[:space:]])(silo|minio|mcli|docker)([[:space:]@-]|$)' "$CARGO_TREE"; then
  fail "normal/build application dependencies contain test-service material"
fi

pin_value() {
  local key=$1
  awk -F ' = ' -v key="$key" '$1 == key { value=$2; gsub(/^"|"$/, "", value); print value; exit }' "$PIN_FILE"
}

allowed_member_kind() {
  local relative=$1
  local kind=$2
  case "$relative:$kind" in
    Contents:directory | \
    Contents/MacOS:directory | \
    Contents/Resources:directory | \
    Contents/_CodeSignature:directory | \
    Contents/Info.plist:file | \
    Contents/MacOS/prisena:file | \
    Contents/Resources/AppIcon.icns:file | \
    Contents/Resources/Assets.car:file | \
    Contents/_CodeSignature/CodeResources:file) return 0 ;;
    *) return 1 ;;
  esac
}

write_inventory() {
  local application=$1
  local destination=$2
  : >"$destination"
  while IFS= read -r member; do
    local relative=${member#"$application"/}
    [[ "$relative" != *$'\n'* && "$relative" != *$'\t'* ]] || fail "bundle member has an unsafe name"
    local kind
    if [[ -L "$member" ]]; then
      local resolved
      resolved=$(readlink "$member")
      printf 'symlink\t%s\t%s\n' "$relative" "$resolved" >>"$destination"
      fail "bundle symlinks are not in the reviewed allowlist: $relative"
    elif [[ -d "$member" ]]; then
      kind=directory
      allowed_member_kind "$relative" "$kind" || fail "unknown bundle directory: $relative"
      printf '%s\t%s\t%s\n' "$kind" "$(stat -f '%Lp' "$member")" "$relative" >>"$destination"
    elif [[ -f "$member" ]]; then
      kind=file
      allowed_member_kind "$relative" "$kind" || fail "unknown bundle file: $relative"
      local mode size digest description
      mode=$(stat -f '%Lp' "$member")
      size=$(stat -f '%z' "$member")
      digest=$(shasum -a 256 "$member" | awk '{print $1}')
      description=$(file -b "$member")
      printf '%s\t%s\t%s\t%s\t%s\t%s\n' \
        "$kind" "$mode" "$size" "$digest" "$relative" "$description" >>"$destination"
    else
      fail "bundle contains a special filesystem object: $relative"
    fi
  done < <(LC_ALL=C find -P "$application" -mindepth 1 -print | LC_ALL=C sort)
}

scan_for_test_markers() {
  local application=$1
  local -a markers=(
    "$(pin_value release_tag)"
    "$(pin_value source_commit)"
    "$(pin_value image_index_digest)"
    "$(pin_value linux_amd64_digest)"
    "$(pin_value linux_arm64_digest)"
    "$(jq -r '.fixture' "$SENTINEL_FILE")"
    "$(jq -r '.accessKeyId' "$SENTINEL_FILE")"
    "$(jq -r '.secretAccessKey' "$SENTINEL_FILE")"
    "$(jq -r '.sessionToken' "$SENTINEL_FILE")"
    "PRISENA_SILO_ENDPOINT"
    "app.prisena.silo-run"
    "prisena-demo.parquet"
    "fixture-access-key"
    "fixture-secret-key"
    "/usr/bin/silo"
    "/usr/bin/mcli"
  )
  local marker_index=0
  local marker file_path
  for marker in "${markers[@]}"; do
    marker_index=$((marker_index + 1))
    [[ -n "$marker" ]] || fail "test marker $marker_index is empty"
    while IFS= read -r file_path; do
      if LC_ALL=C grep -a -F -q -- "$marker" "$file_path"; then
        fail "test-only byte marker $marker_index appears in ${file_path#"$application"/}"
      fi
    done < <(find -P "$application" -type f -print)
  done
}

audit_application() {
  local supplied=$1
  [[ "$supplied" == *.app ]] || fail "unsupported delivery artifact; expected an exact .app: $supplied"
  [[ -d "$supplied" && ! -L "$supplied" ]] || fail "application is missing, not a directory, or a symlink: $supplied"
  local parent application
  parent=$(CDPATH= cd -- "$(dirname -- "$supplied")" && pwd -P)
  application="$parent/$(basename -- "$supplied")"

  local audit_name inventory_before inventory_after
  audit_name=$(basename -- "$application" .app)
  inventory_before="$AUDIT_ROOT/$audit_name.before"
  inventory_after="$AUDIT_ROOT/$audit_name.after"
  write_inventory "$application" "$inventory_before"

  [[ $(plutil -extract CFBundleIdentifier raw "$application/Contents/Info.plist") == app.prisena.desktop ]] \
    || fail "unexpected CFBundleIdentifier"
  [[ $(plutil -extract CFBundleExecutable raw "$application/Contents/Info.plist") == prisena ]] \
    || fail "unexpected CFBundleExecutable"
  plutil -lint "$application/Contents/Info.plist" >/dev/null

  local executable="$application/Contents/MacOS/prisena"
  [[ -x "$executable" ]] || fail "the one allowed application executable is not executable"
  file -b "$executable" | grep -q '^Mach-O ' || fail "the application executable is not Mach-O"
  while IFS= read -r dependency; do
    dependency=${dependency#${dependency%%[![:space:]]*}}
    case "$dependency" in
      /System/Library/* | /usr/lib/*) ;;
      *) fail "application has an unreviewed dynamic dependency: $dependency" ;;
    esac
  done < <(otool -L "$executable" | tail -n +2 | sed 's/ (compatibility.*$//')

  while IFS= read -r executable_resource; do
    [[ "$executable_resource" == "$executable" ]] \
      || fail "bundle contains an unexpected executable resource: ${executable_resource#"$application"/}"
  done < <(find -P "$application" -type f -perm -111 -print)

  scan_for_test_markers "$application"

  if ! codesign --verify --deep --strict --verbose=2 "$application"; then
    fail "application code signature or sealed resources are invalid"
  fi
  local signature
  signature=$(codesign -dv --verbose=4 "$application" 2>&1)
  grep -q '^Authority=' <<<"$signature" || fail "application has no distribution signing authority"
  grep -q '^TeamIdentifier=' <<<"$signature" || fail "application has no signing TeamIdentifier"
  if grep -q '^Signature=adhoc$' <<<"$signature"; then
    fail "ad-hoc signing is not a distributable signature"
  fi
  if ! spctl --assess --type execute --verbose=2 "$application"; then
    fail "Gatekeeper did not accept the exact application bytes"
  fi

  write_inventory "$application" "$inventory_after"
  cmp -s "$inventory_before" "$inventory_after" || fail "artifact bytes changed during audit"
  local audited_digest
  audited_digest=$(shasum -a 256 "$inventory_after" | awk '{print $1}')
  echo "release artifact passed: $application"
  echo "audited inventory sha256: $audited_digest"
}

for artifact in "$@"; do
  audit_application "$artifact"
done
