#!/usr/bin/env python3
"""Reject personal home-directory paths in tracked text files."""

import re
import subprocess
import sys
from pathlib import Path


# Match concrete user directory names, but allow documented placeholders such
# as <user>. Repeated separators also cover escaped paths in JSON and source.
LOCAL_HOME = re.compile(
    r"(?i)(?:[a-z]:[\\/]+users[\\/]+|(?<![a-z])/(?:home|users)/)"
    r"(?![<{$%])[^\\/\s\"'`<>]+"
)


def find_local_paths(text: str) -> list[int]:
    """Return line numbers containing concrete home-directory paths."""
    return [number for number, line in enumerate(text.splitlines(), 1) if LOCAL_HOME.search(line)]


def main() -> int:
    paths = subprocess.check_output(["git", "ls-files", "-z"]).split(b"\0")
    violations = []
    for raw in paths:
        if not raw:
            continue
        path = Path(raw.decode("utf-8", errors="surrogateescape"))
        if path.is_symlink() or not path.is_file():
            continue
        data = path.read_bytes()
        if b"\0" in data:
            continue
        for line in find_local_paths(data.decode("utf-8", errors="replace")):
            violations.append(f"{path.as_posix()}:{line}")
    if violations:
        print("Personal home-directory paths detected:", file=sys.stderr)
        for violation in violations:
            print(violation, file=sys.stderr)
        return 1
    print("No personal home-directory paths found in tracked text files.")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
