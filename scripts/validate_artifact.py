#!/usr/bin/env python3
"""Validate the public SOURCEFIELD artifact with Python's standard library.

Why Python: Publication needs an independent check of the native generator output.
"""

from __future__ import annotations

import argparse
import math
import os
import re
import sys
import tomllib
import xml.etree.ElementTree as ET
from collections import Counter
from html.parser import HTMLParser
from pathlib import Path
from typing import Any
from urllib.parse import urlsplit

from sourcefield_tools.artifacts import digest_file, load_json, require_file
from sourcefield_tools.authoring import profile_view
from sourcefield_tools.captures import validate_generation, validate_history
from sourcefield_tools.distributions import (
    validate_distributions,
    validate_package_totals,
    validate_section_readme,
    validate_sections,
)
from sourcefield_tools.observations import IMAGE_VERSION
from sourcefield_tools.presentation import validate_projection
from sourcefield_tools.release_lines import release_families
from sourcefield_tools.runtime import MAX_FILE_BYTES, RUNTIME_FILES
from sourcefield_tools.section_art import validate_section_art
from sourcefield_tools.workflow_policy import validate_workflows

SVG_FILES = ("sourcefield.dark.svg", "sourcefield.light.svg", "sourcefield.static.svg")


# The page needs no exception, so any other policy is a mistake.
CONTENT_POLICY = {
    "default-src": ["'self'"], "script-src": ["'self'"], "style-src": ["'self'"], "img-src": ["'self'"],
    "connect-src": ["'self'"], "object-src": ["'none'"], "base-uri": ["'none'"], "form-action": ["'none'"],
}


class HtmlResources(HTMLParser):
    """Collect resources, inline code and content policies of one page."""

    def __init__(self) -> None:
        """Initialize resource lists for one HTML document."""
        super().__init__()
        self.scripts: list[str] = []
        self.styles: list[str] = []
        self.inline: list[str] = []
        self.policies: list[str] = []
        self.unprotected: list[str] = []

    def handle_starttag(self, tag: str, attrs: list[tuple[str, str | None]]) -> None:
        """Record references, code inside the document and what loads before the first policy."""
        values = dict(attrs)
        if tag == "meta" and (values.get("http-equiv") or "").lower() == "content-security-policy":
            self.policies.append(values.get("content") or "")

        if tag == "style" or (tag == "script" and not values.get("src")):
            self.inline.append(f"<{tag}>")

        self.inline.extend(f"{tag}[{name}]" for name in values if name == "style" or name.startswith("on"))
        if tag in {"script", "style", "link"} and not self.policies:
            self.unprotected.append(tag)

        if tag == "script" and values.get("src"):
            self.scripts.append(values["src"] or "")

        if tag == "link" and values.get("rel") == "stylesheet" and values.get("href"):
            self.styles.append(values["href"] or "")


def fail(message: str) -> None:
    """Abort the current validation group with a human-readable reason."""
    raise AssertionError(message)


def local_name(tag: str) -> str:
    """Return an XML name without its namespace prefix."""
    return tag.rsplit("}", 1)[-1]


def require_files(root: Path, assets: Path | None = None, docs: Path | None = None,
                  config: Path | None = None, readme: Path | None = None) -> None:
    """Check generated consumer files without requiring copied generator implementation."""
    assets = assets or root / "assets"
    docs = docs or root / "docs"
    paths = [assets / name for name in (*SVG_FILES, "profile-state.json")]
    paths.extend(docs / name for name in (*RUNTIME_FILES, *SVG_FILES, "profile-state.json"))
    paths.extend((config or root / "config/profile.toml", readme or root / "README.md"))

    for path in paths:
        require_file(path)

    # WHY: SVG payload checks inspect the README assets. Require the site to serve those exact bytes.
    for name in SVG_FILES:
        if digest_file(assets / name) != digest_file(docs / name):
            fail(f"README and Pages SVG bytes differ: {name}")


def validate_config(root: Path, config_path: Path | None = None) -> dict[str, Any]:
    """Validate generic configuration structure independently of profile identity."""
    with (config_path or root / "config/profile.toml").open("rb") as handle:
        authored = tomllib.load(handle)

    config = profile_view(authored)
    validate_distributions(config)

    for section in ("domains", "technologies", "projects", "publications", "distributions"):
        identifiers = [item["id"] for item in config.get(section, [])]
        if len(identifiers) != len(set(identifiers)):
            fail(f"duplicate IDs in {section}")

    render = config["render"]
    if render["width"] < 1200 or render["height"] < 640:
        fail("README canvas is too small")

    return config


def effective_config(authored: dict[str, Any], assets: Path) -> dict[str, Any]:
    """Read the native generator's merged capture without inferring authority from graph nodes.

    This supplemental validator does not authenticate imports. Run native validation first;
    lock/provenance checks belong to generation and replay, not a second Python resolver.
    """
    path = assets / "resolved-config.json"
    if not path.is_file():
        if authored.get("imports"):
            fail("imported profiles require resolved-config.json")

        return authored

    config = load_json(path)
    validate_distributions(config)
    if any(config.get("profile", {}).get(key) != value
            for key, value in authored.get("profile", {}).items()):
        fail("resolved configuration does not match the authored profile")

    return config


def validate_approved_profile(config: dict[str, Any], contract: dict[str, Any]) -> None:
    """Enforce independently supplied editorial facts instead of embedding consumer identities."""
    allowed = {"fields", "domains", "technologies", "projects", "publications", "distributions", "packages"}
    if not isinstance(contract, dict) or not contract or set(contract) - allowed:
        fail("editorial contract must contain recognized independent expectations")

    for section, fields in contract.get("fields", {}).items():
        for key, expected in fields.items():
            if config.get(section, {}).get(key) != expected:
                fail(f"editorial contract mismatch: {section}.{key}")

    for section in ("domains", "technologies", "projects", "publications", "distributions"):
        actual = {item["id"]: item for item in config.get(section, [])}
        if section not in contract:
            continue

        expected = contract[section]
        if set(actual) != set(expected):
            fail(f"editorial contract identities differ: {section}")

        for identifier, fields in expected.items():
            for key, value in fields.items():
                if actual[identifier].get(key) != value:
                    fail(f"editorial contract mismatch: {section}.{identifier}.{key}")

    if "packages" in contract:
        actual_packages = {package["id"] for group in config.get("publications", [])
                           for package in group.get("packages", [])}
        if actual_packages != set(contract["packages"]):
            fail("editorial contract package identities differ")


def _owner_verified(package: dict[str, Any], owner: str) -> bool:
    """Only a nonempty owner and observed version establish registry membership."""
    observed = package.get("owner")
    version = package.get("version")

    return bool(owner and isinstance(observed, str) and observed.casefold() == owner.casefold()
                and isinstance(version, str) and version.strip())


def _matches_root(package_id: str, group: dict[str, Any]) -> bool:
    """Match only the approved root ID or a dot-delimited descendant."""
    return any(package_id == prefix.casefold() or package_id.startswith(prefix.casefold() + ".")
               for prefix in group.get("discovery_prefixes", []))


def approved_discovered_package(package: dict[str, Any], config: dict[str, Any]) -> bool:
    """Bind a discovered ID to its own publication family's verified registry owner."""
    package_id = package.get("id", "").casefold()
    for group in config.get("publications", []):
        owner = group.get("owner") or config.get("collection", {}).get("nuget_owner") or ""
        if _owner_verified(package, owner) and _matches_root(package_id, group):
            return True

    return False


def validate_release_owners(config: dict[str, Any], state: dict[str, Any]) -> None:
    """Bind the detached projection to the public project and registry owner selected by configuration."""
    selected = release_families(state)
    if not selected:
        return

    projects = {p['id']: p for p in config.get('projects', [])}
    observed = {p['id'].lower(): p for p in state.get('packages', [])}
    nodes = {node['id']: node for node in state['nodes']}
    for group in config['publications']:
        key = f'publication:{group["id"]}'
        if key not in selected:
            continue

        project = projects.get(group['id'], {})
        owner = group.get('owner') or config.get('collection', {}).get('nuget_owner')
        if (not owner or project.get('visibility') != 'public' or not project.get('show_in_readme')
                or project.get('domain') != group.get('domain') or not project.get('repository')
                or nodes[key]["url"] != f'https://github.com/{project["repository"]}'):
            raise AssertionError('release evidence requires the configured public project')

        authored = {item["id"].lower() for item in group.get("packages", [])}
        for line in selected[key]:
            for package in line.versions:
                observation = observed.get(package, {})
                if (not _owner_verified(observation, owner)
                        or (package not in authored and not _matches_root(package, group))):
                    raise AssertionError('release evidence requires an observed package with a verified owner')


def validate_package_inventory(config: dict[str, Any], state: dict[str, Any]) -> None:
    """Reconcile the authored plans, observed promotions, and published nodes independently."""
    groups = config.get("publications", [])
    published = {p["id"].casefold(): p["id"] for group in groups for p in group.get("packages", [])}
    plans = {
        p["id"].casefold(): p["id"]
        for group in groups for p in group.get("family_info", {}).get("planned", [])
    }
    unavailable = {
        item["source"].casefold() for item in state.get("sources", [])
        if item["status"] in {"preview", "missing"}
    }

    observed = set()
    for package in state.get("packages", []):
        key = package["id"].casefold()
        if key in observed:
            fail("state package identities must be unique")

        observed.add(key)
        if key in published:
            continue

        if not approved_discovered_package(package, config):
            fail("state package list differs from the approved package set")

        if key in plans and (state.get("mode") not in {"live", "partial", "fallback"}
                             or f"nuget:{key}" in unavailable):
            fail("unverified planned package entered the public inventory")

        # NuGet identifiers are case insensitive. Preserve authored spelling in graph links.
        published[key] = plans.get(key, package["id"])

    families = {}
    for group in groups:
        if "family_info" not in group:
            continue

        info = group["family_info"].copy()
        remaining = [entry for entry in info.pop("planned", []) if entry["id"].casefold() not in published]
        if remaining:
            info["planned"] = remaining

        families[f"publication:{group['id']}"] = info

    actual = {node["id"]: node["family_info"] for node in state["nodes"] if "family_info" in node}
    if families != actual:
        fail("state family inventory differs from approved plans and promotions")

    # Observations may be absent in offline captures. Authored package nodes still exist.
    package_nodes = {node["id"] for node in state["nodes"] if node.get("kind") == "package"}
    if package_nodes != {f"package:{name}" for name in published.values()}:
        fail("state package list/package nodes differ from the approved package set")

    validate_package_totals(state)
    validate_release_owners(config, state)


def validate_connections(config: dict[str, Any], edges: list[dict[str, Any]], nodes: set[str]) -> None:
    """Require every authored role and purpose, and no purpose without an author."""
    names = {node.lower(): node for node in nodes if node.startswith("package:")}
    expected = {}
    for project in config.get("projects", []):
        for item in project.get("connections", []):
            package = item.get("package")
            target = names.get(f"package:{package}".lower()) if package else f"project:{project['id']}"
            # A scoped package can be planned. Its relationship appears together with the package.
            if target is not None:
                key = f"technology:{item['technology']}", target, item["role"]
                expected[key] = item.get("purpose") or None

    actual = {}
    for edge in edges:
        key = edge["from"], edge["to"], edge.get("kind")
        if key in expected or "purpose" in edge:
            if key in actual:
                fail(f"duplicate technology relationship: {key}")

            actual[key] = edge.get("purpose")

    if actual != expected:
        fail("state technology relationships differ from configuration")


def validate_order(order: dict[str, Any], expected: dict[str, Any], ids: set[str]) -> None:
    """Require the configured display order, whose entries exist unless a section has no public row."""
    if order != expected:
        fail("state display order differs from configuration")

    for name, entries in order.items():
        if len(entries) != len(set(entries)):
            fail(f"display order repeats an entry: {name}")

        for entry in entries:
            if entry not in ids and not entry.startswith("section:"):
                fail(f"display order names an unknown entry: {entry}")


def validate_technology_links(config: dict[str, Any], nodes: list[dict[str, Any]]) -> None:
    """Require every technology to lead exactly where the configuration says."""
    expected = {f"technology:{item['id']}": item.get("url") for item in config.get("technologies", [])}
    actual = {node["id"]: node.get("url") for node in nodes if node.get("kind") == "technology"}
    if actual != expected:
        fail("state technology links differ from configuration")


def validate_repositories(config: dict[str, Any], nodes: list[dict[str, Any]], edges: list[dict[str, Any]]) -> None:
    """Require the configured repositories in their order, with their images and the projects that use them."""
    authored = config.get("repositories", [])
    found = [node for node in nodes if node.get("kind") == "repository"]
    if [node["id"] for node in found] != [f"repository:{item['id']}" for item in authored]:
        fail("state repositories differ from configuration")

    for item, node in zip(authored, found, strict=True):
        image = node.get("image") or {}
        if (node.get("url"), node.get("domain"), node.get("summary"), node.get("icon"), image.get("name")) != (
                f"https://github.com/{item['repository']}", item["domain"], item["summary"], item.get("icon"),
                item.get("image")):
            fail(f"state repository differs from configuration: {node['id']}")

        if node.get("visibility") != "public" or node.get("show_in_readme"):
            fail(f"repository must be public and outside the README image: {node['id']}")

        if set(image) - {"name", "version"} or not IMAGE_VERSION.fullmatch(image.get("version", "0.0.0")):
            fail(f"invalid container image: {node['id']}")

    expected = [(f"project:{user}", f"repository:{item['id']}") for item in authored for user in item.get("used_by", [])]
    if Counter((edge["from"], edge["to"]) for edge in edges if edge.get("kind") == "uses") != Counter(expected):
        fail("state repository users differ from configuration")


def validate_state(root: Path, config: dict[str, Any], assets: Path | None = None,
                   docs: Path | None = None) -> dict[str, Any]:
    """Check configured identities, geometry and graph references in both public copies."""
    assets_path = (assets or root / "assets") / "profile-state.json"
    docs_path = (docs or root / "docs") / "profile-state.json"
    if assets_path.read_bytes() != docs_path.read_bytes():
        fail("assets/profile-state.json and docs/profile-state.json must be byte-identical")

    state = load_json(assets_path)

    validate_sections(state)

    if not re.fullmatch(r"[A-F0-9]{16}", state.get("semantic_hash", "")):
        fail("semantic_hash must be 16 uppercase hexadecimal characters")

    canvas = state.get("canvas", {})
    layout = config.get("presentation", {}).get("publication_layout", "legacy")
    if layout not in {"legacy", "compact", "detailed"}:
        fail("unknown publication layout")

    # Measured family views replace the original canvas height once member counts are known.
    minimum = config["render"]["height"] if layout == "legacy" else 640
    if canvas.get("width") != config["render"]["width"] or canvas.get("height", 0) < minimum:
        fail("state canvas differs from configuration")

    if state.get("profile", {}).get("username") != config["profile"]["username"]:
        fail("state profile username is incorrect")

    if state.get("profile", {}).get("organization") != config["profile"]["organization"]:
        fail("state organization is incorrect")

    nodes = state.get("nodes")
    edges = state.get("edges")
    if not isinstance(nodes, list) or not nodes:
        fail("state must contain nodes")

    if not isinstance(edges, list) or not edges:
        fail("state must contain edges")

    ids = [node.get("id") for node in nodes]
    duplicates = [item for item, count in Counter(ids).items() if count > 1]
    if duplicates:
        fail("duplicate node IDs: " + ", ".join(map(str, duplicates)))

    id_set = set(ids)

    width = canvas["width"]
    height = canvas["height"]
    for node in nodes:
        if any(not isinstance(node.get(axis), (int, float)) or isinstance(node.get(axis), bool)
               or not math.isfinite(node[axis]) for axis in ("x", "y", "radius")) or node["radius"] <= 0:
            fail(f"node {node.get('id')} has invalid coordinates")

        if not (-200 <= node["x"] <= width + 200 and -200 <= node["y"] <= height + 200):
            fail(f"node {node.get('id')} lies implausibly outside the canvas")

        if node.get("visibility") == "private-abstract" and node.get("url") is not None:
            fail(f"private abstract node {node.get('id')} must not expose a URL")

    for edge in edges:
        if edge.get("from") not in id_set or edge.get("to") not in id_set:
            fail(f"edge references unknown node: {edge}")

    authored = config.get("presentation", {})
    presentation = state.get("presentation", {})
    if presentation.get("publication_layout", "legacy") != layout:
        fail("state publication layout differs from configuration")

    if presentation.get("featured", []) != authored.get("featured", []):
        fail("state featured projects differ from configuration")

    validate_order(presentation.get("order", {}), authored.get("order", {}), id_set)

    if presentation.get("hardware", []) != authored.get("hardware", []):
        fail("state hardware differs from configuration")

    validate_connections(config, edges, id_set)
    validate_technology_links(config, nodes)
    validate_repositories(config, nodes, edges)

    if presentation.get("curves", {}) != authored.get("curves", {}):
        fail("state curve controls differ from configuration")

    if state.get("icons", {}) != config.get("icons", {}):
        fail("state icon catalog differs from configuration")

    validate_package_inventory(config, state)

    by_id = {node["id"]: node for node in nodes}
    radii = config.get("layout", {}).get("radii", {})
    for kind in ("domain", "project"):
        for item in config.get(f"{kind}s", []):
            key = f"{kind}:{item['id']}"
            if key not in by_id:
                fail(f"state misses core nodes: {key}")

            if by_id[key].get("icon") != item.get("icon"):
                fail(f"state icon selection differs for {key}")

            if kind == "domain" and key in radii and by_id[key]["radius"] != radii[key]:
                fail(f"state hub radius differs for {key}")

    return state


def _parse_svg(raw: str) -> ET.Element:
    """Reject declarations before the XML parser can expand internal entities."""
    if re.search(r"<!\s*(?:DOCTYPE|ENTITY)", raw, re.IGNORECASE):
        fail("SVG declarations are forbidden")

    return ET.fromstring(raw)


def validate_svg_payload(raw: str) -> None:
    """Validate standalone SVG text under the same policy as generated files."""
    _validate_svg_tree(_parse_svg(raw))


def _validate_svg_tree(tree: ET.Element) -> None:
    """Reject executable SVG and external rendering resources, while allowing public links."""
    allowed = {
        "svg",
        "title",
        "desc",
        "defs",
        "style",
        "g",
        "a",
        "text",
        "tspan",
        "path",
        "rect",
        "circle",
        "ellipse",
        "line",
        "polyline",
        "polygon",
        "linearGradient",
        "radialGradient",
        "stop",
        "pattern",
        "clipPath",
        "mask",
        "filter",
        "feGaussianBlur",
        "feMerge",
        "feMergeNode",
        "feColorMatrix",
        "feBlend",
        "feComposite",
        "feFlood",
        "feOffset",
        "animate",
        "animateTransform",
        "animateMotion",
        "mpath",
        "use",
    }

    ids = set()
    for element in tree.iter():
        identifier = element.get("id")
        if identifier is not None:
            # Repeated art references cannot share per-instance clips and gradients.
            if identifier in ids:
                fail("duplicate SVG ID")

            ids.add(identifier)

        tag = local_name(element.tag)
        if tag not in allowed or not element.tag.startswith("{http://www.w3.org/2000/svg}"):
            fail(f"forbidden SVG element: {tag}")

        for attribute, value in element.attrib.items():
            name = local_name(attribute).lower()
            if name.startswith("on") or name in {"src", "base"}:
                fail(f"forbidden SVG attribute: {name}")

            if name == "href" and any(ord(character) < 32 for character in value):
                fail("control characters in SVG link")

            if name == "href" and value and not value.startswith("#"):
                link = urlsplit(value)
                if tag != "a" or link.scheme != "https" or not link.hostname or link.username or link.password:
                    fail("external SVG resource or unsafe anchor")

            if name == "attributename" and value.lower() not in {"opacity", "transform", "r", "stroke-dashoffset"}:
                fail("animation target is outside the presentation allowlist")

            # Human-readable labels and URLs are not CSS; inspect only presentation contexts.
            if name in {"style", "fill", "stroke", "filter", "clip-path", "mask", "cursor",
                        "marker", "marker-start", "marker-mid", "marker-end"}:
                validate_css_value(value)

        if tag == "style":
            validate_css_value(element.text or "")


def validate_css_value(value: str) -> None:
    """Allow only fragment URL references and prohibit CSS escape-based obfuscation."""
    unsafe = r"[\\]|/\*|@import|(?:expression|image-set|image|cross-fade|paint)\s*\(|javascript:|data:"
    if re.search(unsafe, value, re.IGNORECASE):
        fail("unsafe or obfuscated SVG style value")

    for match in re.finditer(r"url\s*\((.*?)\)", value, re.IGNORECASE | re.DOTALL):
        target = match.group(1).strip().strip("\"'")
        if not re.fullmatch(r"#[A-Za-z_][A-Za-z0-9_.:-]*", target):
            fail("external SVG CSS resource")


def validate_svg(root: Path, config: dict[str, Any], assets: Path | None = None) -> None:
    """Check dimensions, accessible labels, payload policy and motion variants."""
    assets = assets or root / "assets"
    state = load_json(assets / "profile-state.json")
    namespace = "{http://www.w3.org/2000/svg}"
    presentation = state.get("presentation", {})
    orbital = (presentation.get("curves") or presentation.get("publication_layout", "legacy") != "legacy"
               or any(icon.get("layers") for icon in state.get("icons", {}).values()))

    for name in SVG_FILES:
        path = assets / name
        raw = path.read_text(encoding="utf-8")
        if len(raw.encode("utf-8")) > 900_000:
            fail(f"{name} exceeds the 900 KB README budget")

        try:
            tree = _parse_svg(raw)
        except ET.ParseError as error:
            fail(f"invalid SVG {name}: {error}")

        if local_name(tree.tag) != "svg":
            fail(f"{name} root element is not svg")

        if int(tree.attrib.get("width", "0")) != config["render"]["width"]:
            fail(f"{name} width differs from config")

        if int(tree.attrib.get("height", "0")) != state["canvas"]["height"]:
            fail(f"{name} height differs from generated state")

        if tree.find(f"{namespace}title") is None or tree.find(f"{namespace}desc") is None:
            fail(f"{name} requires accessible title and description")

        _validate_svg_tree(tree)
        if orbital:
            validate_projection(tree, state, motion=not name.endswith("static.svg"))
        else:
            validate_section_art(tree, state)

        motion = "<animate" in raw or "@keyframes" in raw
        if name.endswith("static.svg") and motion:
            fail("sourcefield.static.svg must be motion-free")

        if not name.endswith("static.svg") and not motion:
            fail(f"{name} is expected to contain declarative motion")


def validate_page_policy(page: HtmlResources) -> None:
    """Require the strict content policy ahead of every resource, and no code that it would block."""
    rules = [rule.split() for policy in page.policies for rule in policy.split(";") if rule.strip()]
    if (len(page.policies) != 1 or len(rules) != len(CONTENT_POLICY)
            or {name: values for name, *values in rules} != CONTENT_POLICY):
        fail(f"Pages content policy differs from the strict one; found {page.policies}")

    if page.unprotected:
        fail(f"Pages content policy must precede every resource; found {page.unprotected}")

    if page.inline:
        fail(f"Pages must not contain inline scripts, styles or handlers; found {page.inline}")


def validate_readme_and_site(root: Path, config: dict[str, Any], assets: Path | None = None,
                            docs: Path | None = None, readme_path: Path | None = None) -> None:
    """Check local runtime references and README fallback links."""
    docs = docs or root / "docs"
    assets = assets or root / "assets"
    readme_path = readme_path or root / "README.md"
    readme = readme_path.read_text(encoding="utf-8")
    if config.get("distributions"):
        validate_section_readme(readme, load_json(assets / "profile-state.json"))
    references = [Path(os.path.relpath(assets / name, readme_path.parent)).as_posix() for name in SVG_FILES]
    references.append(config["profile"]["pages_url"])
    for reference in references:
        if reference not in readme:
            fail(f"README misses {reference}")

    if "prefers-reduced-motion" not in readme:
        fail("README must provide a reduced-motion source")

    html_path = docs / "index.html"
    html = html_path.read_text(encoding="utf-8")
    parser = HtmlResources()
    parser.feed(html)
    if parser.scripts != ["./theme.js", "./app.js"]:
        fail(f"Pages scripts must remain local; found {parser.scripts}")

    if parser.styles != ["./app.css"]:
        fail(f"Pages stylesheet must remain local; found {parser.styles}")

    if "https://" in " ".join(parser.scripts + parser.styles):
        fail("Pages runtime resources must not use a CDN")

    validate_page_policy(parser)


def validate_public_secret_surface(root: Path, assets: Path | None = None,
                                   docs: Path | None = None, config_path: Path | None = None) -> None:
    """Detect common GitHub token signatures; this is not a general secret detector."""
    patterns = [
        re.compile(r"ghp_[A-Za-z0-9]{20,}"),
        re.compile(r"github_pat_[A-Za-z0-9_]{20,}"),
        re.compile(r"gho_[A-Za-z0-9]{20,}"),
    ]

    roots = [assets or root / "assets", docs or root / "docs", (config_path or root / "config/profile.toml").parent]
    for base in roots:
        for path in base.rglob("*"):
            if not path.is_file() or path.suffix.lower() in {".png", ".zip"}:
                continue

            text = path.read_text(encoding="utf-8", errors="ignore")
            for pattern in patterns:
                if pattern.search(text):
                    fail(f"possible token found in public artifact: {path}")


def validate_runtime_files(docs: Path) -> None:
    """Require the complete producer inventory and bind every served asset to its hash."""
    manifest_path = docs / "runtime-manifest.json"
    require_file(manifest_path)
    manifest = load_json(manifest_path)

    if not isinstance(manifest, dict) or manifest.get("schema_version") != 1:
        fail("unsupported runtime manifest schema")

    files = manifest.get("files")

    # WHY: Only producer-owned names may select files. The manifest cannot remove or add paths.
    if not isinstance(files, dict) or files.keys() != set(RUNTIME_FILES):
        fail("runtime manifest inventory differs from the required bundle")

    for name in RUNTIME_FILES:
        path = docs / name
        require_file(path)

        if not 0 < path.stat().st_size <= MAX_FILE_BYTES:
            fail(f"runtime asset must contain 1 byte to 16 MiB: {name}")

        if digest_file(path) != files[name]:
            fail(f"runtime asset digest differs from the manifest: {name}")


def validate_runtime(require_manifest: bool, docs: Path) -> str | None:
    """Verify the published runtime against its manifest, or report a preview without one."""
    manifest = docs / "runtime-manifest.json"
    if not require_manifest and not manifest.exists() and not manifest.is_symlink():
        return "the runtime manifest is absent; the page files are present but their digests were not checked"

    validate_runtime_files(docs)

    return None


def write_report(
    path: Path,
    root: Path,
    state: dict[str, Any] | None,
    passed: list[str],
    warnings: list[str],
    failure: str | None,
) -> None:
    """Write only checks actually executed by this artifact validator."""
    semantic_hash = state.get("semantic_hash", "UNAVAILABLE") if state else "UNAVAILABLE"
    nodes = len(state.get("nodes", [])) if state else 0
    edges = len(state.get("edges", [])) if state else 0
    packages = state.get("stats", {}).get("package_count", 0) if state else 0
    result = "FAIL" if failure else "PASS"

    lines = [
        "# Validation report",
        "",
        "This report was generated by `scripts/validate_artifact.py`.",
        "",
        f"- Result: **{result}**",
        f"- Semantic state: `{semantic_hash}`",
        f"- Files validated from: `{root.name}`",
        f"- Passed checks: {len(passed)}",
        f"- Warnings: {len(warnings)}",
        f"- Failures: {1 if failure else 0}",
        "",
        "## Artifact summary",
        "",
        f"- Nodes: {nodes}",
        f"- Edges: {edges}",
        f"- Packages and modules: {packages}",
        "",
        "## Passed",
        "",
    ]

    lines.extend(f"- {item}" for item in passed)
    if not passed:
        lines.append("- None")

    lines.extend(["", "## Warnings", ""])
    lines.extend(f"- {item}" for item in warnings)
    if not warnings:
        lines.append("- None")

    lines.extend(["", "## Failures", ""])
    lines.append(f"- {failure}" if failure else "- None")
    lines.extend(
        [
            "",
            "## Verification boundary",
            "",
            (
                "This command checks artifact structure and selected source policies only. "
                "It does not execute JavaScript, compile Rust, authenticate producers, or prove "
                "browser behavior. scripts/verify.sh enforces native checks."
            ),
            "",
        ]
    )
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text("\n".join(lines), encoding="utf-8")


def main() -> int:
    """Run artifact checks and optionally persist a scope-limited report."""
    parser = argparse.ArgumentParser()
    parser.add_argument("--root", type=Path, default=Path(__file__).resolve().parents[1])
    parser.add_argument("--report", type=Path)
    parser.add_argument(
        "--require-runtime",
        action="store_true",
        help="Fail when the runtime manifest is not present.",
    )
    parser.add_argument(
        "--approved-profile", type=Path, metavar="CONTRACT", help="Enforce an independent editorial JSON contract."
    )
    parser.add_argument("--workflow-root", type=Path, help="Also verify consumer workflow source controls.")
    parser.add_argument("--config", type=Path, default=Path("config/profile.toml"))
    parser.add_argument("--assets", type=Path, default=Path("assets"))
    parser.add_argument("--docs", type=Path, default=Path("docs"))
    parser.add_argument("--readme", type=Path, default=Path("README.md"))
    args = parser.parse_args()
    root = args.root.resolve()
    assets = root / args.assets
    docs = root / args.docs
    config_path = root / args.config
    readme = root / args.readme
    report = args.report
    if report is not None and not report.is_absolute():
        report = root / report

    passed: list[str] = []
    warnings: list[str] = []
    state: dict[str, Any] | None = None
    failure: str | None = None

    try:
        require_files(root, assets, docs, config_path, readme)
        passed.append("required generated artifact files exist and do not traverse symlinks")

        authored = validate_config(root, config_path)
        config = effective_config(authored, assets)
        if args.approved_profile:
            validate_approved_profile(config, load_json(args.approved_profile))

        passed.append("configuration structure is valid")
        if args.approved_profile:
            passed.append("consumer facts match the supplied independent editorial contract")

        state = validate_state(root, config, assets, docs)
        validate_generation(config_path, authored, config, state, assets, docs)
        validate_history(docs / "history")
        if state.get("sections"):
            passed.append("provider selections match the six captured roles and resolved membership policy")
        passed.extend(
            [
                "README and Pages use a byte-identical semantic state",
                f"all {len(state['nodes'])} node identifiers are unique and all {len(state['edges'])} edges resolve",
                "private abstract nodes expose no repository URL; manually approved descriptions remain public",
                f"the inventory includes {state['stats']['package_count']} packages and modules",
            ]
        )

        validate_svg(root, config, assets)
        passed.append("SVG variants satisfy dimensions, accessible-label and local-resource policy checks")

        validate_readme_and_site(root, config, assets, docs, readme)
        passed.append("README fallbacks and GitHub Pages runtime resources are local and complete")

        runtime_warning = validate_runtime(args.require_runtime, docs)
        if runtime_warning:
            warnings.append(runtime_warning)
        else:
            passed.append("runtime files match the complete manifest")

        validate_public_secret_surface(root, assets, docs, config_path)
        passed.append("no common GitHub token signatures were detected in generated public data")

        if args.workflow_root:
            validate_workflows(args.workflow_root.resolve())
            passed.append("workflow source actions use immutable pins and the committed lockfile")

    except (AssertionError, AttributeError, KeyError, TypeError, ValueError, OSError, OverflowError) as error:
        failure = str(error)
        if report is not None:
            write_report(report, root, state, passed, warnings, failure)

        print(f"VALIDATION FAILED: {error}", file=sys.stderr)
        return 1

    if report is not None:
        write_report(report, root, state, passed, warnings, None)

    assert state is not None
    print(
        "VALIDATION OK: "
        f"{len(state['nodes'])} nodes, {len(state['edges'])} edges, "
        f"{state['stats']['package_count']} packages, state {state['semantic_hash']}"
    )
    for warning in warnings:
        print(f"VALIDATION WARNING: {warning}", file=sys.stderr)

    return 0


if __name__ == "__main__":
    raise SystemExit(main())
