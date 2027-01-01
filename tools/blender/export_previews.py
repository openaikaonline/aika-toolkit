"""Export a browsable selection of client models as Blender PNG previews.

Example:
    python tools/blender/export_previews.py --client-dir /path/to/client \
        --output out/previews --profile profile_id

Requires a release build of aika-convert and Blender on PATH. Use --converter
or --blender to select different executables. Generated files stay local.
"""

import argparse
import os
import random
import re
import shutil
import subprocess
import tempfile
from pathlib import Path


ROOT = Path(__file__).resolve().parents[2]
RENDERER = ROOT / "tools" / "blender" / "render_readme.py"


def asset_directory(client, names):
    for name in names:
        candidate = client / name
        if candidate.is_dir():
            return candidate
    return None


def sample(paths, count, rng):
    paths = sorted(paths, key=lambda p: p.name.casefold())
    return rng.sample(paths, min(count, len(paths)))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--client-dir", type=Path, required=True)
    parser.add_argument("--output", type=Path, default=ROOT / "out" / "previews")
    parser.add_argument("--profile", help="Client profile (default: automatic detection)")
    parser.add_argument("--objects", type=int, default=12, help="Number of static meshes")
    parser.add_argument("--creatures", type=int, default=12, help="Number of creature skeletons")
    parser.add_argument("--seed", type=int, default=42, help="Selection seed")
    parser.add_argument("--converter", type=Path, help="Path to aika-convert executable")
    parser.add_argument("--blender", default="blender", help="Blender executable")
    args = parser.parse_args()
    if args.objects < 0 or args.creatures < 0:
        parser.error("Preview counts must be non-negative")

    client = args.client_dir.resolve()
    if not client.is_dir():
        parser.error("Client directory does not exist")
    exe_name = "aika-convert.exe" if os.name == "nt" else "aika-convert"
    converter = (args.converter or ROOT / "target" / "release" / exe_name).resolve()
    if not converter.is_file():
        parser.error("Converter not found; build with cargo build --release or use --converter")
    blender = shutil.which(args.blender)
    if not blender:
        parser.error("Blender not found; add it to PATH or use --blender")

    objects = asset_directory(client, ("Objects", "Assets/Objects"))
    animations = asset_directory(client, ("Ani", "Assets/Animations"))
    rng = random.Random(args.seed)
    mesh_files = [] if objects is None else [
        path for path in objects.iterdir()
        if path.is_file() and path.suffix.lower() == ".ms3"
        and path.stat().st_size >= 20000
        and not re.search(r"block|collision|nav", path.stem, re.IGNORECASE)
    ]
    bone_files = [] if animations is None else [
        path for path in animations.iterdir()
        if path.is_file() and path.suffix.lower() == ".bon"
        and re.fullmatch(r"MT\d+", path.stem, re.IGNORECASE)
    ]
    selections = [("object", p) for p in sample(mesh_files, args.objects, rng)]
    selections += [("creature", p) for p in sample(bone_files, args.creatures, rng)]
    if not selections:
        parser.error("No matching meshes or creature skeletons found")
    output = args.output.resolve()
    output.mkdir(parents=True, exist_ok=True)
    failures = []
    with tempfile.TemporaryDirectory(prefix=".aika-previews-", dir=output) as temp:
        glb = Path(temp) / "model.glb"
        for index, (kind, source) in enumerate(selections, 1):
            glb.unlink(missing_ok=True)
            safe_name = re.sub(r"[^a-zA-Z0-9_-]+", "_", source.stem)
            png = output / f"{index:03}_{kind}_{safe_name}.png"
            base = [str(converter), "--client-dir", str(client)]
            if args.profile:
                base += ["--profile", args.profile]
            target = str(source) if kind == "object" else source.name
            command = base + ["mesh" if kind == "object" else "character", target, "--out", str(glb)]
            converted = subprocess.run(command, cwd=source.parent, capture_output=True)
            if converted.returncode != 0 or not glb.is_file():
                failures.append(source.name)
                print(f"[{index}/{len(selections)}] {source.name}: conversion failed")
                continue
            render = subprocess.run(
                [blender, "--background", "--python", str(RENDERER), "--", "--input", str(glb), "--output", str(png)],
                capture_output=True,
            )
            if render.returncode != 0 or not png.is_file():
                failures.append(source.name)
                print(f"[{index}/{len(selections)}] {source.name}: rendering failed")
                continue
            print(f"[{index}/{len(selections)}] {png.name}")
    print(f"Generated {len(selections) - len(failures)} PNG(s) in {output}")
    if failures:
        print("Failed: " + ", ".join(failures))
    return 1 if failures else 0


if __name__ == "__main__":
    raise SystemExit(main())
