"""Bounded artifact hashing and host-independent archive metadata."""

import hashlib
import json
import zipfile
from pathlib import Path


def digest_file(path: Path) -> str:
    """Hash bounded chunks rather than loading a release archive into memory."""
    result = hashlib.sha256()
    with path.open("rb") as source:
        for block in iter(lambda: source.read(1024 * 1024), b""):
            result.update(block)

    return result.hexdigest()


def zip_info(name: str, executable: bool = False) -> zipfile.ZipInfo:
    """Normalize timestamps and permissions instead of inheriting host metadata."""
    info = zipfile.ZipInfo(name, date_time=(1980, 1, 1, 0, 0, 0))
    info.create_system = 3
    info.external_attr = (0o100755 if executable else 0o100644) << 16
    # Stored entries avoid compressor-version drift across build hosts.
    info.compress_type = zipfile.ZIP_STORED

    return info


def require(condition: bool, message: str) -> None:
    """Reject an invariant violation with context suitable for a candidate-build report."""
    if not condition:
        raise AssertionError(message)


def require_file(path: Path) -> None:
    """Check each path component before reading any generated artifact."""
    require(not path.is_symlink() and not any(parent.is_symlink() for parent in path.parents),
            f"required file must not traverse a symlink: {path}")
    require(path.is_file(), f"missing required artifact file: {path}")


def _unique_pairs(pairs: list) -> dict:
    """A duplicate property can conceal a conflicting role or subject."""
    result = dict(pairs)
    require(len(result) == len(pairs), "duplicate JSON property")

    return result


def _invalid_number(value: str) -> None:
    """Reject nonstandard constants accepted by the default JSON parser."""
    raise AssertionError("invalid JSON number")


def load_json(path: Path) -> dict:
    """Read one bounded, uniquely keyed JSON document without following links."""
    require(not path.is_symlink() and path.is_file(), "JSON artifact must be a regular file")
    limit = 16 * 1024 * 1024
    with path.open("rb") as handle:
        raw = handle.read(limit + 1)

    require(len(raw) <= limit, "artifact exceeds 16 MiB")

    return parse_json(raw, path)


def parse_json(raw: bytes, name: object) -> dict:
    """Parse one uniquely keyed JSON object."""
    try:
        document = json.loads(raw.decode("utf-8"), object_pairs_hook=_unique_pairs, parse_constant=_invalid_number)
    except (UnicodeError, json.JSONDecodeError, RecursionError) as error:
        raise AssertionError(f"invalid JSON {name}") from error

    require(isinstance(document, dict), "artifact must be a JSON object")

    return document
