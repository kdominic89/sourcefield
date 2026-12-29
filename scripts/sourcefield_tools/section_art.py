"""Reconcile each distribution card with its exact position, text and destination."""

from __future__ import annotations

import math
import re
import xml.etree.ElementTree as ET
from itertools import groupby

from sourcefield_tools.artifacts import require
from sourcefield_tools.distributions import LIVE, PROVIDERS, published_identity

_SVG = "{http://www.w3.org/2000/svg}"


def _unit(provider: str, count: int) -> str:
    """Keep distinct populations separate from the legacy package count."""
    if provider in {"ghcr", "docker-hub"}:
        return "IMAGE REPOSITORY" if count == 1 else "IMAGE REPOSITORIES"

    if provider == "mcp-registry":
        return "DIRECTORY ENTRY" if count == 1 else "DIRECTORY ENTRIES"

    singular = {
        "go-modules": "MODULE", "github-releases": "RELEASE", "vscode-marketplace": "LISTING",
        "open-vsx": "LISTING", "homebrew": "INSTALL RECORD", "winget": "INSTALL RECORD",
    }.get(provider, "PACKAGE")

    return singular if count == 1 else singular + "S"


def _plans(rows: list) -> str:
    """Count plans once per identity, even with multiple channels."""
    count = len({row["name"] for row in rows if row["status"] == "planned"})

    return f" / {count} PLANNED" if count else ""


def _release(row: dict) -> str:
    """An unresolved selector still has its own identity."""
    return " / ".join(filter(None, (row["selector"], row["version"])))


def _extra_lines(row: dict, detailed: bool) -> int:
    """Side-by-side captions share line height. Stacked captions each reserve their own lines."""
    names = (len(row["name"]) - 1) // (92 if detailed else 52)
    releases = max(0, len(_release(row)) - 1) // (58 if detailed else 52)

    return max(names, releases) if detailed else names + releases


def _card(element: ET.Element, row: dict, provider: str, box: tuple) -> None:
    """Check focus and all visible content within the target's own hit area."""
    texts = []
    if row["label"] and row["label"] != row["name"]:
        texts.append(row["label"])

    status = row["status"] + (" / verified" if row["verified"] else "") + (" / deprecated" if row["deprecated"] else "")
    texts.extend(filter(None, (row["name"], _release(row), status)))
    spoken = " / ".join([provider, *texts])
    require(element.get("data-member") == row["name"] and element.get("data-selector") == row["selector"]
            and element.get("data-status") == row["status"] and element.get("aria-label") == spoken
            and element.get("role") == "group", "provider card identity or accessible label differs")

    target = element
    if row["url"]:
        require(len(element) == 1 and element[0].tag == _SVG + "a" and element[0].get("href") == row["url"]
                and element[0].get("aria-label") == spoken, "provider card destination differs")
        target = element[0]
    else:
        require(element.get("tabindex") == "0", "unlinked provider card must be keyboard accessible")

    require(len(target) == len(texts) + 1 and target[0].tag == _SVG + "rect", "missing provider card geometry")
    actual = [float(target[0].get(axis, "nan")) for axis in ("x", "y", "width", "height")]
    require(math.dist(actual, box) < .01, "provider card geometry differs")
    left, top, width, height = box
    for label, expected in zip(target[1:], texts):
        require(label.tag == _SVG + "text" and "".join(label.itertext()) == expected, "provider card text differs")
        for part in label.iter():
            require(part.tag in {_SVG + "text", _SVG + "tspan"} and left < float(part.get("x", "nan")) < left + width
                    and top < float(part.get("y", "nan")) < top + height, "provider card text outside its bounds")


def _block(element: ET.Element, rows: list, section: dict, y: float) -> float:
    """Lay out one contiguous subgroup in source order using the tallest card on each line."""
    if section["layout"] == "grouped":
        group = rows[0]["group"]
        count = len({published_identity(section["provider"], row) for row in rows if row["status"] in LIVE})
        heading = f'{group or "Other"} / {count}{_plans(rows)}'
        require(element.get("data-group") == group and element.get("aria-label") == heading
                and [item.text for item in element.findall(_SVG + "text")] == [heading], "provider group differs")
        y += 44

    cards = [item for item in element if "data-member" in item.attrib]
    require(len(cards) == len(rows), "provider card inventory differs")
    detailed = section["layout"] == "detailed"
    columns = 1 if detailed else 3
    for start in range(0, len(rows), columns):
        line = rows[start:start + columns]
        height = 74 + 21 * max(_extra_lines(row, detailed) for row in line)
        for column, row in enumerate(line):
            box = (64 + column * 562, y, 1672 if detailed else 548, height)
            _card(cards[start + column], row, section["provider"], box)

        y += height + 8

    return y


def _section(element: ET.Element, section: dict, previous: float | None) -> float:
    """Bind the title, population, ownership and reading order to this section alone."""
    for key in ("layout", "domain", "provider"):
        require(element.get("data-" + key) == section[key], "provider section metadata differs")

    rows = section["rows"]
    count = section["count"]
    provider = section["provider"]
    caption = f"{PROVIDERS[provider].upper()} / {count} {_unit(provider, count)}{_plans(rows)}"
    require([item.text for item in element.findall(_SVG + "text")] == [section["label"], caption]
            and element.get("aria-label") == section["label"] + " / " + caption, "provider heading differs")
    require(len(element) > 0 and element[0].tag == _SVG + "path", "provider section separator missing")
    rule = re.fullmatch(r"M64 ([0-9.]+)H1736", element[0].get("d", ""))
    require(rule is not None, "invalid provider section separator")
    top = float(rule[1])
    require(previous is None or abs(top - previous) < .01, "provider sections overlap or have incorrect spacing")
    y = top + 72
    groups = [item for item in element if "data-group" in item.attrib]
    if section["layout"] == "grouped":
        blocks = [list(items) for _, items in groupby(rows, key=lambda row: row["group"])]
        require(len(groups) == len(blocks), "provider group inventory differs")
        for group, items in zip(groups, blocks):
            y = _block(group, items, section, y)
    else:
        require(not groups, "unexpected provider groups")
        y = _block(element, rows, section, y)

    links = [value for part in element.iter() for key, value in part.attrib.items() if key.rsplit("}", 1)[-1] == "href"]
    require(links == [row["url"] for row in rows if row["url"]], "unexpected provider section destination")
    require(not any("transform" in item.attrib for item in element.iter()), "unexpected provider section transform")

    return y + 24


def validate_section_art(svg: ET.Element, state: dict) -> None:
    """Require the complete provider projection in every rendered variant."""
    expected = [section for section in state.get("sections", []) if section["rows"]]
    sections = [item for item in svg.iter() if item.get("data-module") == "distribution"]
    require([item.get("data-section-id") for item in sections] == [s["id"] for s in expected],
            "provider section order or inventory differs")
    require(sum("data-member" in item.attrib for item in svg.iter()) == sum(len(s["rows"]) for s in expected),
            "unexpected provider card inventory")
    if not expected:
        return

    require(svg.get("role") == "group", "provider links require an accessible container")
    parent = next(item for item in svg.iter() if sections[0] in item)
    require(list(parent)[-len(sections)-1:-1] == sections, "provider sections must precede the footer")
    scale = state["canvas"]["width"] / 1800
    transform = re.fullmatch(r"scale\(([0-9.]+) ([0-9.]+)\)", parent.get("transform", ""))
    require(transform is not None and all(abs(float(v) - scale) < .00001 for v in transform.groups()),
            "provider scale differs from state")
    footer = re.fullmatch(r"translate\(0 ([-0-9.]+)\)", parent[-1].get("transform", ""))
    require(footer is not None, "provider footer missing")
    boundary = float(footer[1]) + (1337 if state["profile"]["variant"] == "personal" else 1455)
    bottom = None
    for element, section in zip(sections, expected):
        bottom = _section(element, section, bottom)

    require(abs(bottom - boundary) < .01 and boundary * scale < state["canvas"]["height"],
            "provider section does not fit the canvas")
