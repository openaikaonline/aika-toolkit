"""Render an exported GLB for documentation with Blender's workbench renderer.

Usage: blender --background --python tools/blender/render_readme.py --
       --input out/example.glb --output out/example.png
"""

import argparse
import sys
from pathlib import Path

import bpy
from mathutils import Vector


def main():
    argv = sys.argv[sys.argv.index("--") + 1 :] if "--" in sys.argv else []
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--input", required=True)
    parser.add_argument("--output", required=True)
    parser.add_argument("--direction", nargs=3, type=float, default=(1.4, -2.0, 1.2))
    args = parser.parse_args(argv)

    bpy.ops.wm.read_factory_settings(use_empty=True)
    bpy.ops.import_scene.gltf(filepath=str(Path(args.input).resolve()))
    scene = bpy.context.scene
    bpy.context.view_layer.update()
    points = [
        obj.matrix_world @ Vector(corner)
        for obj in scene.objects if obj.type == "MESH"
        for corner in obj.bound_box
    ]
    if not points:
        raise RuntimeError("Imported GLB contains no mesh objects")
    low = Vector(tuple(min(p[i] for p in points) for i in range(3)))
    high = Vector(tuple(max(p[i] for p in points) for i in range(3)))
    center = (low + high) / 2
    direction = Vector(args.direction)
    if direction.length == 0:
        raise ValueError("Camera direction cannot be zero")
    direction.normalize()
    camera_data = bpy.data.cameras.new("Preview Camera")
    camera = bpy.data.objects.new("Preview Camera", camera_data)
    scene.collection.objects.link(camera)
    camera.location = center + direction * max((high - low).length * 2, 1.0)
    camera.rotation_euler = (center - camera.location).to_track_quat("-Z", "Y").to_euler()
    camera_data.type = "ORTHO"
    basis = camera.rotation_euler.to_matrix().transposed()
    projected = [basis @ (p - center) for p in points]
    width = max(p.x for p in projected) - min(p.x for p in projected)
    height = max(p.y for p in projected) - min(p.y for p in projected)
    projected_center = Vector((
        (max(p.x for p in projected) + min(p.x for p in projected)) / 2,
        (max(p.y for p in projected) + min(p.y for p in projected)) / 2,
        0,
    ))
    camera.location += camera.rotation_euler.to_matrix() @ projected_center
    camera_data.ortho_scale = max(width, height * 1280 / 720, 0.1) * 1.08
    camera_data.clip_end = max((high - low).length * 10, 1000)
    scene.camera = camera
    scene.render.engine = "BLENDER_WORKBENCH"
    scene.display.shading.light = "STUDIO"
    scene.display.shading.color_type = "TEXTURE"
    scene.display.shading.background_type = "WORLD"
    scene.display.shading.show_shadows = True
    scene.display.shading.show_cavity = True
    scene.world = bpy.data.worlds.new("Preview World")
    scene.world.color = (0.075, 0.095, 0.13)
    scene.render.resolution_x = 1280
    scene.render.resolution_y = 720
    scene.render.resolution_percentage = 100
    scene.view_settings.view_transform = "Standard"
    scene.view_settings.exposure = 0.8
    scene.render.image_settings.file_format = "PNG"
    scene.render.filepath = str(Path(args.output).resolve())
    Path(args.output).parent.mkdir(parents=True, exist_ok=True)
    bpy.ops.render.render(write_still=True)


if __name__ == "__main__":
    main()
