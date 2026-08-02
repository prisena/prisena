#!/usr/bin/env bash
set -euo pipefail

# Render a Blender file locally with Cycles and keep the PNG in the workspace.
#
# Usage:
#   scripts/render_local_blender.sh [blend-file] [preview|final|both]
#
# With no blend-file argument, the newest .blend in .scratch/icon-blender is used.

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT_DIR="$(cd "$SCRIPT_DIR/.." && pwd)"

LOCAL_BLENDER="${LOCAL_BLENDER:-/Applications/Blender.app/Contents/MacOS/Blender}"
OUTPUT_DIR="${RENDER_OUTPUT_DIR:-$ROOT_DIR/.scratch/icon-blender/local-renders}"
RENDER_DEVICE="${LOCAL_RENDER_DEVICE:-CPU}"
PREVIEW_RESOLUTION="${LOCAL_PREVIEW_RESOLUTION:-256}"
PREVIEW_SAMPLES="${LOCAL_PREVIEW_SAMPLES:-24}"
FINAL_SAMPLES="${LOCAL_FINAL_SAMPLES:-128}"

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

case "$RENDER_DEVICE" in
  CPU|GPU) ;;
  *)
    echo "LOCAL_RENDER_DEVICE must be CPU or GPU" >&2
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

if [[ ! -x "$LOCAL_BLENDER" ]]; then
  echo "Blender executable not found: $LOCAL_BLENDER" >&2
  exit 1
fi

mkdir -p "$OUTPUT_DIR"
stem="$(basename "$blend_file" .blend)"
preview_output="$OUTPUT_DIR/${stem}-local-cycles-preview.png"
final_output="$OUTPUT_DIR/${stem}-local-cycles-final.png"

render_local() {
  local render_mode="$1"
  local output="$2"

  if [[ "$render_mode" == "preview" ]]; then
    echo "Rendering preview (Cycles ${RENDER_DEVICE}, ${PREVIEW_RESOLUTION}px, ${PREVIEW_SAMPLES} samples)..."
    "$LOCAL_BLENDER" -b "$blend_file" --threads 0 \
      --python "$SCRIPT_DIR/remote_blender_render.py" -- \
      --mode preview --device "$RENDER_DEVICE" --output "$output" \
      --resolution "$PREVIEW_RESOLUTION" --samples "$PREVIEW_SAMPLES"
  else
    echo "Rendering final (Cycles ${RENDER_DEVICE}, ${FINAL_SAMPLES} samples)..."
    "$LOCAL_BLENDER" -b "$blend_file" --threads 0 \
      --python "$SCRIPT_DIR/remote_blender_render.py" -- \
      --mode final --device "$RENDER_DEVICE" --output "$output" \
      --samples "$FINAL_SAMPLES"
  fi

  test -s "$output"
  echo "Saved: $output"
}

echo "Local Blender: $LOCAL_BLENDER"
echo "Blend file:    $blend_file"

if [[ "$mode" == "preview" || "$mode" == "both" ]]; then
  render_local preview "$preview_output"
fi

if [[ "$mode" == "final" || "$mode" == "both" ]]; then
  render_local final "$final_output"
fi
