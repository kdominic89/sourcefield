#!/usr/bin/env python3
"""Check or prepare the literal reusable-workflow mirror of a release lock.

Why Python: Consumers check the workflow pin before running any code from the selected release.
"""

from __future__ import annotations

import argparse
from pathlib import Path

from sourcefield_tools.release import read_lock
from sourcefield_tools.workflow_policy import GENERATOR, generator_reference


def check_pin(lock_path: Path, workflow: Path, own_commit: str | None = None) -> None:
    """Reject missing, duplicated or divergent workflow/source identities."""
    lock = read_lock(lock_path)
    reference = generator_reference(workflow.read_text(encoding="utf-8"), workflow)

    if reference.value.partition("@")[2] != lock["source_commit"]:
        raise ValueError("exactly one workflow pin must match sourcefield.lock.json")

    if own_commit is not None and own_commit != lock["source_commit"]:
        raise ValueError(
            "executing reusable workflow revision differs from the consumer lock"
        )


def prepare_update(lock_path: Path, workflow: Path, destination: Path) -> None:
    """Prepare both files in a new review directory; do not alter the active consumer."""
    lock = read_lock(lock_path)
    if destination.exists():
        raise ValueError("update requires a new output directory")

    # WHY: Reading text with newline conversion would also modify unrelated CRLF lines.
    original = workflow.read_bytes().decode("utf-8")
    reference = generator_reference(original, workflow)
    start = reference.start + len(GENERATOR) + 1
    end = reference.start + len(reference.value)
    updated = original[:start] + lock["source_commit"] + original[end:]

    destination.mkdir(parents=True)
    (destination / "sourcefield.lock.json").write_bytes(lock_path.read_bytes())
    (destination / workflow.name).write_bytes(updated.encode("utf-8"))
    check_pin(destination / "sourcefield.lock.json", destination / workflow.name)


def main() -> int:
    """Validate pins or produce a reviewable paired update without Git mutations."""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--lock", type=Path, required=True)
    parser.add_argument("--workflow", type=Path, required=True)
    parser.add_argument("--own-commit")
    parser.add_argument("--prepare", type=Path)
    args = parser.parse_args()
    if args.prepare is not None:
        prepare_update(args.lock, args.workflow, args.prepare)
    else:
        check_pin(args.lock, args.workflow, args.own_commit)

    return 0


if __name__ == "__main__":
    raise SystemExit(main())
