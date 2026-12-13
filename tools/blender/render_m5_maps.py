"""Headless Blender script to render map sector .glb files (Top | Iso | Low-Angle)
into a contact sheet PNG, plus an optional high-resolution hero sector render.

Usage (BLENDER_PATH must point to your Blender executable; never hardcode paths):
    "$BLENDER_PATH" --background --python tools/blender/render_m5_maps.py -- \
        --inputs out/maps/samples/<profile>/z010101.glb ... \
        --out out/maps/contact_sheet_m5_blender.png \
        --hero out/maps/samples/<profile>/z010408.glb \
        --hero-out out/maps/hero_sector_blender.png
"""

import argparse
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
        description="Render map sector .glb files in headless Blender (Top | Iso | Low-Angle)."
    )
    parser.add_argument("--inputs", nargs="+", required=True, help="Sector .glb file paths.")
    parser.add_argument(
        "--out",
        default="out/maps/contact_sheet_m5_blender.png",
        help="Output contact sheet PNG path.",
    )
    parser.add_argument("--tile-size", type=int, default=200, help="Square size per view tile.")
    parser.add_argument("--hero", default=None, help="Optional hero sector .glb for high-res render.")
    parser.add_argument(
        "--hero-out",
        default="out/maps/hero_sector_blender.png",
        help="Output PNG path for the hero sector render.",
    )
    return parser.parse_args(argv)


def setup_workbench(scene, w, h):
    scene.render.engine = "BLENDER_WORKBENCH"
    scene.display.shading.light = "STUDIO"
    scene.display.shading.color_type = "TEXTURE"
    scene.display.shading.show_specular_highlight = False
    scene.display.shading.background_type = "WORLD"

    if scene.world is None:
        scene.world = bpy.data.worlds.new("World")
    scene.world.color = (0.14, 0.18, 0.24)

    scene.render.resolution_x = w
    scene.render.resolution_y = h
    scene.render.resolution_percentage = 100
    scene.render.image_settings.file_format = "PNG"
    scene.render.image_settings.color_mode = "RGBA"

    cam_data = bpy.data.cameras.new("Cam")
    cam_data.lens = 35.0
    cam_data.clip_start = 0.5
    cam_data.clip_end = 5000.0
    cam_obj = bpy.data.objects.new("Cam", cam_data)
    scene.collection.objects.link(cam_obj)
    scene.camera = cam_obj
    return cam_obj


def scene_bbox():
    """Compute world-space AABB of the sector terrain + objects."""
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
        return Vector((0.0, 0.0, 0.0)), Vector((256.0, 256.0, 20.0))
    return mn, mx


def aim_camera(cam_obj, pos, target):
    cam_obj.location = pos
    direction = target - pos
    cam_obj.rotation_euler = direction.to_track_quat("-Z", "Y").to_euler()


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
    out_path = pathlib.Path(path)
    out_path.parent.mkdir(parents=True, exist_ok=True)
    out_path.write_bytes(png)


def scene_focus_z():
    """Return a robust focus Z (75th percentile of terrain vertex heights) so sheer abyss cliffs
    at the edge of floating islands don't pull the camera underground."""
    zs = []
    for obj in bpy.context.scene.objects:
        if obj.type == "MESH" and obj.name.endswith("_terrain"):
            mw = obj.matrix_world
            verts = obj.data.vertices
            for i in range(0, len(verts), 4):
                zs.append((mw @ verts[i].co).z)
    if not zs:
        return None
    zs.sort()
    return zs[int(len(zs) * 0.75)]


def render_sector_views(glb_path, tmp, tile_size):
    bpy.ops.wm.read_factory_settings(use_empty=True)
    bpy.ops.import_scene.gltf(filepath=str(glb_path))
    scene = bpy.context.scene
    cam = setup_workbench(scene, tile_size, tile_size)

    mn, mx = scene_bbox()
    cx = (mn.x + mx.x) * 0.5
    cy = (mn.y + mx.y) * 0.5
    fz = scene_focus_z()
    cz = fz if fz is not None else (mn.z + (mx.z - mn.z) * 0.5)
    center = Vector((cx, cy, cz))
    span = min(max(mx.x - mn.x, mx.y - mn.y, 128.0), 320.0)

    views = [
        # Top-down orthographic-like view
        ("top", Vector((cx, cy - 0.01, cz + span * 1.15)), center),
        # Isometric 3/4 overview
        ("iso", Vector((cx - span * 0.65, cy - span * 0.65, cz + span * 0.55)), center),
        # Low-angle ground-level view
        ("low", Vector((cx - span * 0.42, cy - span * 0.38, cz + span * 0.14)), Vector((cx + 12.0, cy + 12.0, cz + 6.0))),
    ]

    tiles = []
    for vname, pos, tgt in views:
        aim_camera(cam, pos, tgt)
        out_p = tmp / f"{glb_path.stem}_{vname}.png"
        scene.render.filepath = str(out_p)
        bpy.ops.render.render(write_still=True)
        tiles.append(load_png_rgba(out_p))
    return tiles


def main():
    args = parse_args()
    print(f"Blender version: {bpy.app.version_string}")

    sector_strips = []  # list of (stem, [top, iso, low])
    with tempfile.TemporaryDirectory(prefix="aika_blender_m5_") as tmpdir:
        tmp = pathlib.Path(tmpdir)
        for inp in args.inputs:
            p = pathlib.Path(inp).resolve()
            if not p.exists():
                print(f"ERROR: missing input {p}", file=sys.stderr)
                sys.exit(1)
            tiles = render_sector_views(p, tmp, args.tile_size)
            sector_strips.append((p.stem, tiles))
            print(f"  Rendered {p.stem} (Top | Iso | Low-Angle)")

        # Optional high-res hero sector render
        if args.hero:
            hp = pathlib.Path(args.hero).resolve()
            bpy.ops.wm.read_factory_settings(use_empty=True)
            bpy.ops.import_scene.gltf(filepath=str(hp))
            scene = bpy.context.scene
            cam = setup_workbench(scene, 1280, 720)
            mn, mx = scene_bbox()
            cx = (mn.x + mx.x) * 0.5
            cy = (mn.y + mx.y) * 0.5
            cz = mn.z + (mx.z - mn.z) * 0.30
            span = max(mx.x - mn.x, mx.y - mn.y, 128.0)
            aim_camera(
                cam,
                Vector((cx - span * 0.48, cy - span * 0.48, cz + span * 0.32)),
                Vector((cx, cy, cz + 4.0)),
            )
            hero_out = pathlib.Path(args.hero_out).resolve()
            hero_out.parent.mkdir(parents=True, exist_ok=True)
            scene.render.filepath = str(hero_out)
            bpy.ops.render.render(write_still=True)
            print(f"Hero render saved to: {hero_out}")

    # Arrange 2 sectors per row (6 view tiles per row: [Top Iso Low] | [Top Iso Low])
    pad = 4
    sec_gap = 12
    sec_per_row = 2
    n_rows = (len(sector_strips) + sec_per_row - 1) // sec_per_row
    t = args.tile_size
    strip_w = 3 * t + 2 * pad
    sheet_w = sec_per_row * strip_w + (sec_per_row - 1) * sec_gap + 2 * pad
    sheet_h = n_rows * t + (n_rows + 1) * pad
    canvas = bytearray([20, 24, 30, 255] * (sheet_w * sheet_h))

    for idx, (stem, tiles) in enumerate(sector_strips):
        r = idx // sec_per_row
        c_sec = idx % sec_per_row
        x_base = pad + c_sec * (strip_w + sec_gap)
        y_base = pad + r * (t + pad)
        for v_i, (tw, th, rgba) in enumerate(tiles):
            x0 = x_base + v_i * (t + pad)
            for y in range(min(th, t)):
                src_off = y * tw * 4
                dst_off = ((y_base + y) * sheet_w + x0) * 4
                canvas[dst_off : dst_off + tw * 4] = rgba[src_off : src_off + tw * 4]

    write_png_rgba(args.out, sheet_w, sheet_h, canvas)
    print(f"Contact sheet saved to: {os.path.abspath(args.out)} ({sheet_w}x{sheet_h}, {len(sector_strips)} sectors)")


if __name__ == "__main__":
    main()
