"""Reconstruct trusted public destinations and inventories without calling the generator."""

from __future__ import annotations

import re
from urllib.parse import quote

from sourcefield_tools.artifacts import require

LIVE = {"live", "fallback"}
MAX_DISTRIBUTIONS = 512
PACKAGE_PROVIDERS = {
    "nuget", "npm", "crates-io", "pypi", "go-modules", "packagist", "hex", "opam", "luarocks", "maven-central",
}
FAILURES = {"missing", "withdrawn", "unavailable", "invalid"}
PROVIDERS = {
    "nuget": "NuGet", "npm": "npm", "crates-io": "crates.io", "pypi": "PyPI", "go-modules": "Go modules",
    "packagist": "Packagist", "hex": "Hex", "opam": "opam", "luarocks": "LuaRocks",
    "maven-central": "Maven Central", "github-releases": "GitHub Releases", "ghcr": "GitHub Container Registry",
    "docker-hub": "Docker Hub", "vscode-marketplace": "VS Code Marketplace", "open-vsx": "Open VSX",
    "homebrew": "Homebrew", "winget": "WinGet", "mcp-registry": "MCP Registry",
}
_PART = r"(?!\.{1,2}(?:/|:|$))[a-zA-Z0-9._-]+"
_NPM = r"[a-z0-9-][a-z0-9._-]*"
_GO_HOST = r"(?!-)[a-z0-9-]+(?:\.[a-z0-9-]+)+"
# Go excludes Windows short names only before the first dot in each component.
_GO_PART = r"(?!\.)(?![^./]*~[0-9]+(?:[./]|$))[a-zA-Z0-9._~-]+(?<!\.)"
_HOMEBREW_PART = r"[a-zA-Z0-9][a-zA-Z0-9._+-]*"
_IMAGE = r"[a-z0-9](?:[a-z0-9._-]*[a-z0-9])?"
_NAMES = {
    "nuget": r"(?=.{1,100}$)[a-zA-Z0-9_]+(?:[.-][a-zA-Z0-9_]+)*",
    "npm": rf"(?!node_modules$|favicon\.ico$)(?:@{_NPM}/)?{_NPM}",
    "crates-io": r"[a-zA-Z][a-zA-Z0-9_-]{0,63}",
    "pypi": r"[a-zA-Z0-9](?:[a-zA-Z0-9._-]*[a-zA-Z0-9])?",
    "go-modules": rf"{_GO_HOST}(?:/{_GO_PART})*",
    "packagist": rf"(?!.*[A-Z]){_PART}/{_PART}",
    "hex": r"[a-z0-9_]+",
    "opam": r"(?=.*[a-zA-Z])[a-zA-Z0-9_+-]+",
    "luarocks": rf"{_PART}/{_PART}",
    "maven-central": rf"[a-zA-Z0-9_-]+(?:\.[a-zA-Z0-9_-]+)*:{_PART}",
    "github-releases": rf"{_PART}/{_PART}",
    "ghcr": rf"{_IMAGE}(?:/{_IMAGE})+",
    "docker-hub": rf"{_IMAGE}(?:/{_IMAGE})+",
    "vscode-marketplace": r"[a-zA-Z0-9_-]+\.[a-zA-Z0-9_-]+",
    "open-vsx": r"[a-zA-Z0-9_-]+\.[a-zA-Z0-9_-]+",
    "homebrew": rf"(?:formula|cask)/{_HOMEBREW_PART}(?:@{_HOMEBREW_PART})?",
    "winget": r"[a-zA-Z0-9_-]+(?:\.[a-zA-Z0-9_-]+)+",
    "mcp-registry": rf"[a-z0-9_-]+(?:\.[a-z0-9_-]+)+(?:/{_PART})+",
}


def canonical(provider: str, name: str) -> str:
    """Validate path components before applying provider-specific case and alias rules."""
    require(provider in PROVIDERS and isinstance(name, str) and 1 <= len(name) <= 214
            and re.fullmatch(_NAMES[provider], name) is not None, "invalid provider identity")
    if provider == "pypi":
        return re.sub("[-_.]+", "-", name.lower())

    if provider in {"nuget", "github-releases", "vscode-marketplace", "crates-io"}:
        return name.lower()

    return name


def safe_version(value: str, provider: str | None = None) -> bool:
    """Keep long compound Homebrew versions intact without changing other token limits."""
    limit = 256 if provider == "homebrew" else 128

    return (isinstance(value, str) and len(value) <= limit
            and re.fullmatch(r"[a-zA-Z0-9._+~:/,@!-]+", value) is not None
            and all(part not in {"", ".", ".."} for part in value.split("/")))


def validate_destination(provider: str, name: str, version: str, url: str, facts: dict | None = None) -> None:
    """Construct exact release or listing URLs, including evidence-dependent target components."""
    key = canonical(provider, name)
    require(safe_version(version, provider) and isinstance(url, str), "invalid provider version or destination")
    value = quote(version, safe="")
    if provider == "ghcr":
        owner, image = name.split("/", 1)
        kinds = ["orgs", "users"]
        if facts is not None:
            kinds = [kind for kind in kinds if f"ghcr:{kind}" in facts.get("evidence", [])]
            require(len(kinds) == 1, "ambiguous container ownership evidence")

        require(url in {f"https://github.com/{kind}/{owner}/packages/container/package/{quote(image, safe='')}"
                        for kind in kinds}, "container destination mismatch")
        return

    if provider == "winget":
        revision = facts.get("revision") if facts is not None else url.partition("/tree/")[2].partition("/")[0]
        require(isinstance(revision, str) and re.fullmatch("[a-fA-F0-9]{40}", revision) is not None,
                "invalid WinGet destination revision")
        path = name.replace(".", "/")
        target = f"github.com/microsoft/winget-pkgs/tree/{revision}/manifests/{key[0].lower()}/{path}/{value}"
    else:
        target = {
            "nuget": f"www.nuget.org/packages/{name}/{value}",
            "npm": f"www.npmjs.com/package/{name}/v/{value}",
            "crates-io": f"crates.io/crates/{name}/{value}",
            "pypi": f"pypi.org/project/{key}/{value}/",
            "go-modules": f"pkg.go.dev/{name}@{value}",
            "packagist": f"packagist.org/packages/{name}",
            "hex": f"hex.pm/packages/{name}/{value}",
            "opam": f"opam.ocaml.org/packages/{name}/{name}.{value}/",
            "luarocks": f"luarocks.org/modules/{name}",
            "maven-central": f"central.sonatype.com/artifact/{name.replace(':', '/')}/{value}",
            "github-releases": f"github.com/{name}/releases/tag/{value}",
            "docker-hub": f"hub.docker.com/r/{name}",
            "vscode-marketplace": f"marketplace.visualstudio.com/items?itemName={name}",
            "open-vsx": f"open-vsx.org/extension/{name.replace('.', '/')}/{value}",
            "homebrew": f"formulae.brew.sh/{name}",
            "mcp-registry": f"registry.modelcontextprotocol.io/v0.1/servers/{quote(name, safe='')}/versions/{value}",
        }[provider]

    require(url == "https://" + target, "provider destination mismatch")


def _label(value: str) -> bool:
    """Only trimmed, bounded display text can enter an accessible name."""
    return isinstance(value, str) and value.strip() == value and len(value.encode()) <= 214 and value.isprintable()


def valid_identifier(value: str) -> bool:
    """Composed IDs may carry one organization namespace."""
    return (isinstance(value, str) and len(value) <= 128
            and re.fullmatch(r"[a-zA-Z0-9_-]+(?:/[a-zA-Z0-9_-]+)?", value) is not None)


def valid_subject(name: str) -> bool:
    """A retained snapshot may outlive its binding, but still needs a provider-native identity."""
    return isinstance(name, str) and 1 <= len(name) <= 214 and any(
        re.fullmatch(pattern, name) for pattern in _NAMES.values()
    )


def validate_distributions(config: dict) -> None:
    """A new distribution cannot silently change the meaning of legacy inputs."""
    version = config.get("schema_version")
    require(type(version) is int and version in (1, 2) and (version == 2 or "distributions" not in config),
            "unsupported config schema or provider declaration")
    distributions = config.get("distributions", [])
    require(isinstance(distributions, list) and len(distributions) <= MAX_DISTRIBUTIONS,
            "invalid distribution inventory")
    identifiers = set()
    members = set()
    slots = 0
    for item in distributions:
        require(valid_identifier(item["id"]) and valid_identifier(item["family"])
                and item["label"] and _label(item["label"]),
                "invalid distribution identity")
        require(item.get("members") or item.get("manifest"), "missing distribution membership")
        provider = item["provider"]
        require(item["id"] not in identifiers and provider in PROVIDERS and item.get("source", "public") == "public",
                "duplicate distribution or unapproved provider")
        identifiers.add(item["id"])
        require(item.get("layout", "auto") in {"auto", "grouped", "compact", "detailed"}
                and type(item.get("enabled", True)) is bool, "invalid distribution settings")
        for member in item.get("members", []):
            key = provider, canonical(provider, member["name"])
            selectors = member.get("selectors", [])
            require(_label(member.get("group", "")) and _label(member.get("label", "")), "invalid member display text")
            require(key not in members and isinstance(selectors, list) and len(selectors) <= 32
                    and len(set(selectors)) == len(selectors)
                    and all(safe_version(value, provider) for value in selectors),
                    "duplicate member or invalid selector list")
            members.add(key)
            slots += max(1, len(selectors))

    require(slots <= 4096, "excessive selector count")


def published_identity(provider: str, row: dict) -> tuple:
    """A repository may publish several releases. Selectors alone never increase the count."""
    return canonical(provider, row["name"]), row["version"] if provider == "github-releases" else None


def _validate_metrics(row: dict) -> None:
    """Counters belong to a current release and keep the source's own unit and period."""
    if "metrics" not in row:
        return

    metrics = row["metrics"]
    require(row["status"] in LIVE and isinstance(metrics, list) and 1 <= len(metrics) <= 32, "invalid provider metrics")
    for metric in metrics:
        require(set(metric) == {"kind", "period", "value"} and type(metric["value"]) is int and metric["value"] >= 0
                and all(isinstance(metric[key], str) and re.fullmatch("[ -~]{1,512}", metric[key])
                        for key in ("kind", "period")), "invalid provider metric")


def _validate_rows(section: dict) -> None:
    """Validate each selector separately and count distinct eligible members."""
    provider = section["provider"]
    active = set()
    seen = set()
    groups = []
    summaries = {}
    require(isinstance(section["rows"], list) and section["rows"], "invalid provider rows")
    fields = {"name", "label", "group", "selector", "version", "url", "status", "deprecated", "verified"}
    for row in section["rows"]:
        require(fields <= set(row) <= fields | {"summary", "metrics"}, "unexpected provider row fields")
        summary = row.get("summary")
        require(summary is None or (summary and _label(summary)), "invalid provider row summary")
        require(summaries.setdefault(row["name"], summary) == summary, "conflicting provider row summary")
        _validate_metrics(row)
        require(row["label"] and _label(row["label"]) and _label(row["group"]), "invalid provider row text")
        key = canonical(provider, row["name"]), row["selector"]
        require(key not in seen and safe_version(row["selector"], provider), "duplicate or invalid provider selector")
        seen.add(key)
        require(type(row["deprecated"]) is bool and type(row["verified"]) is bool, "invalid provider flags")
        require(not row["verified"] or provider == "npm", "unsupported attribution claim")
        if row["status"] in LIVE:
            validate_destination(provider, row["name"], row["version"], row["url"])
            active.add(published_identity(provider, row))
        else:
            require(row["status"] in FAILURES | {"planned"} and row["url"] is None and row["version"] == ""
                    and not row["deprecated"] and not row["verified"], "unavailable provider row claims a release")

        if not groups or groups[-1] != row["group"]:
            groups.append(row["group"])

    require(section["layout"] != "grouped" or len(groups) == len(set(groups)), "noncontiguous provider group")
    require(type(section["count"]) is int and len(active) == section["count"], "provider member count mismatch")


def validate_sections(state: dict) -> None:
    """Verify the detached state without borrowing authority from current profile configuration."""
    sections = state.get("sections", [])
    version = state.get("schema_version")
    require(type(version) is int and ((version == 3 and "sections" not in state) or (version == 4 and sections)),
            "state schema_version must be 3 for legacy or 4 for provider sections")
    require(isinstance(sections, list) and len(sections) <= MAX_DISTRIBUTIONS, "invalid provider sections")
    identifiers = set()
    domains = {node["id"] for node in state.get("nodes", []) if node.get("kind") == "domain"}
    projects = {(node["id"], node.get("domain")) for node in state.get("nodes", [])
                if node.get("kind") == "project" and node.get("visibility") == "public"}
    require(sum(len(section["rows"]) for section in sections) <= 4096, "excessive provider row count")
    for section in sections:
        required = {"id", "domain", "label", "layout", "provider", "count", "rows"}
        require(required <= set(section) <= required | {"project"}, "unexpected provider section fields")
        require("project" not in section or (f'project:{section["project"]}', section["domain"]) in projects,
                "provider section names an unknown or private project")
        require(valid_identifier(section["id"]) and section["label"] and _label(section["label"])
                and f'domain:{section["domain"]}' in domains, "invalid provider section identity")
        require(section["id"] not in identifiers and section["provider"] in PROVIDERS
                and section["layout"] in {"compact", "detailed", "grouped"}, "invalid provider section or layout")
        identifiers.add(section["id"])
        _validate_rows(section)


def validate_package_totals(state: dict) -> None:
    """Reconstruct the package and module inventory without trusting section or profile totals."""
    legacy = [node for node in state["nodes"] if node.get("kind") == "package"]
    owners = set()
    for node in legacy:
        name = node["id"].removeprefix("package:")
        require(node["id"].startswith("package:") and node.get("label", name) == name, "invalid legacy package ID")
        owners.add(("nuget", canonical("nuget", name)))

    require(len(owners) == len(legacy), "duplicate legacy package identity")
    additional = 0
    for section in state.get("sections", []):
        provider = section["provider"]
        keys = set()
        published = set()
        for row in section["rows"]:
            key = provider, canonical(provider, row["name"])
            keys.add(key)
            if provider in PACKAGE_PROVIDERS and row["status"] in LIVE and row["url"]:
                published.add(key)

        require(owners.isdisjoint(keys), "duplicate provider identity across sections")
        owners.update(keys)
        additional += len(published)

    stats = state.get("stats", {})
    count = stats.get("package_count")
    require(type(count) is int and count == len(legacy) + additional, "state package_count is incorrect")
    require(not additional or stats.get("package_downloads") is None, "partial package_downloads total")


def _markdown(text: str) -> str:
    """Compare rendered Markdown literally, including escapes on names and headings."""
    escaped = text.replace("&", "&amp;").replace("<", "&lt;").replace(">", "&gt;")

    return re.sub(r"([\\\[\]*_`|])", r"\\\1", escaped)


def validate_section_readme(readme: str, state: dict) -> None:
    """Only the bounded packages block may satisfy provider links and channel associations."""
    sections = state.get("sections", [])
    if not sections:
        return

    start = "<!-- sourcefield:packages:start -->"
    end = "<!-- sourcefield:packages:end -->"
    require(readme.count(start) == readme.count(end) == 1 and readme.index(start) < readme.index(end),
            "missing or ambiguous packages block")
    body = readme.partition(start)[2].partition(end)[0]
    lines = []
    for section in sections:
        lines.extend(["", "### " + _markdown(section["label"]), ""])
        previous = None
        for row in section["rows"]:
            group = row["group"]
            if section["layout"] == "grouped" and group and group != previous:
                lines.extend(["#### " + _markdown(group), ""])

            previous = group
            name = _markdown(row["name"])
            if row["url"]:
                line = f'- [{name}]({row["url"]}) {_markdown(row["version"])}'
            else:
                line = f'- {name} ({row["status"]})'

            if row["selector"] != "latest":
                line += " [" + _markdown(row["selector"]) + "]"

            if row["status"] == "fallback":
                line += " (cached)"

            if row["deprecated"]:
                line += " (deprecated)"

            lines.append(line)

    expected = "\n".join(lines) + "\n"
    require(body.endswith(expected), "provider README inventory or destination differs")
    before = body.removesuffix(expected)
    if before.strip():
        require(before.startswith("\n### NuGet\n") and before.count("\n### ") == 1, "unexpected README sections")
        for url in re.findall(r"\]\(([^)]+)\)", before):
            require(re.fullmatch(r"https://(?:github\.com/[a-zA-Z0-9._/-]+|www\.nuget\.org/packages/[a-zA-Z0-9._-]+/?)",
                                 url, re.ASCII | re.IGNORECASE), "unexpected legacy README destination")
