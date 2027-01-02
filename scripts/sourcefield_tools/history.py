"""Restore every published state from the history file with the same rules as the generator and the browser."""

from __future__ import annotations

from collections.abc import Iterator
from datetime import UTC, date, datetime
from pathlib import Path

from sourcefield_tools.artifacts import parse_json, require
from sourcefield_tools.observations import timestamp

# Same bound as MAX_HISTORY_BYTES in the Rust core.
MAX_HISTORY_BYTES = 64 * 1024 * 1024
COLLECTIONS = ("nodes", "edges", "packages", "activity", "sections", "icons")
_FIELDS = {"at", "set", "gone", "order", "day"}
_DAY_FIELDS = {"counters", "changes", "since"}


def _merged(old: object, change: object) -> object:
    """Change the named fields of an object and replace everything else."""
    if not isinstance(old, dict) or not isinstance(change, dict):
        return change

    return {name: value for name, value in (old | change).items() if value is not None}


class _Parts:
    """A state as separate entries."""

    def __init__(self) -> None:
        self.fields: dict[str, object] = {}
        self.members: dict[str, dict[str, object]] = {name: {} for name in COLLECTIONS}

    def _place(self, key: str) -> tuple[dict[str, object], str]:
        collection, separator, name = key.partition("/")
        if separator and collection in self.members:
            return self.members[collection], name

        return self.fields, key

    def apply(self, line: dict) -> None:
        """Apply the changes of one line in their written order."""
        for key in line.get("gone", []):
            entries, name = self._place(key)
            require(name in entries, "history removes an unknown entry")
            del entries[name]

        for key, change in line["set"].items():
            entries, name = self._place(key)
            entries[name] = _merged(entries.get(name), change)

        for collection, names in line.get("order", {}).items():
            members = self.members.get(collection, {})
            require(len(names) == len(members) and set(names) == set(members), "incomplete history order")
            self.members[collection] = {name: members[name] for name in names}

    def state(self, at: str) -> dict:
        """Return the complete state. One without provider sections or own icons leaves these out."""
        state = self.fields | {"generated_at": at}
        for name, members in self.members.items():
            if members or name not in {"sections", "icons"}:
                state[name] = dict(members) if name == "icons" else list(members.values())

        return state


def joined_days(days: list[tuple[str, dict]]) -> dict:
    """Join the daily numbers. A counter without a new number keeps the one from the day before."""
    series: dict[tuple[str, str, str, str], list] = {}
    changes: list[dict] = []
    since: dict[str, dict[str, str]] = {}

    for index, (day, record) in enumerate(days):
        require(set(record) <= _DAY_FIELDS, "unsupported history day")
        for values in series.values():
            values.append(values[-1])

        for provider, kinds in record.get("counters", {}).items():
            for kind, periods in kinds.items():
                for period, packages in periods.items():
                    for identity, value in packages.items():
                        key = (provider, identity, kind, period)
                        series.setdefault(key, [None] * (index + 1))[index] = value

        for change in record.get("changes", []):
            require("date" not in change, "a history change repeats its day")
            changes.append(change | {"date": day})

        for provider, start in record.get("since", {}).items():
            since.setdefault(provider, {})[day] = start

    rows = [{"provider": provider, "id": identity, "kind": kind, "period": period, "values": values}
            for (provider, identity, kind, period), values in series.items()]

    return {"schema_version": 1, "dates": [day for day, _ in days], "since": since, "series": rows, "changes": changes}


def read_history(path: Path) -> Iterator[dict]:
    """Yield every state, oldest first, and then the daily numbers as the last document."""
    require(not path.is_symlink() and path.is_file(), "history must be a regular file")
    with path.open("rb") as handle:
        raw = handle.read(MAX_HISTORY_BYTES + 1)

    require(len(raw) <= MAX_HISTORY_BYTES, "history exceeds 64 MiB")
    lines = raw.split(b"\n")
    require(lines.pop() == b"", "the last history line is incomplete")
    parts = _Parts()
    days: list[tuple[str, dict]] = []
    recorded: set[str] = set()
    last = None

    for index, text in enumerate(lines):
        line = parse_json(text, f"{path}:{index + 1}")
        require(set(line) <= _FIELDS | ({"version"} if index == 0 else set())
                and (index > 0 or type(line.get("version")) is int and line["version"] == 1),
                "unsupported history version")

        if "set" in line:
            timestamp(line["at"])
            # Python reads at most microseconds, so the written fraction decides within one of them.
            moment = (datetime.fromisoformat(line["at"]).astimezone(UTC), line["at"])
            require(last is None or last < moment, "history states are not in time order")
            last = moment
            day = moment[0].date().isoformat()
            recorded.add(day)
            parts.apply(line)

            yield parts.state(line["at"])
        else:
            require(set(line) <= {"version", "at", "day"} and "day" in line, "history line without content")
            day = date.fromisoformat(line["at"]).isoformat()

        if "day" in line:
            days.append((day, line["day"]))

    timeline = joined_days(days)
    require(recorded <= set(timeline["dates"]), "a history state has no numbers for its day")

    yield timeline
