#!/usr/bin/env python3
"""Compatibility shim for the Rust hyde-system-update query implementation.

The read-only update path (--available, count-updates, list-updates, which)
is implemented in Source/system-update. Package installation/upgrade actions
are intentionally not supported by the read-only checker.
"""

from __future__ import annotations

import os
import shutil
import sys


def find_binary() -> str | None:
    override = os.environ.get("HYDE_SYSTEM_UPDATE_BIN")
    if override and os.access(override, os.X_OK):
        return override
    found = shutil.which("hyde-system-update")
    if found:
        return found
    candidate = os.path.expanduser("~/.local/bin/hyde-system-update")
    if os.access(candidate, os.X_OK):
        return candidate
    return None


def main() -> None:
    binary = find_binary()
    if binary is None:
        print(
            "pm: hyde-system-update not found; build it with "
            "Scripts/install_system_update.sh",
            file=sys.stderr,
        )
        raise SystemExit(127)
    os.execv(binary, [binary, "pm", *sys.argv[1:]])


if __name__ == "__main__":
    main()
