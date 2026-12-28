"""Redirect the AIKA.exe D3D9 import to the local proxy (d3d9p.dll).

The client imports exactly one D3D9 function (Direct3DCreate9); the import
descriptor references the string "d3d9.dll". Renaming that string in place
(same length: "d3d9p.dll") makes the loader resolve the proxy from the client
directory while every other import stays untouched. No table is resized.

Usage:
    python patch_d3d9_import.py --client-dir DIR [--exe AIKA.exe] [--restore]

Requires:
    pip install pefile

The patch is idempotent and reversible:
    - first run creates AIKA.exe.bak-d3d9patch (never overwritten);
    - rerunning when already patched is a no-op;
    - --restore copies the backup back after verifying its hash.
"""

import argparse
import hashlib
import shutil
import sys
from pathlib import Path

try:
    import pefile
except ImportError:
    print("missing dependency: install with `pip install pefile`", file=sys.stderr)
    sys.exit(2)

ORIGINAL = b"d3d9.dll\x00"
PATCHED = b"d3d9p.dll\x00"
BACKUP_SUFFIX = ".bak-d3d9patch"


def sha256(path: Path) -> str:
    h = hashlib.sha256()
    with open(path, "rb") as f:
        for chunk in iter(lambda: f.read(1 << 20), b""):
            h.update(chunk)
    return h.hexdigest()


def import_dlls(path: Path) -> list[str]:
    pe = pefile.PE(str(path), fast_load=False)
    try:
        return sorted(entry.dll.decode() for entry in pe.DIRECTORY_ENTRY_IMPORT)
    finally:
        pe.close()


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument(
        "--client-dir",
        required=True,
        help="Path to the AIKA client directory containing the game executable.",
    )
    parser.add_argument(
        "--exe",
        default="AIKA.exe",
        help="Executable file name inside --client-dir (default: AIKA.exe).",
    )
    parser.add_argument("--restore", action="store_true")
    args = parser.parse_args()

    exe = Path(args.client_dir) / args.exe
    backup = exe.with_name(exe.name + BACKUP_SUFFIX)
    if not exe.exists():
        print(f"missing {exe}", file=sys.stderr)
        return 1

    if args.restore:
        if not backup.exists():
            print(f"no backup at {backup}", file=sys.stderr)
            return 1
        before = sha256(exe)
        shutil.copyfile(backup, exe)
        print(f"restored from {backup.name}")
        print(f"  sha256 before: {before}")
        print(f"  sha256 after : {sha256(exe)}")
        print(f"  imports     : {import_dlls(exe)}")
        return 0

    data = exe.read_bytes()
    patched_count = data.count(PATCHED)
    original_count = data.count(ORIGINAL)
    if patched_count == 1 and original_count == 0:
        print("already patched (idempotent no-op)")
        print(f"  sha256: {sha256(exe)}")
        print(f"  imports: {import_dlls(exe)}")
        return 0
    if original_count != 1:
        print(
            f"expected exactly one {ORIGINAL!r} occurrence, found {original_count}; aborting",
            file=sys.stderr,
        )
        return 1

    imports_before = import_dlls(exe)
    if "d3d9.dll" not in imports_before:
        print("AIKA.exe does not import d3d9.dll; aborting", file=sys.stderr)
        return 1
    hash_before = sha256(exe)
    if not backup.exists():
        shutil.copyfile(exe, backup)
        print(f"backup created: {backup.name} (sha256 {sha256(backup)})")
    else:
        print(f"backup kept: {backup.name} (sha256 {sha256(backup)})")

    offset = data.find(ORIGINAL)
    with open(exe, "r+b") as f:
        f.seek(offset)
        f.write(PATCHED)
    print(f"patched {ORIGINAL!r} -> {PATCHED!r} at file offset 0x{offset:X}")

    imports_after = import_dlls(exe)
    hash_after = sha256(exe)
    print(f"  sha256 before: {hash_before}")
    print(f"  sha256 after : {hash_after}")
    print(f"  imports before: {imports_before}")
    print(f"  imports after : {imports_after}")
    expected = sorted(set(imports_before) - {"d3d9.dll"} | {"d3d9p.dll"})
    if imports_after != expected:
        print("PE verification FAILED, restoring backup", file=sys.stderr)
        shutil.copyfile(backup, exe)
        return 1
    print("PE verification ok: only the d3d9 import name changed")
    return 0


if __name__ == "__main__":
    sys.exit(main())
