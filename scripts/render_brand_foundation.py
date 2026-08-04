"""Build and render the Prisena brand-foundation master.

The Blender file is opened from a clean startup process so Blender 5.2 on
macOS does not try to initialize the saved UI before the scene is loaded.  A
rounded deep-navy tile is added behind the existing four-glass optical stack,
then a 1024px master and small-size review renders are written.

Usage (from the repository root)::

    blender --background --python scripts/render_brand_foundation.py -- \
      --source docs/assets/prisena-optical-layer-concept.blend \
      --master-source docs/assets/prisena-optical-layer-concept.blend \
      --output docs/assets/prisena-optical-layer-concept.png \
      --checks-dir /tmp/prisena-brand-checks
"""

from __future__ import annotations

import argparse
import os
import sys
from pathlib import Path

import bpy
from mathutils import Vector


def parse_args() -> argparse.Namespace:
    argv = sys.argv[sys.argv.index("--") + 1 :] if "--" in sys.argv else []
    parser = argparse.ArgumentParser()
    parser.add_argument("--source", required=True)
    parser.add_argument("--master-source", required=True)
    parser.add_argument("--output", required=True)
    parser.add_argument("--checks-dir", required=True)
    parser.add_argument("--samples", type=int, default=96)
    parser.add_argument("--check-samples", type=int, default=32)
    parser.add_argument("--device", choices=("CPU", "GPU"), default="CPU")
    return parser.parse_args(argv)


def srgb_to_linear(value: float) -> float:
    return value / 12.92 if value <= 0.04045 else ((value + 0.055) / 1.055) ** 2.4


def rgba_from_hex(hex_value: str) -> tuple[float, float, float, float]:
    value = hex_value.removeprefix("#")
    return (
        srgb_to_linear(int(value[0:2], 16) / 255.0),
        srgb_to_linear(int(value[2:4], 16) / 255.0),
        srgb_to_linear(int(value[4:6], 16) / 255.0),
        1.0,
    )


def remove_previous_tile() -> None:
    for obj in list(bpy.data.objects):
        if obj.name.startswith("BRAND_"):
            bpy.data.objects.remove(obj, do_unlink=True)


def set_input(node: bpy.types.Node, name: str, value: object) -> None:
    socket = node.inputs.get(name)
    if socket is not None:
        socket.default_value = value


def make_tile_material() -> bpy.types.Material:
    material = bpy.data.materials.get("BRAND_Deep_Navy_Tile")
    if material is None:
        material = bpy.data.materials.new("BRAND_Deep_Navy_Tile")
    material.use_nodes = True
    nodes = material.node_tree.nodes
    principled = nodes.get("Principled BSDF")
    if principled is None:
        principled = nodes.new("ShaderNodeBsdfPrincipled")
    set_input(principled, "Base Color", rgba_from_hex("#07142F"))
    set_input(principled, "Metallic", 0.18)
    set_input(principled, "Roughness", 0.28)
    set_input(principled, "IOR", 1.45)
    set_input(principled, "Coat Weight", 0.22)
    set_input(principled, "Coat Roughness", 0.16)
    return material


def add_backdrop_tile(scene: bpy.types.Scene) -> bpy.types.Object:
    remove_previous_tile()
    camera = scene.camera
    if camera is None:
        raise RuntimeError("The source scene has no camera")

    target = Vector((0.0, 0.0, 0.0))
    forward = (target - camera.location).normalized()
    # Put the tile beyond the entry beam as well as the glass, so no ray is
    # clipped by the background before it reaches the first plate.
    tile_center = target + forward * 8.5
    facing_camera = (camera.location - tile_center).normalized()

    bpy.ops.mesh.primitive_cube_add(location=tile_center)
    tile = bpy.context.object
    tile.name = "BRAND_Deep_Navy_Rounded_Tile"
    tile.rotation_mode = "QUATERNION"
    tile.rotation_quaternion = facing_camera.to_track_quat("Z", "Y")
    tile.dimensions = (20.0, 20.0, 0.60)
    bpy.ops.object.transform_apply(location=False, rotation=False, scale=True)

    bevel = tile.modifiers.new("BRAND_Soft_Rounded_Corners", "BEVEL")
    bevel.width = 1.35
    bevel.segments = 10
    bevel.limit_method = "ANGLE"
    bpy.context.view_layer.objects.active = tile
    tile.select_set(True)
    bpy.ops.object.modifier_apply(modifier=bevel.name)
    tile.select_set(False)

    tile.data.materials.append(make_tile_material())
    return tile


def configure_render(scene: bpy.types.Scene, resolution: int, samples: int, device: str, output: Path) -> None:
    scene.render.engine = "CYCLES"
    scene.cycles.device = device
    scene.cycles.samples = samples
    scene.cycles.use_denoising = True
    scene.render.resolution_x = resolution
    scene.render.resolution_y = resolution
    scene.render.resolution_percentage = 100
    scene.render.film_transparent = False
    scene.render.image_settings.file_format = "PNG"
    scene.render.image_settings.color_mode = "RGBA"
    scene.render.filepath = str(output)
    if hasattr(scene.render, "use_persistent_data"):
        scene.render.use_persistent_data = True


def render(scene: bpy.types.Scene, resolution: int, samples: int, device: str, output: Path) -> None:
    output.parent.mkdir(parents=True, exist_ok=True)
    configure_render(scene, resolution, samples, device, output)
    print(f"Rendering {resolution}px {device} -> {output}", flush=True)
    bpy.ops.render.render(write_still=True)
    if not output.is_file() or output.stat().st_size == 0:
        raise RuntimeError(f"Blender did not write {output}")


def main() -> None:
    args = parse_args()
    source = Path(args.source).expanduser().resolve()
    master_source = Path(args.master_source).expanduser().resolve()
    output = Path(args.output).expanduser().resolve()
    checks_dir = Path(args.checks_dir).expanduser().resolve()
    if not source.is_file():
        raise FileNotFoundError(source)

    bpy.ops.wm.open_mainfile(filepath=str(source))
    scene = bpy.context.scene
    add_backdrop_tile(scene)

    master_source.parent.mkdir(parents=True, exist_ok=True)
    configure_render(scene, 1024, args.samples, args.device, output)
    bpy.ops.wm.save_as_mainfile(filepath=str(master_source))
    render(scene, 1024, args.samples, args.device, output)

    for size in (256, 64, 32):
        check_output = checks_dir / f"prisena-brand-foundation-{size}px.png"
        render(scene, size, args.check_samples, args.device, check_output)


if __name__ == "__main__":
    main()
