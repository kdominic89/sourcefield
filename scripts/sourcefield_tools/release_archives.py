"""Share archive admission and the exact upload inventory across assembly, publication and installation.

Why Python: Release preparation and installation run before a native Sourcefield executable is trusted.
"""

import json
import stat
import zipfile
from collections.abc import Iterator
from contextlib import contextmanager
from pathlib import Path, PurePosixPath

from sourcefield_tools import release as policy
from sourcefield_tools.artifacts import digest_file
from sourcefield_tools.release import (
    TARGETS,
    AssetIdentity,
    ReleaseLock,
    ReleaseMetadata,
    release_metadata,
)
from sourcefield_tools.runtime import RUNTIME_FILES

MAX_MEMBERS = 256
BROWSER_FILES = (*RUNTIME_FILES, "runtime-manifest.json")
METADATA = "release-metadata.json"
LOCK = "sourcefield.lock.json"
CHECKSUMS = "SHA256SUMS"
Inventory = dict[str, tuple[int, str]]


def _check_members(members: list[zipfile.ZipInfo]) -> None:
    """Reject oversized payloads, ambiguous paths and special files before decompressing any member."""
    if len(members) > MAX_MEMBERS or sum(item.file_size for item in members) > policy.MAX_ARCHIVE_BYTES:
        raise ValueError("archive exceeds extraction resource limits")

    seen: set[str] = set()
    for item in members:
        name = PurePosixPath(item.filename)
        mode = item.external_attr >> 16
        if (
            name.is_absolute()
            or not name.parts
            or ".." in name.parts
            or "\\" in item.filename
            or ":" in item.filename
            or item.orig_filename != item.filename
            or str(name) != item.filename
            or item.is_dir()
            or stat.S_IFMT(mode) not in {0, stat.S_IFREG}
            or item.filename.casefold() in seen
        ):
            raise ValueError(f"unsafe archive member: {item.filename}")

        seen.add(item.filename.casefold())


def native_executable(target: str) -> str:
    """Return the sole native payload name for a supported release target."""
    if target not in TARGETS.values():
        raise ValueError(f"unsupported native target: {target}")

    return "sourcefield.exe" if target.endswith("windows-msvc") else "sourcefield"


def _check_payload(bundle: zipfile.ZipFile, expected: ReleaseMetadata) -> None:
    """Require the exact nonempty target payload and its bounded release metadata before extraction."""
    target = expected["target"]
    names = set(bundle.namelist())
    if METADATA not in names:
        raise ValueError(f"missing release member: {METADATA} ({target})")

    for item in bundle.infolist():
        if not item.file_size:
            raise ValueError(f"empty release member: {item.filename} ({target})")

    metadata = bundle.getinfo(METADATA)
    if metadata.file_size > 64 * 1024:
        raise ValueError(f"release metadata exceeds 64 KiB: {target}")

    if json.loads(bundle.read(metadata)) != expected:
        raise ValueError(f"release metadata mismatch: {target}")

    if target == "browser":
        required = {f"runtime/{name}" for name in BROWSER_FILES}
    else:
        required = {native_executable(target)}

    required.add(METADATA)
    missing = required - names
    if missing:
        raise ValueError(f"missing release member: {min(missing)} ({target})")

    unexpected = names - required
    if unexpected:
        raise ValueError(f"unexpected release member: {min(unexpected)} ({target})")


@contextmanager
def checked_archive(path: Path, expected: ReleaseMetadata | None = None) -> Iterator[zipfile.ZipFile]:
    """Apply identical transfer and expansion limits at every release boundary."""
    if path.is_symlink() or not path.is_file():
        raise ValueError(f"expected a regular release archive: {path.name}")

    if path.stat().st_size > policy.MAX_ARCHIVE_BYTES:
        raise ValueError(f"archive exceeds compressed size limit: {path.name}")

    with zipfile.ZipFile(path) as bundle:
        _check_members(bundle.infolist())
        if expected is not None:
            _check_payload(bundle, expected)

        yield bundle


def _check_checksum(path: Path, expected: bytes) -> None:
    """Bind the complete file to its expected checksum lines without reading unbounded input."""
    # WHY: The Windows matrix job writes CRLF while the manifest is assembled on Linux.
    windows = expected.replace(b"\n", b"\r\n")
    if (
        path.is_symlink()
        or not path.is_file()
        or path.stat().st_size > len(windows)
        or path.read_bytes() not in (expected, windows)
    ):
        raise ValueError(f"release checksum mismatch: {path.name}")


def inspect_archive(
    directory: Path,
    target: str,
    source_commit: str,
    release: str,
    *,
    expected_digest: str | None = None,
) -> AssetIdentity:
    """Verify metadata and checksums, binding the publication retry to the originally assembled ZIP."""
    archive = directory / f"sourcefield-{target}.zip"
    with checked_archive(archive, release_metadata(source_commit, release, target)) as bundle:
        # WHY: Assembly checks every member once. Publication authenticates those exact ZIP bytes.
        if expected_digest is None and bundle.testzip() is not None:
            raise ValueError(f"corrupt release archive: {target}")

    digest = digest_file(archive)
    if expected_digest is not None and digest != expected_digest:
        raise ValueError(f"release archive changed after manifest generation: {target}")

    _check_checksum(archive.with_suffix(".zip.sha256"), f"{digest}  {archive.name}\n".encode("ascii"))

    return {"name": archive.name, "sha256": digest}


def checksum_summary(lock: ReleaseLock, lock_path: Path) -> bytes:
    """Generate the canonical release checksums independently of JSON key order."""
    lines = [
        f"{asset['sha256']}  {asset['name']}\n"
        for _, asset in sorted(lock["assets"].items())
    ]

    lines.append(f"{digest_file(lock_path)}  {LOCK}\n")

    return "".join(lines).encode("ascii")


def check_directory(directory: Path, *, assembled: bool) -> None:
    """Reject missing artifacts and refuse symlinks or unexpected files before assembling or uploading."""
    archives = {f"sourcefield-{target}.zip" for target in (*TARGETS.values(), "browser")}
    required = archives | {f"{name}.sha256" for name in archives}
    outputs = {LOCK, CHECKSUMS}
    files: set[str] = set()
    for path in directory.iterdir():
        if path.is_symlink() or not path.is_file() or path.stat().st_nlink > 1:
            raise ValueError(f"expected a regular release file without aliases: {path.name}")

        files.add(path.name)

    if assembled:
        required |= outputs

    if not required.issubset(files) or files - required - outputs:
        raise ValueError("incomplete or unexpected release file inventory")


def verified_candidate(directory: Path, lock: ReleaseLock) -> Inventory:
    """Snapshot approved sizes and digests before any GitHub call or draft mutation."""
    check_directory(directory, assembled=True)
    inventory: Inventory = {}
    for target, asset in lock["assets"].items():
        inspect_archive(
            directory,
            target,
            lock["source_commit"],
            lock["release"],
            expected_digest=asset["sha256"],
        )

        path = directory / asset["name"]
        inventory[path.name] = (path.stat().st_size, f"sha256:{asset['sha256']}")

    _check_checksum(directory / CHECKSUMS, checksum_summary(lock, directory / LOCK))
    for name in [LOCK, CHECKSUMS, *(f"{item['name']}.sha256" for item in lock["assets"].values())]:
        path = directory / name
        inventory[name] = (path.stat().st_size, f"sha256:{digest_file(path)}")

    return inventory
