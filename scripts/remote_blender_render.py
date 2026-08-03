"""Headless Cycles render helper used by the local and remote launchers."""

from __future__ import annotations

import argparse
import os
import sys

import bpy


def parse_args() -> argparse.Namespace:
    argv = sys.argv
    if "--" in argv:
        argv = argv[argv.index("--") + 1 :]
    else:
        argv = []

    parser = argparse.ArgumentParser()
    parser.add_argument("--mode", choices=("preview", "final"), required=True)
    parser.add_argument("--output", required=True)
    parser.add_argument("--resolution", type=int, default=256)
    parser.add_argument("--samples", type=int, default=128)
    parser.add_argument("--device", choices=("CPU", "GPU"), default="GPU")
    return parser.parse_args(argv)


def configure_scene(args: argparse.Namespace) -> bpy.types.Scene:
    scene = bpy.context.scene
    scene.render.filepath = os.path.abspath(args.output)
    scene.render.image_settings.file_format = "PNG"
    scene.render.resolution_percentage = 100
    # Blender 5.2 no longer exposes --persistent-data as a CLI flag; keep the
    # same render optimization through the scene property when available.
    if hasattr(scene.render, "use_persistent_data"):
        scene.render.use_persistent_data = True

    scene.render.engine = "CYCLES"
    scene.cycles.device = args.device
    scene.cycles.samples = args.samples
    scene.cycles.use_denoising = True

    if args.mode == "preview":
        scene.render.resolution_x = args.resolution
        scene.render.resolution_y = args.resolution

    return scene


def main() -> None:
    args = parse_args()
    scene = configure_scene(args)
    print(
        f"Rendering {args.mode}: engine={scene.render.engine} "
        f"device={scene.cycles.device} "
        f"output={scene.render.filepath}",
        flush=True,
    )
    bpy.ops.render.render(write_still=True)


if __name__ == "__main__":
    main()
