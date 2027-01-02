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
PROBE_ICON = """<svg xmlns="http://www.w3.org/2000/svg" viewBox="-80 -80 160 160" data-radius="64">
  <rect x="-48" y="-48" width="96" height="96" rx="3" fill="#090f1c" data-theme-fill="recess"
    stroke="#4de7c2" data-theme-stroke="mint"/>
  <circle r="8" fill="#ffbd7a" data-theme-fill="amber" data-signal="1"/>
  <ellipse rx="16" ry="6" fill="none" stroke="#a898ff" data-theme-stroke="purple"/>
  <path d="M-20 0L20 0" fill="none" stroke="#7acfff" data-theme-stroke="blue"/>
</svg>
"""
HUB_ICON = """<svg xmlns="http://www.w3.org/2000/svg" viewBox="-80 -80 160 160" data-radius="64">
  <g data-motion="orbit 58 reverse">
    <circle r="58" fill="none" stroke="#4de7c2" data-theme-stroke="mint"/>
  </g>
  <g data-motion="pulse 6 -0.5">
    <circle r="12" fill="#a898ff" data-theme-fill="purple"/>
  </g>
</svg>
"""


def write_icon(config: Path, name: str, text: str) -> None:
    """Put an icon file where the generator looks for it, next to the copied configuration."""
    path = config.parent / "icons" / f"{name}.svg"
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(text, encoding="utf-8")


def icon_fixture(source: Path, destination: Path, *, organization: bool = False) -> Path:
    """Copy a synthetic config and its local imports, adding bounded icon coverage."""
    text = source.read_text(encoding="utf-8")
    data = tomllib.loads(text)
    projects = data.get("projects", [])
    imports = data.get("imports", [])

    if imports:
        for imported in imports:
            if "repository" in imported:
                raise ValueError("browser fixtures require local organization imports")

            relative = Path(imported["path"])

            if relative.is_absolute() or ".." in relative.parts:
                raise ValueError("browser fixture imports must stay beside the copied config")

            icon_fixture(source.parent / relative, destination.parent / relative, organization=True)
    elif organization and len(projects) < len(ICON_KEYS):
        for index in range(len(projects), len(ICON_KEYS)):
            text += f"""
[[projects]]
id = "browser-icon-{index}"
name = "Icon {index}"
full_name = "Browser icon {index}"
summary = "Isolated release-browser icon fixture."
"""
    elif len(projects) < len(ICON_KEYS):
        raise ValueError("browser fixture requires three projects or local organization imports")

    if any("icon" in project for project in projects[:len(ICON_KEYS)]):
        raise ValueError("browser fixture source already contains an icon selector")

    parts = text.split("[[projects]]\n")

    # Assign exactly the three fixture selectors without rewriting anything else.
    for index, name in enumerate(ICON_KEYS[:len(parts) - 1], start=1):
        parts[index] = f'icon = "{name}"\n{parts[index]}'

    if len(parts) > 1:
        if projects and "integrates" in projects[0]:
            raise ValueError("browser fixture source already contains a relationship with a purpose")

        # The first project explains one technology, so the browser has a purpose to show.
        parts[1] = 'integrates = [{ for = "Browser fixture purpose", with = ["docker"] }]\n' + parts[1]

    text = "[[projects]]\n".join(parts)

    # Lead with the last project, whose authored position cannot satisfy the order by accident.
    if projects and "presentation" in data:
        lead = f'[presentation]\nfeatured = ["project:{projects[-1]["id"]}"]'
        text = text.replace("[presentation]", lead, 1)

    tomllib.loads(text)
    destination.parent.mkdir(parents=True, exist_ok=True)
    destination.write_text(text, encoding="utf-8")

    if len(parts) > 1:
        write_icon(destination, "browser-probe", PROBE_ICON)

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
    table = "[owner]" if "owner" in original else "[[owners]]"
    hub = original.get("owner") or next(iter(original.get("owners", [])), None)
    projects = original.get("projects", [])
    packages = next((item["packages"] for item in projects if "packages" in item), {})
    places = {item["id"]: item for item in original.get("layout", {}).get("hubs", [])}

    if hub is None or not packages.get("known"):
        raise ValueError("publication fixture needs an owner and a published family")

    if not any(item.get("owner", hub["id"]) == hub["id"] for item in projects):
        raise ValueError("publication fixture needs a project owned by its hub")

    place = places.get(hub["id"], {})

    if "icon" in hub or "badges" in packages or any("curve" in slot for slot in place.get("slots", [])):
        raise ValueError("publication fixture would overwrite authored presentation")

    icon_fixture(source, destination)
    text = destination.read_text(encoding="utf-8")
    text = text.replace(table, f'{table}\nicon = "browser-hub"', 1)
    text = re.sub(r'(?m)^publication_layout = ".*"$', f'publication_layout = "{layout}"', text, count=1)
    # The remaining machines name no symbol, so the page has to choose the default for them.
    text = text.replace("hardware = [\n  { ", 'hardware = [\n  { icon = "server", ', 1)
    published = packages["known"][0]["id"]
    planned = f"{published}.BrowserPlanned"

    # Cover both badge boundaries with the same long label. Only layered icons have a hit circle.
    organization = original["profile"]["variant"] == "organization"
    neighbor = "builtin:database-safe" if organization else "browser-hub"
    badges = f"""[projects.packages]
badges = [
  {{ label = "MySQL 8.0.36 (2024-01-16)", package = {json.dumps(published)}, icon = "browser-hub" }},
  {{ label = "Planned", package = {json.dumps(planned)}, icon = {json.dumps(neighbor)} }},
]"""
    entry = f"""known = [
  {{ id = {json.dumps(planned)}, name = "Planned adapter", summary = "Synthetic future adapter.", planned = true }},"""
    text = text.replace("[projects.packages]", badges, 1).replace("known = [", entry, 1)

    # The first slot of the hub belongs to its first project.
    slot = place["slots"][0]
    project = next(item for item in projects if item.get("owner", hub["id"]) == hub["id"])
    start, end = place["at"], slot["at"]
    dx, dy = end[0] - start[0], end[1] - start[1]
    distance = math.hypot(dx, dy)
    # Move the handles sideways so collapsing an authored curve to a straight line is observable.
    source_radius = place.get("size", 61)
    target_radius = project["size"]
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
    written = f"{{ at = {json.dumps(end)} }}"

    if written not in text:
        raise ValueError("publication fixture cannot find the slot of its project")

    text = text.replace(written, f"{{ at = {json.dumps(end)}, curve = {json.dumps(controls)} }}", 1)
    tomllib.loads(text)
    destination.write_text(text, encoding="utf-8")
    write_icon(destination, "browser-hub", HUB_ICON)

    return destination


def release_snapshot_fixture(source: Path, config: Path, destination: Path) -> Path:
    """Exercise two release policies using only observed public repositories and owned packages."""
    snapshot = json.loads(source.read_text(encoding="utf-8"))
    profile = tomllib.loads(config.read_text(encoding="utf-8"))
    owners = [profile["owner"]] if "owner" in profile else profile["owners"]
    accounts = {owner["id"]: owner.get("account", profile["profile"]["username"]) for owner in owners}
    families = [project for project in profile["projects"] if "packages" in project]
    repositories = {repository["full_name"] for repository in snapshot["repositories"]}
    packages = {package["id"].lower(): package for package in snapshot["packages"]}
    releases = {}

    for index, project in enumerate(families[:2]):
        owner = accounts[project.get("owner", owners[0]["id"])]
        repository = f'{owner}/{project.get("repository", "")}'

        if repository not in repositories:
            raise ValueError("release fixture requires an observed public repository")

        versions = {}

        for package in project["packages"]["known"]:
            if package.get("planned"):
                continue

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
    config.write_text(text.replace("release_lines = false", "release_lines = true", 2), encoding="utf-8")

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
    if not (history / "history.jsonl").is_file():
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

        if "real Rust producer history selected" not in json.dumps(report):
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
