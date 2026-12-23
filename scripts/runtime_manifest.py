#!/usr/bin/env python3
"""Bind a freshly built browser bundle to its native generator source inputs.

This manifest proves local bundle agreement, not publisher authenticity. Release
consumers must additionally verify the release and build attestations.

Why Python: The host must be able to identify a runtime without executing its contents.
"""

from __future__ import annotations

import argparse
import json
import os
from pathlib import Path

from sourcefield_tools.runtime import create_manifest


def main() -> int:
    """Write a deterministic manifest with an explicit local or released revision."""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--root", type=Path, default=Path(__file__).resolve().parents[1])
    parser.add_argument("--revision", default=os.environ.get("SOURCEFIELD_SOURCE_COMMIT", "unreleased"))
    parser.add_argument("--output", type=Path)
    args = parser.parse_args()
    root = args.root.resolve()
    destination = args.output or root / "runtime/runtime-manifest.json"
    manifest = create_manifest(root, args.revision)
    if destination.is_symlink():
        raise ValueError("manifest destination must not be a symlink")

    destination.write_text(json.dumps(manifest, indent=2, sort_keys=True) + "\n", encoding="ascii")
    print(f"Runtime manifest: {destination} ({manifest['source_fingerprint']})")

    return 0


if __name__ == "__main__":
    raise SystemExit(main())
