"""Share the runtime inventory and byte identity across builds, validation and release tooling.

Why Python: These checks run on the build host before the native generator is available.
"""

from __future__ import annotations

import hashlib
import re
import tomllib
from pathlib import Path
from typing import TypedDict


class RuntimeManifest(TypedDict):
    """Bind the compiled runtime inventory to the generator source and version."""

    schema_version: int
    generator_version: str
    source_revision: str
    source_fingerprint: str
    files: dict[str, str]


RUNTIME_FILES = (
    "index.html", "app.css", "activity.js", "app.js", "builtin-icons.js", "details.js", "dom.js",
    "history.js", "icons.js", "model.js", "packages.js", "playback.js", "projects.js",
    "providers.js", "replay.js", "scene.js", "scene-camera.js", "scene-depth.js", "scene-layout.js",
    "scene-renderer.js", "scene-shaders.js", "scene-shapes.js", "search.js", "setup.js", "state.js", "theme.js",
    "favicon.svg", "site.webmanifest",
)
SOURCE_INPUTS = (
    *(f"runtime/{name}" for name in RUNTIME_FILES),
    "crates/sourcefield-core/src/model.rs",
    "scripts/runtime_manifest.py",
    "scripts/sourcefield_tools/runtime.py",
)
MAX_FILE_BYTES = 16 * 1024 * 1024


def read_regular(root: Path, relative: str) -> bytes:
    """Read bounded regular files without allowing symlink substitution in any component."""
    relative_path = Path(relative)
    if relative_path.is_absolute() or ".." in relative_path.parts:
        raise ValueError("runtime input must stay within the bundle")

    path = root
    for component in relative_path.parts:
        path = path / component
        if path.is_symlink():
            raise ValueError(f"symlink in runtime input: {relative}")

    if not path.is_file() or path.stat().st_size > MAX_FILE_BYTES:
        raise ValueError(f"runtime input must be a regular file within 16 MiB: {relative}")

    with path.open("rb") as handle:
        data = handle.read(MAX_FILE_BYTES + 1)

    if len(data) > MAX_FILE_BYTES:
        raise ValueError(f"runtime input grew beyond 16 MiB: {relative}")

    return data


def source_fingerprint(root: Path) -> str:
    """Match build.rs using explicit path/byte lengths, never absolute paths or mtimes."""
    digest = hashlib.sha256(b"sourcefield-runtime-source-v1\0")
    for name in SOURCE_INPUTS:
        encoded = name.encode("ascii")
        data = read_regular(root, name)
        digest.update(len(encoded).to_bytes(8, "big"))
        digest.update(encoded)
        digest.update(len(data).to_bytes(8, "big"))
        digest.update(data)

    return digest.hexdigest()


def create_manifest(root: Path, revision: str = "unreleased") -> RuntimeManifest:
    """Describe the complete current bundle."""
    if revision != "unreleased" and re.fullmatch(r"[0-9a-f]{40}", revision) is None:
        raise ValueError("revision must be a lowercase full commit SHA or unreleased")

    version = tomllib.loads(read_regular(root, "Cargo.toml").decode("utf-8"))["workspace"]["package"]["version"]
    files = {}
    for name in RUNTIME_FILES:
        files[name] = hashlib.sha256(read_regular(root, f"runtime/{name}")).hexdigest()

    return {
        "schema_version": 1,
        "generator_version": version,
        "source_revision": revision,
        "source_fingerprint": source_fingerprint(root),
        "files": files,
    }
