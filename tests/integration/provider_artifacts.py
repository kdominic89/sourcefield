"""Exercise the actual CLI and independent artifact reader with offline synthetic evidence.

Pass --binary and optionally the matching --runtime. An optional fresh --output directory retains
the mixed profile for the browser checks. These fixtures never qualify live providers.
"""

import argparse
import hashlib
import json
import os
import subprocess
import sys
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "scripts"))

from fixture_support import write_readme

PROFILE = """schema_version = 2
[profile]
variant = "personal"
username = "owner"
display_name = "Example"
organization = "example"
headline = "Public tools"
tagline = "Synthetic inventory"
pages_url = "https://owner.github.io/demo/"
source_url = "https://github.com/owner/demo"
[collection]
github_user = "owner"
[render]
width = 1800
height = 1680
"""
DOMAIN = """
[[domains]]
id = "owner"
owner = "owner"
kind = "account"
label = "Example"
anchor = [460.0, 520.0]
summary = "Synthetic profile"
"""
IMPORT = """
[[imports]]
id = "example"
[imports.source]
kind = "local"
path = "organization.toml"
"""
MANIFEST = """schema_version = 2
id = "example"
owner = "example"
label = "Example"
summary = "Synthetic profile"
"""
PROJECT = """
[[projects]]
id = "demo"
label = "Example CLI"
surface_label = "CLI"
visibility = "public"
status = "active"
visual = "project"
summary = "Synthetic project"
repository = "example/demo"
show_in_readme = true
"""
REPORT = """
[distributions.members.report]
repository = "example/demo"
repository_id = 42
reference = "main"
path = "releases/report.json"
workflow = ".github/workflows/test.yml"
"""
REPORTS = {"vscode-marketplace", "winget"}
CHECKSUM = "b" * 64
REVISION = "a" * 40


KIT_GROUPS = (("Base", 4), ("Extensions", 4), ("Adapters", 11), ("MCP", 1))


def grouped_kit() -> list[dict]:
    """Use one independent family large enough to exercise automatic grouping."""
    members = []
    for group, size in KIT_GROUPS:
        for index in range(size):
            name = f"@example/{group.lower()}-{index}"
            members.append({
                "name": name,
                "version": "0.1.0",
                "url": f"https://www.npmjs.com/package/{name}/v/0.1.0",
                "group": group,
            })

    return members


def binding(provider: str, members: list[dict], layout: str, imported: bool) -> str:
    """Bind the same CLI project to any supported provider without creating another circle."""
    domain = "" if imported else 'domain = "owner"'
    text = f"""
[[distributions]]
id = "{provider}"
family = "cli"
project = "demo"
label = "CLI {provider}"
provider = "{provider}"
layout = "{layout}"
{domain}
"""
    for index, member in enumerate(members):
        selector = member.get("selector", "stable" if provider in ("ghcr", "docker-hub") else "latest")
        group = member.get("group", "Core" if index == 0 else "Extensions")
        text += f"""
[[distributions.members]]
name = "{member['name']}"
summary = "Synthetic {provider} member"
selectors = ["{selector}"]
group = "{group}"
"""
        if provider in REPORTS:
            text += REPORT

    return text


def evidence(provider: str) -> dict:
    """Build normalized synthetic facts, including the independent installer manifest revision."""
    if provider in REPORTS:
        revision = "c" * 40
        facts = {
            "digest": CHECKSUM, "revision": revision, "artifacts": ["linux-x64"],
            "evidence": ["github-attestation:v1", "repository:42", "report:" + revision, "producer:" + "d" * 40],
        }
        if provider == "winget":
            facts["revision"] = REVISION
            facts["artifacts"] = ["x64:" + CHECKSUM]
            facts["evidence"].append("winget:installer-manifest")

        return facts

    digest = "sha256:" + CHECKSUM
    image = {"digest": digest, "artifacts": ["linux/amd64@" + digest]}

    return {
        "nuget": {"metrics": [{"kind": "downloads", "period": "lifetime", "value": 0}]},
        "npm": {"metrics": [{"kind": "downloads", "period": "last-week", "value": 7}]},
        "crates-io": {"digest": digest},
        "pypi": {"artifacts": ["Example_Lib.Tools-2.0.0.tar.gz"]},
        "hex": {"digest": digest},
        "opam": {"digest": digest, "revision": REVISION},
        "luarocks": {"revision": "1", "artifacts": ["rockspec"]},
        "github-releases": {"artifacts": ["asset:7"], "evidence": ["repository:42", "release:8", "prerelease:false"]},
        "docker-hub": image,
        "ghcr": image | {"evidence": ["ghcr:orgs"]},
        "mcp-registry": {"evidence": ["status:active"]},
    }.get(provider, {})


def observation(policy: dict, member: dict, version: str) -> dict:
    """Attach the resolved policy digest while sourcing release expectations from separate vectors."""
    raw = json.dumps(policy, ensure_ascii=False, separators=(",", ":")).encode()

    return {
        "distribution": policy["id"], "name": member["name"], "selector": member["selectors"][0],
        "version": version, "status": "live", "observed_at": "2026-01-01T10:00:00Z",
        "revalidated_at": "2026-01-01T11:00:00Z",
        "facts": evidence(policy["provider"]), "verified": False, "authority": hashlib.sha256(raw).hexdigest(),
    }


def invoke(command: list, *, reject: bool = False) -> str:
    """Return diagnostics from the local build with credential inheritance disabled."""
    skip = {"PROFILE_TOKEN", "GITHUB_TOKEN", "GH_TOKEN", "SOURCEFIELD_PRIVATE_COUNTS"}
    env = {key: value for key, value in os.environ.items() if key not in skip}
    result = subprocess.run(command, env=env, capture_output=True, text=True, timeout=30, check=False)

    if bool(result.returncode) != reject:
        raise AssertionError(f"unexpected exit {result.returncode} for {command}: {result.stderr}")

    return result.stderr


def cached_pin(snapshot: Path, fetched_at: str) -> str:
    """Prepare a checked Go pin with a fixed revalidation time for both age checks."""
    capture = json.loads(snapshot.read_bytes())
    pin, = (row for row in capture["observations"] if row["selector"] == row["version"])
    pin["status"] = "fallback"
    pin["facts"]["evidence"] = ["go:module-aware-retractions:v1"]
    pin["revalidated_at"] = "2026-01-01T11:00:00Z"
    capture["fetched_at"] = fetched_at
    snapshot.write_text(json.dumps(capture))

    return pin["version"]


def check_cached_pin(snapshot: Path, generate: list, validate: list) -> None:
    """A dated fallback must survive preview and locked replay without becoming live."""
    version = cached_pin(snapshot, "2026-01-02T22:59:59Z")
    state = snapshot.parents[1] / "assets/profile-state.json"

    diagnostics = invoke(generate)
    invoke(validate)
    original = state.read_bytes()
    invoke([*generate, "--locked"])

    cached = [row for row in json.loads(original)["sections"][0]["rows"] if row["status"] == "fallback"]
    if len(cached) != 1 or cached[0]["version"] != version or "Go retractions unknown" in diagnostics:
        raise AssertionError("offline preview lost the checked fallback pin")

    if state.read_bytes() != original:
        raise AssertionError("locked replay changed the dated fallback")


def reject_expired_pin(snapshot: Path, generate: list) -> None:
    """The preview clock must still enforce the exclusive 36-hour deadline."""
    cached_pin(snapshot, "2026-01-02T23:00:00Z")

    diagnostics = invoke(generate, reject=True)

    if "invalid observation" not in diagnostics:
        raise AssertionError("expired fallback was rejected for an unrelated reason")


def exercise(root: Path, binary: Path, runtime: Path | None, cases: dict, imported: bool) -> None:
    """Generate absent, available and locked variants while retaining the authored membership."""
    directory = root / "config"
    directory.mkdir()
    path = directory / "profile.toml"
    snapshot = directory / "offline-snapshot.json"
    modes = ("compact", "auto", "detailed", "grouped")
    inventory = "".join(binding(provider, rows, modes[index % 4], imported)
                        for index, (provider, rows) in enumerate(cases.items()))
    if imported:
        path.write_text(PROFILE.replace("schema_version = 2", "schema_version = 1") + IMPORT)
        (directory / "organization.toml").write_text(MANIFEST + PROJECT + inventory)
    else:
        position = 'domain = "owner"\nanchor = [780.0, 520.0]\n'
        path.write_text(PROFILE + DOMAIN + PROJECT + position + inventory)

    snapshot.write_text('{"schema_version":1}')
    write_readme(root / "README.md", path)
    cli = [binary, "--root", root]
    generate = [*cli, "generate", "--offline", "--readme", "README.md"]
    validate = [sys.executable, "-B", ROOT / "scripts/validate_artifact.py", "--root", root]
    if runtime:
        generate.extend(["--runtime", runtime])
        validate.append("--require-runtime")

    assets = root / "assets"
    invoke(generate)
    config = json.loads((assets / "resolved-config.json").read_bytes())
    prefix = "example/" if imported else ""
    bindings = config["distributions"]
    if [item["id"] for item in bindings] != [prefix + key for key in cases]:
        raise AssertionError("composed ownership changed")

    rows = [observation(policy, member, expected["version"]) for policy in bindings
            for member, expected in zip(policy["members"], cases[policy["provider"]], strict=True)]
    # Exercise the diagnostic only in the individual pin fixture. Mixed
    # profiles keep the same pin with complete evidence as a negative control.
    unchecked = set(cases) == {"go-modules"}
    if unchecked:
        pin, = (row for row in rows if row["selector"] == row["version"])
        pin["facts"]["evidence"] = ["go:retractions-unchecked:v1"]

    observed = {"schema_version": 2, "observations": rows[::-1], "fetched_at": "2026-01-01T12:00:00Z"}
    snapshot.write_text(json.dumps(observed))

    diagnostics = invoke(generate)

    if diagnostics.count("Go retractions unknown") != int(unchecked):
        raise AssertionError("Go retraction diagnostic does not match the capture")

    if unchecked and pin["name"] in diagnostics:
        raise AssertionError("Go diagnostic exposed a configured module name")

    invoke(validate)
    original = (assets / "profile-state.json").read_bytes()
    state = json.loads(original)
    expected = [member["url"] for members in cases.values() for member in members]
    if [row["url"] for section in state["sections"] for row in section["rows"]] != expected:
        raise AssertionError("provider response order or release target changed")

    for section in state["sections"]:
        counters = evidence(section["provider"]).get("metrics", [])
        if section["project"] != prefix + "demo" or any(
                row["summary"] != f'Synthetic {section["provider"]} member' or row.get("metrics", []) != counters
                for row in section["rows"]):
            raise AssertionError("section lost its project, summary or counters")

    if sum(node["kind"] == "project" for node in state["nodes"]) != 1:
        raise AssertionError("distribution created another project")

    if len(cases) == 1:
        if imported:
            exported = root / "export"
            invoke([*cli, "extract-organization", "--config", path, "--organization", "example",
                    "--destination", exported])
            if (exported / "organization.toml").read_bytes() != (directory / "organization.toml").read_bytes():
                raise AssertionError("imported manifest changed during extraction")

            invoke([binary, "--root", exported, "generate", "--offline", "--config", "profile.toml",
                    "--fallback-snapshot", snapshot])
            restored = json.loads((exported / "assets/profile-state.json").read_bytes())
            if restored["sections"] != state["sections"]:
                raise AssertionError("extracted provider did not recompose identically")

        if unchecked and not imported:
            check_cached_pin(snapshot, generate, validate)
            reject_expired_pin(snapshot, generate)

        return

    kit = next(section for section in state["sections"] if section["id"] == "npm")
    if kit["layout"] != "grouped" or kit["count"] != 20:
        raise AssertionError("auto layout did not group the complete kit")

    groups = [group for group, size in KIT_GROUPS for _ in range(size)]
    if [row["group"] for row in kit["rows"]] != groups:
        raise AssertionError("group totals or ordering changed")

    observed["observations"] = rows
    snapshot.write_text(json.dumps(observed))
    invoke(generate)
    if json.loads((assets / "profile-state.json").read_bytes())["sections"] != state["sections"]:
        raise AssertionError("reversing observation order changed the projection")

    original = (assets / "profile-state.json").read_bytes()
    invoke([*generate, "--locked"])
    invoke(validate)
    if (assets / "profile-state.json").read_bytes() != original:
        raise AssertionError("locked replay changed the state")

    record = assets / "generation-record.json"
    provenance = record.read_bytes()
    altered = json.loads(provenance)
    altered["inputs"]["render-snapshot.json"] = "0" * 64
    record.write_text(json.dumps(altered))
    try:
        invoke(validate, reject=True)
        invoke([*generate, "--locked"], reject=True)
        if (assets / "profile-state.json").read_bytes() != original:
            raise AssertionError("altered replay digest replaced the last generation")
    finally:
        record.write_bytes(provenance)

    # WHY: Rejection must occur before an invalid source can replace a valid generated profile.
    authored = path.read_text()
    for before, after in [('provider = "nuget"', 'provider = "foreign"'),
                          ('provider = "nuget"', 'provider = "nuget"\nsource = "https://example.org"')]:
        path.write_text(authored.replace(before, after, 1))
        try:
            invoke(generate, reject=True)
            if (assets / "profile-state.json").read_bytes() != original:
                raise AssertionError("invalid input replaced the last generation")
        finally:
            path.write_text(authored)

    path.write_text(authored.replace("width = 1800", "width = 1200"))
    try:
        invoke(generate)
        invoke(validate)
        narrow = json.loads((assets / "profile-state.json").read_bytes())
        if narrow["sections"] != state["sections"]:
            raise AssertionError("narrow width changed the selected provider rows")
    finally:
        path.write_text(authored)

    invoke(generate)
    invoke(validate)
    print(f"Mixed projection and replay passed for {len(cases)} providers and {len(expected)} destinations", flush=True)


def main() -> None:
    """Keep transient cases isolated. Only an explicit output directory retains authored fixtures."""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=Path, required=True)
    parser.add_argument("--runtime", type=Path)
    parser.add_argument("--output", type=Path)
    args = parser.parse_args()
    print("Runtime check with the browser modules" if args.runtime else "Source-only preview check", flush=True)
    cases = {}
    for case in json.loads((ROOT / "tests/support/provider-links.json").read_bytes()):
        if case["url"]:
            cases.setdefault(case["provider"], []).append(case)

    if len(cases) != 18:
        raise AssertionError("missing provider examples")

    with tempfile.TemporaryDirectory() as temporary:
        work = Path(temporary).resolve()
        mixed = args.output.resolve() if args.output else work / "mixed"
        mixed.mkdir()
        exercise(mixed, args.binary, args.runtime, {**cases, "npm": grouped_kit()}, False)
        for provider, rows in cases.items():
            for imported in (False, True):
                destination = work / f"{provider}-{imported}"
                destination.mkdir()
                exercise(destination, args.binary, args.runtime, {provider: rows}, imported)

    print("Individual personal and imported projections passed for all 18 providers")


if __name__ == "__main__":
    main()
