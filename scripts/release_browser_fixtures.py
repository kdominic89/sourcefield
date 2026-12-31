#!/usr/bin/env python3
"""Exercise all supported synthetic profile compositions in a real browser.

Why Python: The CI runner prepares isolated TOML fixtures and checks output from both the CLI and Chromium.
"""

from __future__ import annotations

import argparse
import json
import math
import os
import re
import subprocess
import sys
import tomllib
from pathlib import Path
from typing import Any

from fixture_support import write_readme
from sourcefield_tools.presentation import validate_presentation

ICON_KEYS = ("builtin:sourcefield", "builtin:database-safe", "browser-probe")
ICON_CATALOG = """
[icons.browser-probe]
radius = 64

[[icons.browser-probe.elements]]
geometry = { shape = "rect", origin = [-48, -48], size = [96, 96], corner_radius = 3 }
fill = "recess"
stroke = "mint"
stroke_width = 1

[[icons.browser-probe.elements]]
geometry = { shape = "circle", center = [0, 0], radius = 8 }
fill = "amber"
stroke = "none"
motion = { kind = "signal", phase = 1 }

[[icons.browser-probe.elements]]
geometry = { shape = "ellipse", center = [0, 0], radii = [16, 6] }
fill = "none"
stroke = "purple"

[[icons.browser-probe.elements]]
geometry = { shape = "path", commands = [{ command = "move", to = [-20, 0] }, { command = "line", to = [20, 0] }] }
fill = "none"
stroke = "blue"
"""


def icon_fixture(source: Path, destination: Path, *, organization: bool = False) -> Path:
    """Copy a synthetic config and its local imports, adding bounded catalog coverage."""
    text = source.read_text(encoding="utf-8")
    data = tomllib.loads(text)
    projects = data.get("projects", [])
    imports = data.get("imports", [])

    if imports:
        for imported in imports:
            location = imported["source"]

            if location["kind"] != "local":
                raise ValueError("browser fixtures require local organization imports")

            relative = Path(location["path"])

            if relative.is_absolute() or ".." in relative.parts:
                raise ValueError("browser fixture imports must stay beside the copied config")

            icon_fixture(source.parent / relative, destination.parent / relative, organization=True)
    elif organization and len(projects) < len(ICON_KEYS):
        for index in range(len(projects), len(ICON_KEYS)):
            text += f"""
[[projects]]
id = "browser-icon-{index}"
label = "Browser icon {index}"
surface_label = "Icon {index}"
visibility = "private-abstract"
status = "active"
visual = "project"
summary = "Isolated release-browser catalog fixture."
show_in_readme = true
"""
    elif len(projects) < len(ICON_KEYS):
        raise ValueError("browser fixture requires three projects or local organization imports")

    project_index = 0

    def add_icon(match: re.Match[str]) -> str:
        """Assign exactly the three fixture selectors without rewriting authored geometry."""
        nonlocal project_index
        block = match.group(0)

        if project_index < len(ICON_KEYS):
            if re.search(r"^icon\s*=", block, flags=re.MULTILINE):
                raise ValueError("browser fixture source already contains an icon selector")

            block = block.replace("[[projects]]", f'[[projects]]\nicon = "{ICON_KEYS[project_index]}"', 1)

        # The first project explains one technology, so the browser has a purpose to show.
        if project_index == 0 and data.get("technologies"):
            block = block.rstrip("\n") + f"""

[[projects.connections]]
technology = "{data["technologies"][0]["id"]}"
role = "integrates"
purpose = "Browser fixture purpose"

"""

        project_index += 1
        return block

    text = re.sub(r"(?m)^\[\[projects\]\][\s\S]*?(?=^\[|\Z)", add_icon, text)

    # Lead with the last project, whose authored position cannot satisfy the order by accident.
    if projects and "presentation" in data:
        lead = f'[presentation]\nfeatured = ["project:{projects[-1]["id"]}"]'
        text = re.sub(r"(?m)^\[presentation\]$", lambda _: lead, text, count=1)

    if project_index:
        if "icons" in data:
            raise ValueError("browser fixture source already contains an icon catalog")

        text += ICON_CATALOG

    tomllib.loads(text)
    destination.parent.mkdir(parents=True, exist_ok=True)
    destination.write_text(text, encoding="utf-8")

    return destination


def fixture_compositions(root: Path) -> list[tuple[str, Path, str | None]]:
    """Keep legacy consumers and require the complete new layout/variant matrix in every CI caller."""
    sources = [("personal", root / "config/profile.toml"),
               ("organization", root / "config/organization-profile.toml")]
    legacy = [(name, source, None) for name, source in sources]
    legacy.append(("multiple-organizations", root / "examples/multi-organization.toml", None))

    return legacy + [(f"{name}-{layout}", source, layout)
                     for name, source in sources for layout in ("compact", "detailed")]


def publication_fixture(source: Path, destination: Path, layout: str) -> Path:
    """Add full-layer and publication cases to a copied synthetic source, never real consumer content."""
    if layout not in {"compact", "detailed"}:
        raise ValueError("browser publication layout must be compact or detailed")

    original = tomllib.loads(source.read_text(encoding="utf-8"))
    domains = original.get("domains", [])
    families = original.get("publications", [])

    if not domains or not families or not families[0].get("packages"):
        raise ValueError("publication fixture needs a local domain and a published family")

    hub = domains[0]
    project = next((item for item in original.get("projects", []) if item["domain"] == hub["id"]), None)

    if project is None:
        raise ValueError("publication fixture needs a project owned by its hub")

    if "family_info" in families[0] or "icon" in hub or "curves" in original.get("presentation", {}):
        raise ValueError("publication fixture would overwrite authored presentation")

    icon_fixture(source, destination)
    text = destination.read_text(encoding="utf-8")
    text = text.replace("[[domains]]", '[[domains]]\nicon = "browser-hub"', 1)
    text = text.replace("[presentation]", f'[presentation]\npublication_layout = "{layout}"', 1)
    # The remaining machines name no symbol, so the page has to choose the default for them.
    text = text.replace("[[presentation.hardware]]", '[[presentation.hardware]]\nicon = "server"', 1)
    published = families[0]["packages"][0]["id"]
    planned = f"{published}.BrowserPlanned"

    # Cover both badge boundaries with the same long label. Only layered icons have a hit circle.
    organization = original.get("profile", {}).get("variant") == "organization"
    neighbor = "builtin:database-safe" if organization else "browser-hub"

    family = (
        'family_info = { badges = [{ label = "MySQL 8.0.36 (2024-01-16)", package = ' + json.dumps(published)
        + ', icon = "browser-hub" }, { label = "Planned", package = ' + json.dumps(planned)
        + ', icon = ' + json.dumps(neighbor) + ' }], planned = [{ id = ' + json.dumps(planned)
        + ', label = "Planned adapter", summary = "Synthetic future adapter." }] }\n'
    )
    text = text.replace("[[publications]]\n", "[[publications]]\n" + family, 1)
    start, end = hub["anchor"], project["anchor"]
    dx, dy = end[0] - start[0], end[1] - start[1]
    distance = math.hypot(dx, dy)
    # Move the handles sideways so collapsing an authored curve to a straight line is observable.
    source_radius = original.get("layout", {}).get("radii", {}).get(f"domain:{hub['id']}", 61)
    target_radius = project["radius"]
    gap = distance - source_radius - target_radius

    if gap <= 0:
        raise ValueError("publication fixture requires disjoint hub and project circles")

    first = source_radius + gap / 3
    last = target_radius + gap / 3
    bend = gap / 8
    controls = [
        [start[0] + (dx * first - dy * bend) / distance, start[1] + (dy * first + dx * bend) / distance],
        [end[0] - (dx * last + dy * bend) / distance, end[1] - (dy * last - dx * bend) / distance],
    ]

    text += '\n[presentation.curves]\n' + json.dumps(f"project:{project['id']}") + ' = ' + json.dumps(controls) + '\n'
    text += """
[icons.browser-hub]
radius = 64

[[icons.browser-hub.layers]]
motion = { kind = "orbit", seconds = 58, reverse = true }
elements = [{ geometry = { shape = "circle", center = [0, 0], radius = 58 }, fill = "none", stroke = "mint" }]

[[icons.browser-hub.layers]]
motion = { kind = "pulse", seconds = 6, delay = -0.5 }
elements = [{ geometry = { shape = "circle", center = [0, 0], radius = 12 }, fill = "purple", stroke = "none" }]
"""
    tomllib.loads(text)
    destination.write_text(text, encoding="utf-8")

    return destination


def release_snapshot_fixture(source: Path, config: Path, destination: Path) -> Path:
    """Exercise two release policies using only observed public repositories and owned packages."""
    snapshot = json.loads(source.read_text(encoding="utf-8"))
    profile = tomllib.loads(config.read_text(encoding="utf-8"))
    projects = {project["id"]: project for project in profile["projects"]}
    repositories = {repository["full_name"] for repository in snapshot["repositories"]}
    packages = {package["id"].lower(): package for package in snapshot["packages"]}
    releases = {}

    for index, family in enumerate(profile["publications"][:2]):
        project = projects[family["id"]]
        repository = project.get("repository", "")
        owner = repository.split("/")[0]

        if project["visibility"] != "public" or repository not in repositories:
            raise ValueError("release fixture requires an observed public repository")

        versions = {}

        for package in family["packages"]:
            identifier = package["id"].lower()
            observed = packages.get(identifier)

            if observed is None or observed["owner"].lower() != owner.lower():
                raise ValueError("release fixture requires a matching package from its verified owner")

            versions[identifier] = observed["version"]

        lines = [{"major": 10, "frameworks": [10] if index == 0 else [8, 9, 10], "versions": versions}]

        if index == 0:
            # Exercise prerelease text, links and framework spacing in both family layouts.
            older = {identifier: "9.0.0-rc.10" for identifier in versions}
            lines.append({"major": 9, "frameworks": [9], "versions": older})

        releases[repository] = lines

    snapshot["release_lines"] = releases
    destination.write_text(json.dumps(snapshot, indent=2) + "\n", encoding="utf-8")
    text = config.read_text(encoding="utf-8")
    text = text.replace("family_info = { badges", "family_info = { release_policy = true, badges", 1)
    blocks = text.split("[[publications]]")
    blocks[2] = "\nfamily_info = { release_policy = true }" + blocks[2]
    config.write_text("[[publications]]".join(blocks), encoding="utf-8")

    return destination


def require_layout_evidence(report: dict[str, Any], layout: str) -> None:
    """Reject a nominal browser pass that did not actually exercise the generated layout features."""
    checks = report.get("checks", {})
    icons = checks.get("icons", {}).get("fullLayers", {})
    publications = checks.get("publications", {})
    connections = checks.get("field", {}).get("connections", {})

    if not report.get("passed") or icons.get("count", 0) < 1:
        raise AssertionError("browser evidence is missing the layered hub fixture")

    if publications.get("layout") != layout or publications.get("families", 0) < 1:
        raise AssertionError("browser evidence is missing the required publication layout")

    if connections.get("authoredCurves", 0) < 1:
        raise AssertionError("browser evidence is missing the authored curve fixture")

    if layout == "detailed" and (publications.get("planned", 0) < 1 or publications.get("packages", 0) < 1):
        raise AssertionError("browser evidence is missing mixed published and planned inventory")

    if publications.get("summaries", 0) < 1:
        raise AssertionError("browser evidence is missing rendered summary measurements")

    if layout == "compact" and publications.get("badgePairs", 0) < 1:
        raise AssertionError("browser evidence is missing adjacent badges on the same row")

    if layout in {"compact", "detailed"}:
        release = publications.get("releaseLines", {})

        if release.get("multiRelease", 0) < 1 or release.get("multiTarget", 0) < 1:
            raise AssertionError("browser evidence is missing multi-release or multi-target release lines")

        if layout == "detailed" and release.get("plannedRows", 0) < 1:
            raise AssertionError("browser evidence is missing planned release rows")

        if layout == "compact" and release.get("badges", 0) < 1:
            raise AssertionError("browser evidence is missing release-family badges")

        frameworks = publications.get("releaseFrameworks", 0)

        if frameworks < 1 or frameworks != release.get("rows", 0):
            raise AssertionError("browser evidence is missing release framework column measurements")

        if layout == "compact" and publications.get("releaseHeaders", 0) < 2:
            raise AssertionError("browser evidence is missing release title/count clearance measurements")


def verify_profiles(
    root: Path,
    binary: Path,
    output: Path,
    playwright_module: str,
    browser: str | None = None,
    selected: str | None = None,
) -> None:
    """Generate isolated fixtures, then enforce the same actual-browser gate for all or one selected variant."""
    compositions = [item for item in fixture_compositions(root) if selected in {None, item[0]}]
    if not compositions:
        raise ValueError(f"unknown browser fixture: {selected}")

    if output.exists():
        raise ValueError("browser fixture output must be a new directory")

    history = output / "producer-history"
    environment = {**os.environ, "SOURCEFIELD_TEST_HISTORY_OUTPUT": str(history)}
    subprocess.run(
        ["cargo", "test", "--locked", "-p", "sourcefield-cli",
         "generated_live_history_round_trips_producer_metadata"],
        cwd=root, env=environment, check=True,
    )
    if not (history / "index.json").is_file():
        raise AssertionError("the Rust producer did not export its required history fixture")

    for variant, source_config, layout in compositions:
        destination = output / "inputs" / variant / source_config.name
        config = (icon_fixture(source_config, destination) if layout is None else
                  publication_fixture(source_config, destination, layout))
        snapshot = root / "config/offline-snapshot.json"

        if layout in {"compact", "detailed"}:
            snapshot = release_snapshot_fixture(snapshot, config, destination.parent / "snapshot.json")

        consumer = output / variant
        consumer.mkdir(parents=True)
        write_readme(consumer / "README.md", config)
        subprocess.run(
            [
                str(binary),
                "generate",
                "--root",
                str(consumer),
                "--config",
                str(config),
                "--fallback-snapshot",
                str(snapshot),
                "--runtime",
                str(root / "runtime"),
                "--readme",
                "README.md",
                "--offline",
            ],
            check=True,
        )
        subprocess.run(
            [str(binary), "validate", "--root", str(consumer), "--config", str(config)],
            check=True,
        )
        subprocess.run(
            [sys.executable, "-B", str(root / "scripts/validate_artifact.py"),
             "--root", str(consumer), "--config", str(config), "--require-runtime"],
            check=True,
        )
        # Validate real producer output; synthetic geometry alone can miss protocol drift.
        validate_presentation(consumer / "assets")
        command = [
            "node",
            str(root / "scripts/verify-browser.mjs"),
            "--site",
            str(consumer / "docs"),
            "--output",
            str(output / "evidence" / variant),
            "--playwright-module",
            playwright_module,
            "--require-icons",
        ]

        if browser is not None:
            command.extend(["--browser", browser])

        subprocess.run(command, env=environment, check=True)
        report = json.loads((output / "evidence" / variant / "results.json").read_text())
        if layout is not None:
            require_layout_evidence(report, layout)

        if not report["checks"]["icons"].get("requiredFixture"):
            raise AssertionError("browser evidence is missing the required icon catalog fixture")

        if "real Rust producer history archive selected" not in json.dumps(report):
            raise AssertionError("browser evidence is missing the required Rust producer history check")


def main() -> int:
    """Run offline fixture generation with an explicitly provisioned browser test tool."""
    root = Path(__file__).resolve().parents[1]
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=Path, required=True)
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--playwright-module", required=True)
    parser.add_argument("--browser")
    parser.add_argument("--variant", help="check only this fixture instead of all")
    args = parser.parse_args()
    verify_profiles(
        root,
        args.binary.resolve(),
        args.output.absolute(),
        args.playwright_module,
        args.browser,
        args.variant,
    )

    return 0


if __name__ == "__main__":
    raise SystemExit(main())
