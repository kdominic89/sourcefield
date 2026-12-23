"""Check that source-build preview preserves the original workspace boundary."""

import subprocess
import sys
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

# Bootstrap uninstalled tooling so discovery and direct execution share module identities.
from support import SCRIPTS

import bootstrap_preview


class PreviewRootTests(unittest.TestCase):
    """Forward caller paths without stripping symlink components before Rust validation."""

    def forwarded_root(self, root: Path) -> str:
        """Record the exact value passed to the generator without starting Cargo."""
        result = subprocess.CompletedProcess(["cargo"], 0)

        argv = [str(SCRIPTS / "bootstrap_preview.py"), "--root", str(root)]

        with (
            patch.object(sys, "argv", argv),
            patch.object(bootstrap_preview.subprocess, "run", return_value=result) as process,
        ):
            bootstrap_preview.main()

        command = process.call_args.args[0]

        return command[command.index("--root") + 1]

    def test_symlink_root_is_visible_to_cli_validation(self) -> None:
        """The Rust workspace policy must see the rejected alias itself."""
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            alias = root / "alias"
            alias.symlink_to(root, target_is_directory=True)

            actual = self.forwarded_root(alias)

            self.assertEqual(actual, str(alias))

    def test_relative_root_is_preserved(self) -> None:
        """Cargo inherits the user's cwd and the CLI resolves the relative path."""
        root = Path("consumer")

        actual = self.forwarded_root(root)

        self.assertEqual(actual, str(root))


if __name__ == "__main__":
    unittest.main()
