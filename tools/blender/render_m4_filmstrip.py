"""Headless Blender script to render animated glTF (.glb) clips into a PNG filmstrip.

Usage (BLENDER_PATH must point to your Blender executable; never hardcode paths):
    "$BLENDER_PATH" --background --python tools/blender/render_m4_filmstrip.py -- \
        --inputs out/animations/samples/<profile>/CH01.glb \
                 out/animations/samples/<profile>/CH03.glb \
                 out/animations/samples/<profile>/MT01.glb \
                 out/animations/samples/<profile>/MT03.glb \
                 out/animations/samples/<profile>/PR01.glb \
        --out out/animations/filmstrip_blender_m4.png \
        --frames 6 \
        --size 256
"""

import argparse
import math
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
        description="Render animated .glb clips in headless Blender into a PNG filmstrip."
    )
    parser.add_argument("--inputs", nargs="+", required=True, help="Input .glb file paths.")
    parser.add_argument(
        "--out",
        default="out/animations/filmstrip_blender_m4.png",
        help="Output filmstrip PNG path.",
    )
    parser.add_argument("--frames", type=int, default=6, help="Frames sampled per clip.")
    parser.add_argument("--size", type=int, default=256, help="Tile size in pixels (square).")
    parser.add_argument(
        "--clips",
        nargs="+",
        default=["walk", "attack"],
        help="Preferred clip category keywords per character.",
    )
    return parser.parse_args(argv)


def pick_actions(actions, keywords):
    """Select one action per requested keyword, falling back cleanly if absent."""
    chosen = []
    used = set()
    fallbacks = {
        "walk": ["walk", "run", "idle"],
        "attack": ["attack", "hit", "death"],
    }
    for kw in keywords:
        cands = fallbacks.get(kw.lower(), [kw.lower()])
        picked = None
        for cand in cands:
            for act in actions:
                if act.name not in used and cand in act.name.lower():
                    picked = act
                    break
            if picked is not None:
                break
        if picked is None:
            for act in actions:
                if act.name not in used:
                    picked = act
                    break
        if picked is not None:
            chosen.append(picked)
            used.add(picked.name)
    return chosen


def bind_action(armature, action):
    """Assign an action (and Blender 4.4+/5.x action slot when present) to an armature."""
    if armature.animation_data is None:
        armature.animation_data_create()
    # Mute NLA tracks so the active action drives evaluation cleanly.
    for track in armature.animation_data.nla_tracks:
        track.mute = True
    armature.animation_data.action = action
    if hasattr(action, "slots") and len(action.slots) > 0:
        try:
            armature.animation_data.action_slot = action.slots[0]
        except Exception:
            pass


def eval_meshes_bbox(depsgraph):
    """Compute world-space AABB of all evaluated mesh objects."""
    mn = Vector((1e30, 1e30, 1e30))
    mx = Vector((-1e30, -1e30, -1e30))
    found = False
    for obj in bpy.context.scene.objects:
        if obj.type != "MESH":
            continue
        ev = obj.evaluated_get(depsgraph)
        me = ev.to_mesh()
        if me is None:
            continue
        mw = ev.matrix_world
        for v in me.vertices:
            p = mw @ v.co
            mn.x = min(mn.x, p.x)
            mn.y = min(mn.y, p.y)
            mn.z = min(mn.z, p.z)
            mx.x = max(mx.x, p.x)
            mx.y = max(mx.y, p.y)
            mx.z = max(mx.z, p.z)
            found = True
        ev.to_mesh_clear()
    if not found:
        return Vector((-1.0, -1.0, 0.0)), Vector((1.0, 1.0, 2.0))
    return mn, mx


def setup_scene_and_camera(scene, size):
    # Use Workbench with STUDIO lighting + TEXTURE color for fast, deterministic,
    # GPU-independent textured renders in headless mode.
    scene.render.engine = "BLENDER_WORKBENCH"
    scene.display.shading.light = "STUDIO"
    scene.display.shading.color_type = "TEXTURE"
    scene.display.shading.show_specular_highlight = True
    scene.display.shading.background_type = "WORLD"

    if scene.world is None:
        scene.world = bpy.data.worlds.new("World")
    scene.world.color = (0.12, 0.13, 0.16)

    scene.render.resolution_x = size
    scene.render.resolution_y = size
    scene.render.resolution_percentage = 100
    scene.render.image_settings.file_format = "PNG"
    scene.render.image_settings.color_mode = "RGBA"

    cam_data = bpy.data.cameras.new("Cam")
    cam_data.lens = 50.0
    cam_obj = bpy.data.objects.new("Cam", cam_data)
    scene.collection.objects.link(cam_obj)
    scene.camera = cam_obj
    return cam_obj


def aim_camera_3_4(cam_obj, mn, mx):
    center = (mn + mx) * 0.5
    ext = mx - mn
    radius = max(ext.length * 0.5, 0.25)
    # 3/4 front-right view in Blender Z-up space (+Y is back, -Y is front for glTF +Z front).
    view_dir = Vector((0.45, -1.0, 0.25)).normalized()
    dist = radius * 2.8
    cam_obj.location = center + view_dir * dist
    direction = center - cam_obj.location
    cam_obj.rotation_euler = direction.to_track_quat("-Z", "Y").to_euler()


def load_png_rgba(path):
    """Load an 8-bit RGBA PNG into `(width, height, bytearray)` via Blender's image API."""
    img = bpy.data.images.load(str(path))
    w, h = img.size[0], img.size[1]
    # Blender stores pixels bottom-to-top in float [0, 1].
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
    """Minimal dependency-free RGBA8 PNG writer."""
    def chunk(tag, data):
        crc = zlib.crc32(tag + data) & 0xFFFFFFFF
        return struct.pack(">I", len(data)) + tag + data + struct.pack(">I", crc)

    raw = bytearray()
    stride = width * 4
    for y in range(height):
        raw.append(0)  # Filter type 0 (None)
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


def main():
    args = parse_args()
    print(f"Blender version: {bpy.app.version_string}")

    rows = []  # list of (label, list of (w, h, rgba))
    with tempfile.TemporaryDirectory(prefix="aika_blender_m4_") as tmpdir:
        tmp = pathlib.Path(tmpdir)
        for glb_arg in args.inputs:
            glb_path = pathlib.Path(glb_arg).resolve()
            if not glb_path.exists():
                print(f"ERROR: missing input {glb_path}", file=sys.stderr)
                sys.exit(1)

            bpy.ops.wm.read_factory_settings(use_empty=True)
            bpy.ops.import_scene.gltf(filepath=str(glb_path))

            scene = bpy.context.scene
            cam_obj = setup_scene_and_camera(scene, args.size)
            armatures = [o for o in scene.objects if o.type == "ARMATURE"]
            if not armatures:
                print(f"WARN: no armature in {glb_path.name}, skipping")
                continue
            arm = armatures[0]
            actions = sorted(bpy.data.actions, key=lambda a: a.name)
            selected = pick_actions(actions, args.clips)
            print(
                f"Imported {glb_path.name}: {len(armatures)} armature(s), "
                f"{len([o for o in scene.objects if o.type == 'MESH'])} mesh(es), "
                f"{len(actions)} action(s) -> rendering {[a.name for a in selected]}"
            )

            for act in selected:
                bind_action(arm, act)
                f0, f1 = act.frame_range
                n_frames = max(2, args.frames)
                sample_frames = [
                    int(round(f0 + (f1 - f0) * i / (n_frames - 1))) for i in range(n_frames)
                ]

                # Frame camera once using the first sampled frame so motion is visible across tiles.
                scene.frame_set(sample_frames[0])
                depsgraph = bpy.context.evaluated_depsgraph_get()
                mn, mx = eval_meshes_bbox(depsgraph)
                aim_camera_3_4(cam_obj, mn, mx)

                tiles = []
                for idx, fr in enumerate(sample_frames):
                    scene.frame_set(fr)
                    tile_path = tmp / f"{glb_path.stem}_{act.name}_{idx}.png"
                    scene.render.filepath = str(tile_path)
                    bpy.ops.render.render(write_still=True)
                    tiles.append(load_png_rgba(tile_path))
                rows.append((f"{glb_path.stem}:{act.name}", tiles))

    if not rows:
        print("ERROR: no rows rendered", file=sys.stderr)
        sys.exit(1)

    pad = 4
    cols = max(len(t) for _, t in rows)
    tile_w = args.size
    tile_h = args.size
    sheet_w = cols * tile_w + (cols + 1) * pad
    sheet_h = len(rows) * tile_h + (len(rows) + 1) * pad
    canvas = bytearray([24, 26, 32, 255] * (sheet_w * sheet_h))

    for r_idx, (label, tiles) in enumerate(rows):
        y0 = pad + r_idx * (tile_h + pad)
        for c_idx, (tw, th, rgba) in enumerate(tiles):
            x0 = pad + c_idx * (tile_w + pad)
            for y in range(min(th, tile_h)):
                src_off = y * tw * 4
                dst_off = ((y0 + y) * sheet_w + x0) * 4
                canvas[dst_off : dst_off + tw * 4] = rgba[src_off : src_off + tw * 4]
        print(f"  Row {r_idx + 1:2d}: {label} ({len(tiles)} frames)")

    write_png_rgba(args.out, sheet_w, sheet_h, canvas)
    print(f"Filmstrip saved to: {os.path.abspath(args.out)} ({sheet_w}x{sheet_h}, {len(rows)} rows)")


if __name__ == "__main__":
    main()
