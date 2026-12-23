"""Require one shared interpretation of reusable workflow scalars and shell blocks."""

import json
import tempfile
import unittest
from pathlib import Path

# Bootstrap uninstalled tooling so discovery and direct execution share module identities.
from support.releases import release_lock

import check_pin
from sourcefield_tools.workflow_policy import GENERATOR


class WorkflowPinTests(unittest.TestCase):
    """Protect the reviewed source identity and unrelated YAML bytes."""

    def setUp(self) -> None:
        """Use a valid local lock and an isolated update destination."""
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.root = Path(temporary.name)
        self.lock = self.root / "sourcefield.lock.json"
        self.lock.write_text(json.dumps(release_lock()), encoding="ascii")
        self.workflow = self.root / "workflow.yml"
        self.review = self.root / "review"

    def test_preparation_preserves_yaml_around_quoted_pin(self) -> None:
        """Replace only the selected SHA, even if a comment repeats the old one."""
        old = "c" * 40
        source = f'    "uses": "{GENERATOR}@{old}" # {old}\r\n'
        self.workflow.write_bytes(source.encode("ascii"))

        check_pin.prepare_update(self.lock, self.workflow, self.review)

        result = (self.review / self.workflow.name).read_bytes()
        self.assertEqual(result, source.replace(old, "a" * 40, 1).encode("ascii"))

    def test_preparation_ignores_shell_references(self) -> None:
        """Keep embedded shell text byte-identical while updating a real pin."""
        reference = f"uses: {GENERATOR}@{'b' * 40}"
        source = f"    run: |\n      {reference}\n    {reference}\n"
        self.workflow.write_bytes(source.encode("ascii"))

        check_pin.prepare_update(self.lock, self.workflow, self.review)

        result = (self.review / self.workflow.name).read_bytes()
        expected = f"    run: |\n      {reference}\n    uses: {GENERATOR}@{'a' * 40}\n"
        self.assertEqual(result, expected.encode("ascii"))

    def test_shell_reference_is_not_a_pin(self) -> None:
        """A shell body cannot supply the entire lock identity."""
        self.workflow.write_text(f"run: |\n  uses: {GENERATOR}@{'a' * 40}\n", encoding="ascii")

        with self.assertRaisesRegex(ValueError, "exactly one"):
            check_pin.check_pin(self.lock, self.workflow)

    def test_mixed_quoted_duplicate_prevents_update(self) -> None:
        """The literal and quoted forms count as two real declarations."""
        ref = f"{GENERATOR}@{'a' * 40}"
        self.workflow.write_text(f"uses: {ref}\nuses: '{ref}'\n", encoding="ascii")

        with self.assertRaisesRegex(ValueError, "exactly one"):
            check_pin.prepare_update(self.lock, self.workflow, self.review)

        self.assertFalse(self.review.exists())


if __name__ == "__main__":
    unittest.main()
