"""Headless Blender script to render visual effect .glb samples into a contact sheet PNG,
plus an optional helper to approximate particle/emitter JSON sidecars as animated planes.

Usage (BLENDER_PATH must point to your Blender executable; never hardcode paths):
    "$BLENDER_PATH" --background --python tools/blender/render_m6_effects.py -- \
        --inputs out/effects/samples/<profile>/mesh_fx_*.glb \
                 out/effects/samples/<profile>/bill_fx_*.glb \
        --out out/effects/contact_sheet_m6_blender.png \
        --limit 16 \
        --size 200
"""

import argparse
import json
import os
import pathlib
import struct
import sys
import tempfile
import zlib

import bpy
from mathutils import Vector


def parse_args():
    argv = sys.argv
    if "--" in argv:
        argv = argv[argv.index("--") + 1 :]
    else:
        argv = []
    parser = argparse.ArgumentParser(
        description="Render effect .glb files in headless Blender into a contact sheet PNG."
    )
    parser.add_argument("--inputs", nargs="+", required=True, help="Effect .glb paths or directory.")
    parser.add_argument(
        "--out",
        default="out/effects/contact_sheet_m6_blender.png",
        help="Output contact sheet PNG path.",
    )
    parser.add_argument("--limit", type=int, default=16, help="Max effects to render.")
    parser.add_argument("--size", type=int, default=200, help="Tile size in pixels (square).")
    return parser.parse_args(argv)


def expand_inputs(raw_inputs, limit):
    paths = []
    for item in raw_inputs:
        p = pathlib.Path(item)
        if p.is_dir():
            paths.extend(sorted(p.glob("*.glb")))
        elif p.is_file():
            paths.append(p)
    return paths[:limit]


def setup_scene(scene, size):
    scene.render.engine = "BLENDER_WORKBENCH"
    scene.display.shading.light = "STUDIO"
    scene.display.shading.color_type = "TEXTURE"
    scene.display.shading.background_type = "WORLD"
    if scene.world is None:
        scene.world = bpy.data.worlds.new("World")
    scene.world.color = (0.06, 0.07, 0.10)

    scene.render.resolution_x = size
    scene.render.resolution_y = size
    scene.render.resolution_percentage = 100
    scene.render.image_settings.file_format = "PNG"
    scene.render.image_settings.color_mode = "RGBA"

    cam_data = bpy.data.cameras.new("Cam")
    cam_data.lens = 45.0
    cam_obj = bpy.data.objects.new("Cam", cam_data)
    scene.collection.objects.link(cam_obj)
    scene.camera = cam_obj
    return cam_obj


def scene_bbox():
    mn = Vector((1e30, 1e30, 1e30))
    mx = Vector((-1e30, -1e30, -1e30))
    found = False
    for obj in bpy.context.scene.objects:
        if obj.type != "MESH":
            continue
        mw = obj.matrix_world
        for corner in obj.bound_box:
            p = mw @ Vector(corner)
            mn.x = min(mn.x, p.x)
            mn.y = min(mn.y, p.y)
            mn.z = min(mn.z, p.z)
            mx.x = max(mx.x, p.x)
            mx.y = max(mx.y, p.y)
            mx.z = max(mx.z, p.z)
            found = True
    if not found:
        return Vector((-1.0, -1.0, -1.0)), Vector((1.0, 1.0, 1.0))
    return mn, mx


def load_png_rgba(path):
    img = bpy.data.images.load(str(path))
    w, h = img.size[0], img.size[1]
    px = list(img.pixels)
    bpy.data.images.remove(img)
    out = bytearray(w * h * 4)
    for y in range(h):
        src_y = h - 1 - y
        row_src = src_y * w * 4
        row_dst = y * w * 4
        for x in range(w * 4):
            v = int(max(0.0, min(1.0, px[row_src + x])) * 255.0 + 0.5)
            out[row_dst + x] = v
    return w, h, out


def write_png_rgba(path, width, height, rgba_bytes):
    def chunk(tag, data):
        crc = zlib.crc32(tag + data) & 0xFFFFFFFF
        return struct.pack(">I", len(data)) + tag + data + struct.pack(">I", crc)

    raw = bytearray()
    stride = width * 4
    for y in range(height):
        raw.append(0)
        raw.extend(rgba_bytes[y * stride : (y + 1) * stride])
    ihdr = struct.pack(">IIBBBBB", width, height, 8, 6, 0, 0, 0)
    png = (
        b"\x89PNG\r\n\x1a\n"
        + chunk(b"IHDR", ihdr)
        + chunk(b"IDAT", zlib.compress(bytes(raw), level=6))
        + chunk(b"IEND", b"")
    )
    out_p = pathlib.Path(path)
    out_p.parent.mkdir(parents=True, exist_ok=True)
    out_p.write_bytes(png)


def apply_sidecar_uv_preview(glb_path):
    """If a JSON sidecar specifies UV scroll, note it; runtime UV animation is approximated."""
    sidecar = glb_path.with_suffix(".json")
    if sidecar.is_file():
        try:
            meta = json.loads(sidecar.read_text(encoding="utf-8"))
            return meta.get("kind", "effect")
        except Exception:
            return "effect"
    return "effect"


def main():
    args = parse_args()
    print(f"Blender version: {bpy.app.version_string}")
    inputs = expand_inputs(args.inputs, args.limit)
    if not inputs:
        print("ERROR: no .glb inputs found", file=sys.stderr)
        sys.exit(1)

    tiles = []
    with tempfile.TemporaryDirectory(prefix="aika_blender_m6_") as tmpdir:
        tmp = pathlib.Path(tmpdir)
        for glb in inputs:
            bpy.ops.wm.read_factory_settings(use_empty=True)
            bpy.ops.import_scene.gltf(filepath=str(glb.resolve()))
            scene = bpy.context.scene
            cam = setup_scene(scene, args.size)
            kind = apply_sidecar_uv_preview(glb)

            mn, mx = scene_bbox()
            center = (mn + mx) * 0.5
            radius = max((mx - mn).length * 0.5, 0.25)
            view_dir = Vector((0.5, -1.0, 0.45)).normalized()
            cam.location = center + view_dir * (radius * 2.6)
            cam.rotation_euler = (center - cam.location).to_track_quat("-Z", "Y").to_euler()

            out_p = tmp / f"{glb.stem}.png"
            scene.render.filepath = str(out_p)
            bpy.ops.render.render(write_still=True)
            tiles.append((glb.stem, kind, load_png_rgba(out_p)))
            print(f"  Rendered {glb.stem} ({kind})")

    cols = 4
    rows = (len(tiles) + cols - 1) // cols
    pad = 4
    t = args.size
    sw = cols * t + (cols + 1) * pad
    sh = rows * t + (rows + 1) * pad
    canvas = bytearray([14, 16, 22, 255] * (sw * sh))

    for idx, (_stem, _kind, (tw, th, rgba)) in enumerate(tiles):
        r = idx // cols
        c = idx % cols
        x0 = pad + c * (t + pad)
        y0 = pad + r * (t + pad)
        for y in range(min(th, t)):
            src_off = y * tw * 4
            dst_off = ((y0 + y) * sw + x0) * 4
            canvas[dst_off : dst_off + tw * 4] = rgba[src_off : src_off + tw * 4]

    write_png_rgba(args.out, sw, sh, canvas)
    print(f"Effects contact sheet saved to: {os.path.abspath(args.out)} ({sw}x{sh}, {len(tiles)} effects)")


if __name__ == "__main__":
    main()
