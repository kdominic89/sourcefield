"""Expose one repository bootstrap for tests of uninstalled command-line tooling."""

import sys
from collections.abc import Iterator
from contextlib import contextmanager
from pathlib import Path
from tempfile import TemporaryDirectory

ROOT = Path(__file__).resolve().parents[2]
SCRIPTS = ROOT / "scripts"

# Discovery and direct test execution share the same command-module identities without an installation step.
if str(SCRIPTS) not in sys.path:
    sys.path.insert(0, str(SCRIPTS))


@contextmanager
def temporary_workspace() -> Iterator[Path]:
    """Yield an isolated workspace with an absolute path for fixture commands."""
    with TemporaryDirectory() as directory:
        yield Path(directory).resolve()
