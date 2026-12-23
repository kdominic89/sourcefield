#!/usr/bin/env python3
"""Install an exact, authenticated Sourcefield release without executing unverified code.

Why Python: The installer runs before a verified Sourcefield executable exists.
"""

from __future__ import annotations

import argparse
import json
import platform
import shutil
import subprocess
import tempfile
from pathlib import Path

from sourcefield_tools.release import (
    TARGETS,
    ReleaseLock,
    ReleaseMetadata,
    read_lock,
    release_metadata,
    verify_asset,
)
from sourcefield_tools.release_archives import checked_archive, native_executable


def extract_archive(archive: Path, destination: Path, expected: ReleaseMetadata | None = None) -> None:
    """Extract bounded plain files, rejecting links, aliases and filesystem escapes."""
    if destination.exists() or destination.is_symlink():
        raise ValueError("extraction destination must not exist")

    with checked_archive(archive, expected) as bundle:
        destination.mkdir(parents=True)
        for item in bundle.infolist():
            target = destination / item.filename
            target.parent.mkdir(parents=True, exist_ok=True)
            with bundle.open(item) as source, target.open("xb") as output:
                shutil.copyfileobj(source, output, length=1024 * 1024)

            target.chmod(0o755 if item.filename == "sourcefield" else 0o644)


def install(lock: ReleaseLock, destination: Path, target: str) -> Path:
    """Verify both assets before installing a complete CLI and browser pair."""
    executable_name = native_executable(target)

    if destination.exists() or destination.is_symlink():
        raise ValueError(
            "installation destination must not exist; keep previous installations intact"
        )

    destination.parent.mkdir(parents=True, exist_ok=True)
    subprocess.run(
        ["gh", "release", "verify", lock["release"], "--repo", lock["repository"]],
        check=True,
    )
    with tempfile.TemporaryDirectory(
        prefix=".sourcefield-install-", dir=destination.parent
    ) as temporary:
        staging = Path(temporary)
        for identity in (target, "browser"):
            asset = lock["assets"][identity]
            subprocess.run(
                [
                    "gh",
                    "release",
                    "download",
                    lock["release"],
                    "--repo",
                    lock["repository"],
                    "--pattern",
                    asset["name"],
                    "--dir",
                    str(staging),
                ],
                check=True,
            )
            verify_asset(lock, staging / asset["name"], identity)

        complete = staging / "complete"
        for tree, identity in ((complete, target), (staging / "browser", "browser")):
            expected = release_metadata(lock["source_commit"], lock["release"], identity)
            extract_archive(staging / lock["assets"][identity]["name"], tree, expected)

        executable = complete / executable_name
        version = subprocess.run(
            [str(executable), "--version"], check=True, capture_output=True, text=True
        ).stdout.strip()

        if version != f"sourcefield {lock['release'][1:]}":
            raise ValueError(
                "native executable version differs from the verified release"
            )

        shutil.move(str(staging / "browser/runtime"), complete / "runtime")
        (complete / "sourcefield.lock.json").write_text(
            json.dumps(lock, indent=2) + "\n", encoding="utf-8"
        )
        complete.rename(destination)

    return destination / executable_name


def main() -> int:
    """Install a pinned release; never resolve a moving latest version."""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--lock", type=Path, required=True)
    parser.add_argument("--destination", type=Path, required=True)
    parser.add_argument("--target", choices=sorted(set(TARGETS.values())))
    args = parser.parse_args()
    target = args.target or TARGETS.get((platform.system(), platform.machine()))
    if target is None:
        parser.error(
            "unsupported platform; specify a supported --target or build from source"
        )

    executable = install(read_lock(args.lock), args.destination.absolute(), target)
    print(executable)

    return 0


if __name__ == "__main__":
    raise SystemExit(main())
