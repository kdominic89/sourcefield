#!/usr/bin/env python3
"""Verify that a site of an earlier release upgrades through two fresh-checkout publication cycles."""

from __future__ import annotations

import argparse
import json
import shutil
import subprocess
import tempfile
from pathlib import Path

from consumer_candidate import candidate
from consumer_publish import apply_candidate
from fixture_support import write_readme
from sourcefield_tools.artifacts import digest_file

# Browser files that releases before 0.3.0 generated. Consumers ignored the compiled one in Git.
RETIRED_IGNORED = "docs/pkg/sourcefield_wasm_bg.wasm"
RETIRED_TRACKED = "docs/simulation-fallback.js"


def git(root: Path, *arguments: str) -> str:
    """Run Git only inside the temporary fixture and return checked text output."""
    return subprocess.run(
        ["git", "-c", "user.name=Fixture", "-c", "user.email=fixture@example.invalid",
         "-c", "commit.gpgsign=false", *arguments],
        cwd=root, check=True, capture_output=True, text=True,
    ).stdout.strip()


def seed_consumer(root: Path, seed: Path) -> None:
    """Create a synthetic consumer with explicit byte-preserved captured observations."""
    shutil.copytree(root / "config", seed / "config")
    (seed / "assets").mkdir()
    # The wrapper reads retained consumer observations, not the initial authoring seed.
    # Copy fixture bytes unchanged so this gate also detects offline capture rewriting.
    shutil.copyfile(root / "config/offline-snapshot.json", seed / "assets/source-snapshot.json")
    # A retained capture is generated output. Model its existing ownership as real consumers do,
    # instead of asking generation to adopt an unrelated authored file.
    ownership = {
        "schema_version": 1,
        "files": {"assets/source-snapshot.json": digest_file(seed / "assets/source-snapshot.json")},
        "authored_files": {},
    }

    for name in (RETIRED_IGNORED, RETIRED_TRACKED):
        (seed / name).parent.mkdir(parents=True, exist_ok=True)
        (seed / name).write_bytes(b"earlier runtime")
        ownership["files"][name] = digest_file(seed / name)

    (seed / ".gitignore").write_text("/docs/pkg/\n", encoding="utf-8")
    (seed / ".sourcefield-owned.json").write_text(json.dumps(ownership), encoding="ascii")
    write_readme(seed / "README.md", seed / "config/profile.toml")


def require_capture(root: Path, expected: bytes) -> None:
    """Reject missing or rewritten observations at each real publication boundary."""
    if (root / "assets/source-snapshot.json").read_bytes() != expected:
        raise AssertionError("publication changed the retained synthetic capture")


def require_upgrade(checkout: Path) -> None:
    """Require the current browser files and no trace of the earlier ones."""
    owned = json.loads((checkout / ".sourcefield-owned.json").read_text(encoding="utf-8"))["files"]

    if "docs/scene.js" not in owned or not (checkout / "docs/scene.js").is_file():
        raise AssertionError("publication did not generate the browser runtime")

    for name in (RETIRED_IGNORED, RETIRED_TRACKED):
        if name in owned or (checkout / name).exists():
            raise AssertionError(f"publication kept a retired browser file: {name}")


def verify(root: Path, binary: Path) -> None:
    """Publish twice through local Git transport and check the browser runtime."""
    with tempfile.TemporaryDirectory(prefix="sourcefield-publication-") as temporary:
        workspace = Path(temporary).resolve()
        remote = workspace / "remote.git"
        git(workspace, "init", "--bare", "--initial-branch=main", str(remote))
        seed = workspace / "seed"
        git(workspace, "clone", str(remote), str(seed))
        seed_consumer(root, seed)
        expected_capture = (root / "config/offline-snapshot.json").read_bytes()
        git(
            seed, "add", "config", "assets/source-snapshot.json",
            ".sourcefield-owned.json", ".gitignore", RETIRED_TRACKED, "README.md",
        )
        git(seed, "commit", "-m", "test: initialize publication fixture")
        git(seed, "push", "origin", "main")
        installation = workspace / "installation"
        installation.mkdir()
        shutil.copyfile(binary, installation / binary.name)
        (installation / binary.name).chmod(0o755)
        shutil.copytree(root / "runtime", installation / "runtime")

        for cycle in range(2):
            checkout = workspace / f"checkout-{cycle}"
            git(workspace, "clone", str(remote), str(checkout))
            require_capture(checkout, expected_capture)
            revision = git(checkout, "rev-parse", "HEAD")
            output = workspace / f"candidate-{cycle}"
            candidate(checkout, output, installation, "config/profile.toml", ["README.md"], True, False)
            require_capture(output, expected_capture)
            apply_candidate(checkout, output, revision, "main")
            require_capture(checkout, expected_capture)
            require_upgrade(checkout)

            # The second identical generation may be a legitimate no-op.
            changes = git(checkout, "diff", "--cached", "--name-only")
            if changes:
                git(checkout, "commit", "-m", "test: publish generated fixture")
                git(checkout, "push", "origin", "main")

        print("PUBLICATION OK: two fresh clones replaced the earlier runtime and preserved capture bytes")


def main() -> int:
    """Select an already rebuilt native executable; never build or publish a real profile."""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=Path, required=True)
    args = parser.parse_args()
    verify(Path(__file__).resolve().parents[1], args.binary.resolve())

    return 0


if __name__ == "__main__":
    raise SystemExit(main())
