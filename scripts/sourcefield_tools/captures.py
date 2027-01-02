"""Check archived identities, immutable input roles and replay evidence without network access."""

from __future__ import annotations

import hashlib
import math
import re
import tomllib
from pathlib import Path

from sourcefield_tools.artifacts import digest_file, load_json, require
from sourcefield_tools.authoring import organization_view
from sourcefield_tools.distributions import validate_distributions, validate_package_totals, validate_sections
from sourcefield_tools.history import read_history
from sourcefield_tools.observations import validate_projection_inputs, validate_snapshot
from sourcefield_tools.timeline import validate_timeline

ROLES = {
    "resolved-config.json", "source-snapshot.json", "render-snapshot.json",
    "import-capture.json", "layout.json", "profile-state.json",
}
# Technologies lead to sites of their own. Everything else is published on GitHub or NuGet.
_PUBLICATION_LINK = r"https://(?:github\.com|www\.nuget\.org)/[a-zA-Z0-9._/-]+"
_LINKS = {"technology": r"https://[a-zA-Z0-9-]+(?:\.[a-zA-Z0-9-]+)+(?:/[^\s<>\"'\\]*)?"}


def safe_link(node: dict) -> bool:
    """Accept only the destinations that an entry of this kind can have."""
    url = node["url"]

    return (re.fullmatch(_LINKS.get(node.get("kind"), _PUBLICATION_LINK), url) is not None
            and not {"", ".", ".."}.intersection(url.removesuffix("/").split("/")[3:]))


def _recorded(state: dict) -> None:
    """Check an earlier state on its own, because it may belong to a different layout."""
    require(type(state["schema_version"]) is int and state["schema_version"] in (3, 4)
            and re.fullmatch("[0-9A-F]{16}", state["semantic_hash"]), "invalid history state")
    require(len(state["nodes"]) <= 512 and len(state["edges"]) <= 8192, "history graph is too large")

    ids = {node["id"] for node in state["nodes"]}
    require(len(ids) == len(state["nodes"]) and all(edge["from"] in ids and edge["to"] in ids
                                                    for edge in state["edges"]), "invalid history graph")
    for node in state["nodes"]:
        require(all(math.isfinite(node[key]) for key in ("x", "y", "radius")) and node["radius"] > 0,
                "invalid history geometry")
        if node.get("url") is not None:
            require(node.get("visibility") != "private-abstract" and safe_link(node), "unsafe history link")

    validate_sections(state)
    validate_package_totals(state)


def validate_history(directory: Path) -> None:
    """Restore and check every earlier state and the daily numbers."""
    require(not directory.is_symlink(), "history cannot be a symbolic link")
    if not directory.exists():
        return

    *states, timeline = read_history(directory / "history.jsonl")
    for state in states:
        _recorded(state)

    validate_timeline(timeline)


def _resolved_distribution(authored: dict, scope: str = "") -> dict:
    """Expand only documented input defaults and the selected organization namespace."""
    defaults = {"domain": "", "project": None, "source": "public", "layout": "auto",
                "manifest": None, "members": [], "enabled": True}
    binding = defaults | authored
    if scope:
        require(binding["domain"] in {"", scope}, "foreign distribution domain")
        binding["domain"] = scope
        for key in ("id", "family", "project"):
            if binding[key]:
                binding[key] = scope + "/" + binding[key]

    if not binding.get("transitions"):
        binding.pop("transitions", None)

    if binding["manifest"]:
        binding["manifest"] = {"allowed": []} | binding["manifest"]

    defaults = {"label": "", "selectors": [], "group": "", "target": None, "planned": False, "report": None}
    binding["members"] = [defaults | item for item in binding["members"]]
    for member in binding["members"]:
        if member["report"]:
            member["report"] = {"allowed": []} | member["report"]

    return binding


def _icons(item: dict) -> int:
    """Check the captured icon files of one organization and return their size in bytes."""
    icons = item.get("icons", {})
    remote = item["source"]["kind"] == "remote"
    require(len(icons) <= 256, "too many captured icons")
    size = 0
    for name, icon in icons.items():
        raw = icon["text"].encode("utf-8")
        size += len(raw)
        require(set(icon) == {"digest", "text"} | ({"blob"} if remote else set())
                and hashlib.sha256(raw).hexdigest() == icon["digest"]
                and (not remote or re.fullmatch("[0-9a-fA-F]{40}", icon["blob"])),
                "captured icon mismatch: " + name)

    return size


def _imports(authored: dict, config: dict, capture: dict) -> None:
    """Bind captured manifest bytes to the declared organization and source in import order."""
    imports = authored.get("imports", [])
    require(set(capture) == {"schema_version", "imports"} and type(capture["schema_version"]) is int
            and capture["schema_version"] == 1 and len(capture["imports"]) == len(imports) <= 32,
            "invalid organization capture inventory")
    distributions = [_resolved_distribution(item) for item in authored.get("distributions", [])]
    budget = 8 * 1024 * 1024
    for source, item in zip(imports, capture["imports"]):
        raw = item["manifest"].encode("utf-8")
        budget -= len(raw) + _icons(item)
        require(budget >= 0 and len(raw) <= 1024 * 1024 and item["id"] == source["id"]
                and item["source"] == source["source"] and hashlib.sha256(raw).hexdigest() == item["digest"],
                "organization capture source or digest mismatch")
        if item["source"]["kind"] == "remote":
            require(item["repository"].lower() == item["source"]["repository"].lower()
                    and re.fullmatch("[0-9a-fA-F]{40}", item["commit"]), "invalid remote organization revision")

        manifest = organization_view(tomllib.loads(item["manifest"]))
        validate_distributions(manifest)
        require(manifest["id"] == item["id"], "organization capture identity mismatch")
        distributions.extend(_resolved_distribution(value, item["id"]) for value in manifest.get("distributions", []))

    require(config.get("distributions", []) == distributions, "resolved distribution differs from authored policy")


def _producer(record: dict, state: dict, docs: Path) -> None:
    """Cross-check the producer visible to browser users and any compiled runtime."""
    meta = load_json(docs / "build-meta.json")
    identity = ("generator_version", "source_revision", "generator_fingerprint")
    require(all(meta[key] == record[key] for key in identity)
            and re.fullmatch(r"[0-9]+\.[0-9]+\.[0-9]+(?:[-+][a-zA-Z0-9.+-]+)?", record["generator_version"])
            and re.fullmatch("unreleased|[0-9a-f]{40}", record["source_revision"])
            and re.fullmatch("[0-9a-f]{64}", record["generator_fingerprint"]), "generation producer mismatch")
    require(all(meta[key] == state[key] for key in ("semantic_hash", "mode", "generated_at"))
            and meta["node_count"] == len(state["nodes"]) and meta["edge_count"] == len(state["edges"]),
            "generation metadata differs from state")
    if (docs / "runtime-manifest.json").exists():
        runtime = load_json(docs / "runtime-manifest.json")
        require(all(runtime[key] == record[key] for key in ("generator_version", "source_revision")),
                "runtime and generator identity mismatch")


def validate_generation(path: Path, authored: dict, config: dict, state: dict, assets: Path, docs: Path) -> None:
    """Bind all six roles before interpreting observations. Standalone legacy previews have no record."""
    record_path = assets / "generation-record.json"
    if not record_path.exists() and not record_path.is_symlink() and not (assets / "resolved-config.json").exists():
        complete = not any((assets / name).exists() for name in ("import-capture.json", "layout.json",
                                                               "render-snapshot.json"))
        require(complete and config["schema_version"] == 1 and state["schema_version"] == 3,
                "generation record missing")
        return

    record = load_json(record_path)
    require(set(record) == {"schema_version", "generator_version", "source_revision", "generator_fingerprint",
                            "authored_config_sha256", "inputs"} and set(record["inputs"]) == ROLES,
            "generation input inventory mismatch")
    require(record["authored_config_sha256"] == digest_file(path), "generation authored digest mismatch")
    for name in sorted(ROLES):
        role = assets / name
        require(not role.is_symlink() and role.is_file() and role.stat().st_size <= 16 * 1024 * 1024
                and record["inputs"][name] == digest_file(role), f"generation digest mismatch for {name}")

    _producer(record, state, docs)
    _imports(authored, config, load_json(assets / "import-capture.json"))
    for point in load_json(assets / "layout.json").values():
        require(isinstance(point, list) and len(point) == 2 and all(math.isfinite(v) for v in point),
                "invalid retained placement")

    source = load_json(assets / "source-snapshot.json")
    render = load_json(assets / "render-snapshot.json")
    providers = config["schema_version"] == 2 or render["schema_version"] == 2
    require(type(record["schema_version"]) is int and record["schema_version"] == (3 if providers else 2),
            "unsupported generation record schema")
    # Observations store only a distribution ID. Derive the token limit from the binding,
    # never from a name like formula/example that other registries can also publish.
    registry = {binding["id"]: binding["provider"] for binding in config.get("distributions", [])}

    validate_snapshot(source, registry)
    validate_snapshot(render, registry)
    validate_projection_inputs(config, state, render)
