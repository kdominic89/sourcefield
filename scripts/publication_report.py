"""Project an authorized Microsoft publisher check into a public attestation subject.

Run only inside the reviewed producer workflow. The collector never invokes these tools.
"""

import argparse
import json
import os
import re
import shutil
import subprocess
import tempfile
from datetime import UTC, datetime
from pathlib import Path

TOKEN = re.compile(r"[A-Za-z0-9][A-Za-z0-9_.+-]{0,127}")
SOURCE = "https://cdn.winget.microsoft.com/cache"
MARKET = "https://marketplace.visualstudio.com"
MAX_BYTES = 8 * 1024 * 1024


def require(condition: bool) -> None:
    """Never include producer output, tenant data or process arguments in errors."""
    if not condition:
        raise ValueError("unrecognized publication evidence")


def unique(pairs: list) -> dict:
    """Reject duplicate keys before projecting CLI JSON."""
    result = dict(pairs)
    require(len(result) == len(pairs))
    return result


def read(*args: str) -> str:
    """Capture only a successful bounded UTF-8 CLI result."""
    executable = shutil.which(args[0])
    require(executable is not None)
    with tempfile.TemporaryFile() as output:
        subprocess.run(
            [executable, *args[1:]],
            stdin=subprocess.DEVNULL,
            stdout=output,
            stderr=subprocess.DEVNULL,
            check=True,
            timeout=60,
        )
        require(0 < output.tell() <= MAX_BYTES)
        output.seek(0)
        return output.read().decode("utf-8-sig")


def listing(version: str, target: str = "", prerelease: bool = False) -> dict:
    """Keep exclusively public version and platform identifiers."""
    require(bool(TOKEN.fullmatch(version)))
    require(isinstance(target, str) and (target == "" or bool(TOKEN.fullmatch(target))))
    return {"version": version, "target": target, "prerelease": prerelease}


def listing_flags(value: int | str) -> set[str]:
    """Accept the documented Azure Gallery bitmask and its serialized flag names."""
    known = {
        "disabled": 1,
        "builtin": 2,
        "validated": 4,
        "trusted": 8,
        "paid": 16,
        "public": 256,
        "multiversion": 512,
        "system": 1024,
        "preview": 2048,
        "unpublished": 4096,
        "trial": 8192,
        "locked": 16384,
        "hidden": 32768,
    }
    if isinstance(value, int):
        require(value >= 0 and not value & ~sum(known.values()))
        return {flag for flag, bit in known.items() if value & bit}

    require(isinstance(value, str))
    flags = {part.strip().lower() for part in value.split(",")}
    require(flags <= known.keys())
    return flags


def marketplace(name: str) -> list:
    """Bind the public publisher, extension and each listed platform."""
    require(bool(re.fullmatch(r"[a-zA-Z0-9][a-zA-Z0-9-]*\.[a-zA-Z0-9][a-zA-Z0-9-]*", name)))
    result = json.loads(read("vsce", "show", name, "--json"), object_pairs_hook=unique)
    publisher, extension = name.split(".")
    require(result["publisher"]["publisherName"] == publisher and result["extensionName"] == extension)
    visibility = listing_flags(result["flags"])
    require("public" in visibility and "validated" in visibility)
    require(not visibility.intersection({"disabled", "unpublished", "locked", "hidden"}))
    require(isinstance(result["versions"], list))
    versions = []
    for item in result["versions"]:
        properties = item.get("properties", [])
        require(isinstance(properties, list))
        flags = [p["value"] for p in properties if p["key"] == "Microsoft.VisualStudio.Code.PreRelease"]
        require(flags in ([], ["true"], ["false"]))
        version_flags = item.get("flags")
        require(version_flags in (1, 3, "validated", "validated, prerelease"))
        preview = flags == ["true"] or version_flags in (3, "validated, prerelease")
        versions.append(listing(item["version"], item.get("targetPlatform", ""), preview))
    return versions


def winget(name: str) -> list:
    """Use a controlled English Windows image with the public community source."""
    require(os.name == "nt" and bool(re.fullmatch(r"[a-zA-Z0-9_-]+(?:\.[a-zA-Z0-9_-]+)+", name)))
    source = json.loads(read("winget", "source", "export", "winget"), object_pairs_hook=unique)
    require(source["Arg"] == SOURCE and source["Name"] == "winget")
    require(source["Identifier"] == "Microsoft.Winget.Source_8wekyb3d8bbwe")
    require(source["Type"] == "Microsoft.PreIndexed.Package")
    read("winget", "source", "update", "--name", "winget", "--disable-interactivity")
    output = read(
        "winget", "show", "--source", "winget", "--id", name, "--exact", "--versions", "--disable-interactivity"
    )
    return catalog_versions(output, name)


def catalog_versions(output: str, name: str) -> list:
    """Reject prompts, partial tables, unrelated packages and changed result formats."""
    lines = [line.strip() for line in output.splitlines() if line.strip()]
    require(len(lines) >= 4 and bool(re.fullmatch(r"Found [^\[\]]+ \[" + re.escape(name) + r"\]", lines[0])))
    require(lines[1] == "Version" and bool(re.fullmatch(r"-{7,}", lines[2])))
    return [listing(version) for version in lines[3:]]


def produce(provider: str, name: str, refresh_id: str) -> dict:
    """A failed check cannot create a fresh subject, including a negative one."""
    require(provider in {"winget", "vscode-marketplace"})
    require(bool(TOKEN.fullmatch(refresh_id)) and 16 <= len(refresh_id) <= 128)
    require(0 < len(name) <= 128)
    repository = os.environ["GITHUB_REPOSITORY"]
    workflow = os.environ["GITHUB_WORKFLOW_REF"].removeprefix(repository + "/")
    workflow, reference = workflow.split("@")
    require(reference == os.environ["GITHUB_REF"] and reference.startswith("refs/heads/"))
    require(bool(re.fullmatch(r"\.github/workflows/[A-Za-z0-9_-]+\.ya?ml", workflow)))
    require(bool(re.fullmatch(r"[a-f0-9]{40}", os.environ["GITHUB_SHA"])))
    versions = winget(name) if provider == "winget" else marketplace(name)
    require(len(versions) <= 4096)
    require(len({(row["version"], row["target"]) for row in versions}) == len(versions))
    return {
        "schema_version": 1,
        "provider": provider,
        "source": SOURCE if provider == "winget" else MARKET,
        "name": name,
        "repository": repository,
        "repository_id": int(os.environ["GITHUB_REPOSITORY_ID"]),
        "source_commit": os.environ["GITHUB_SHA"],
        "workflow": workflow,
        "refresh_id": refresh_id,
        "observed_at": datetime.now(UTC).isoformat(timespec="seconds"),
        "versions": versions,
    }


def main() -> int:
    """Write a new file to prevent accidental reuse after a failed producer run."""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--provider", choices=("vscode-marketplace", "winget"), required=True)
    parser.add_argument("--name", required=True)
    parser.add_argument("--refresh-id", required=True)
    parser.add_argument("--out", type=Path, required=True)
    args = parser.parse_args()
    try:
        report = produce(args.provider, args.name, args.refresh_id)
        data = (json.dumps(report, sort_keys=True) + "\n").encode("ascii")
        require(len(data) <= 1024 * 1024)
        with args.out.open("xb") as output:
            output.write(data)
    except (ValueError, KeyError, TypeError, OSError, subprocess.SubprocessError):
        raise SystemExit("public upstream check failed") from None
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
