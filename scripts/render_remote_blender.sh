#!/usr/bin/env bash
set -euo pipefail

# Render a Blender file on the configured Linux host and download the result.
#
# Usage:
#   scripts/render_remote_blender.sh [blend-file] [preview|final|both]
#
# With no blend-file argument, the newest .blend in .scratch/icon-blender is used.

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT_DIR="$(cd "$SCRIPT_DIR/.." && pwd)"

REMOTE_HOST="${REMOTE_HOST:-xunixhuang@192.168.0.119}"
REMOTE_BLENDER="${REMOTE_BLENDER:-/data/project/blender-5.2.0-linux-x64/blender}"
OUTPUT_DIR="${RENDER_OUTPUT_DIR:-$ROOT_DIR/.scratch/icon-blender/remote-renders}"
PREVIEW_RESOLUTION="${REMOTE_PREVIEW_RESOLUTION:-256}"
PREVIEW_SAMPLES="${REMOTE_PREVIEW_SAMPLES:-24}"
FINAL_SAMPLES="${REMOTE_FINAL_SAMPLES:-128}"
RENDER_DEVICE="${REMOTE_RENDER_DEVICE:-GPU}"

blend_arg="${1:-}"
mode="${2:-both}"

if [[ "$blend_arg" == "preview" || "$blend_arg" == "final" || "$blend_arg" == "both" ]]; then
  mode="$blend_arg"
  blend_arg=""
fi

case "$mode" in
  preview|final|both) ;;
  *)
    echo "usage: $0 [blend-file] [preview|final|both]" >&2
    exit 2
    ;;
esac

if [[ -n "$blend_arg" ]]; then
  blend_file="$blend_arg"
else
  blend_file=""
  while IFS= read -r candidate; do
    if [[ -z "$blend_file" || "$candidate" -nt "$blend_file" ]]; then
      blend_file="$candidate"
    fi
  done < <(find "$ROOT_DIR/.scratch/icon-blender" -maxdepth 1 -type f -name '*.blend' -print)
fi

if [[ -z "$blend_file" || ! -f "$blend_file" ]]; then
  echo "No Blender file found. Pass a .blend path explicitly." >&2
  exit 1
fi

if [[ "$blend_file" != /* ]]; then
  blend_file="$ROOT_DIR/$blend_file"
fi

mkdir -p "$OUTPUT_DIR"
stem="$(basename "$blend_file" .blend)"
job_id="prisena-remote-$(date +%Y%m%d-%H%M%S)-$$"
remote_dir="/tmp/$job_id"
remote_blend="$remote_dir/scene.blend"
remote_script="$remote_dir/render_scene.py"

preview_remote="$remote_dir/preview.png"
final_remote="$remote_dir/final.png"
preview_local="$OUTPUT_DIR/${stem}-remote-preview.png"
final_local="$OUTPUT_DIR/${stem}-remote-final.png"

cleanup() {
  ssh -o BatchMode=yes -o ConnectTimeout=10 "$REMOTE_HOST" \
    "rm -f $remote_blend $remote_script $preview_remote $final_remote; rmdir $remote_dir" \
    >/dev/null 2>&1 || true
}
trap cleanup EXIT

echo "Remote Blender: $REMOTE_HOST:$REMOTE_BLENDER"
echo "Blend file:     $blend_file"

ssh -o BatchMode=yes -o ConnectTimeout=10 "$REMOTE_HOST" "mkdir -p $remote_dir"
scp -q -o BatchMode=yes -o ConnectTimeout=10 "$blend_file" "$REMOTE_HOST:$remote_blend"
scp -q -o BatchMode=yes -o ConnectTimeout=10 "$SCRIPT_DIR/remote_blender_render.py" "$REMOTE_HOST:$remote_script"

render_remote() {
  local render_mode="$1"
  local remote_output="$2"
  local local_output="$3"

  if [[ "$render_mode" == "preview" ]]; then
    echo "Rendering preview (Cycles ${RENDER_DEVICE}, ${PREVIEW_RESOLUTION}px, ${PREVIEW_SAMPLES} samples)..."
    ssh -o BatchMode=yes -o ConnectTimeout=10 "$REMOTE_HOST" \
      "$REMOTE_BLENDER -b $remote_blend --threads 0 --python $remote_script -- --mode preview --device $RENDER_DEVICE --output $remote_output --resolution $PREVIEW_RESOLUTION --samples $PREVIEW_SAMPLES"
  else
    echo "Rendering final (Cycles ${RENDER_DEVICE}, ${FINAL_SAMPLES} samples)..."
    ssh -o BatchMode=yes -o ConnectTimeout=10 "$REMOTE_HOST" \
      "$REMOTE_BLENDER -b $remote_blend --threads 0 --python $remote_script -- --mode final --device $RENDER_DEVICE --output $remote_output --samples $FINAL_SAMPLES"
  fi

  scp -q -o BatchMode=yes -o ConnectTimeout=10 "$REMOTE_HOST:$remote_output" "$local_output"
  test -s "$local_output"
  echo "Downloaded:    $local_output"
}

if [[ "$mode" == "preview" || "$mode" == "both" ]]; then
  render_remote preview "$preview_remote" "$preview_local"
fi

if [[ "$mode" == "final" || "$mode" == "both" ]]; then
  render_remote final "$final_remote" "$final_local"
fi
