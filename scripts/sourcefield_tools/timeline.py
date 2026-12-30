"""Replay the daily history record with the same rules as the generator and the browser."""

from __future__ import annotations

from datetime import date
from itertools import pairwise

from sourcefield_tools.artifacts import require
from sourcefield_tools.distributions import PROVIDERS

PROJECT_KINDS = {"project-added", "project-removed"}
PACKAGE_KINDS = {"package-added", "package-removed"}
VERSION_KINDS = {"baseline", "version"}


def _text(value: object) -> bool:
    """Accept only text that carries something to show."""
    return isinstance(value, str) and value != ""


def _dates(names: object) -> dict[str, int]:
    """Return the position of every day in one ascending ISO calendar."""
    require(isinstance(names, list) and all(_text(name) for name in names), "invalid timeline dates")
    require(all(date.fromisoformat(name).isoformat() == name for name in names)
            and all(left < right for left, right in pairwise(names)), "timeline dates are not ascending")

    return {name: position for position, name in enumerate(names)}


def _series(rows: object, days: int) -> None:
    """Every counter has one optional whole number per day."""
    require(isinstance(rows, list), "invalid timeline series")
    keys = set()

    for row in rows:
        require(set(row) == {"provider", "id", "kind", "period", "values"} and row["provider"] in PROVIDERS
                and all(_text(row[key]) for key in ("id", "kind", "period")), "invalid timeline series")
        keys.add((row["provider"], row["id"], row["kind"], row["period"]))
        require(isinstance(row["values"], list) and len(row["values"]) == days
                and all(value is None or type(value) is int and value >= 0 for value in row["values"]),
                "invalid timeline values")

    require(len(keys) == len(rows), "duplicate timeline series")


def _change(change: dict, projects: set[str], packages: dict[tuple[str, str], dict[str, str]]) -> None:
    """Apply one change. It must match the inventory left by all earlier ones."""
    kind = change["kind"]
    key = (change.get("provider"), change["id"])
    fields = {"date", "kind", "id"}

    if kind in PROJECT_KINDS:
        added = kind == "project-added"
        require(set(change) == fields | ({"label"} if added else set()) and _text(change["id"])
                and (not added or _text(change["label"])) and (change["id"] in projects) != added,
                "contradictory project change")
        (projects.add if added else projects.remove)(change["id"])
        return

    require(key[0] in PROVIDERS and _text(change["id"]), "invalid package change")

    if kind in PACKAGE_KINDS:
        added = kind == "package-added"
        require(set(change) == fields | {"provider"} and (key in packages) != added,
                "contradictory package change")
        if added:
            packages[key] = {}
        else:
            del packages[key]
        return

    require(kind in VERSION_KINDS and key in packages
            and fields | {"provider", "channel"} < set(change) <= fields | {"provider", "channel", "from", "to"}
            and all(_text(change[name]) for name in ("channel", "from", "to") if name in change)
            and change.get("from") != change.get("to") and (kind == "version" or "from" not in change)
            and packages[key].get(change["channel"]) == change.get("from"), "contradictory version change")

    if "to" in change:
        packages[key][change["channel"]] = change["to"]
    else:
        del packages[key][change["channel"]]


def validate_timeline(timeline: dict) -> None:
    """Reject unsorted, incomplete or contradictory daily numbers and changes."""
    require({"schema_version", "dates", "series", "changes"} <= set(timeline)
            <= {"schema_version", "dates", "since", "series", "changes"}
            and type(timeline["schema_version"]) is int and timeline["schema_version"] == 1,
            "unsupported history timeline")
    days = _dates(timeline["dates"])

    for provider, periods in timeline.get("since", {}).items():
        require(provider in PROVIDERS and periods
                and all(end in days and start in days and start < end for end, start in periods.items()),
                "invalid timeline period")

    _series(timeline["series"], len(days))
    projects: set[str] = set()
    packages: dict[tuple[str, str], dict[str, str]] = {}
    previous = 0

    for change in timeline["changes"]:
        position = days.get(change["date"], -1)
        require(position >= previous, "timeline change without a recorded day")
        previous = position
        _change(change, projects, packages)
