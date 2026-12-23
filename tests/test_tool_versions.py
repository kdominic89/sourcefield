"""Check explicit Binaryen pin updates without network or repository mutations."""

from __future__ import annotations

import contextlib
import io
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch
from urllib.error import URLError

# Bootstrap uninstalled tooling so discovery and direct execution share module identities.
from support.tool_versions import future, manifest, release, write_manifest

import tool_versions
from sourcefield_tools import binaryen


class ToolVersionTests(unittest.TestCase):
    """Separate local identity, read-only checks and deliberate atomic updates."""

    def setUp(self):
        """Create one isolated authored manifest for each CLI behavior."""
        self.temporary = tempfile.TemporaryDirectory()
        self.addCleanup(self.temporary.cleanup)
        self.root = Path(self.temporary.name).resolve()
        self.current = manifest()
        self.path = write_manifest(self.root, self.current)

    def execute(self, mode, latest=None):
        """Replace only official metadata and the authored repository root."""
        stdout, stderr = io.StringIO(), io.StringIO()
        with (
            patch.object(tool_versions, "ROOT", self.root),
            patch.object(binaryen, "fetch_json", side_effect=[latest or release(self.current), release(self.current)]),
            contextlib.redirect_stdout(stdout), contextlib.redirect_stderr(stderr),
        ):
            result = tool_versions.main([mode])

        return result, stdout.getvalue(), stderr.getvalue()

    def test_version_is_offline(self):
        output = io.StringIO()
        with (
            patch.object(tool_versions, "ROOT", self.root),
            patch.object(binaryen, "fetch_json") as fetch,
            contextlib.redirect_stdout(output),
        ):
            result = tool_versions.main(["--version"])

        self.assertEqual((result, output.getvalue()), (0, "133\n"))
        fetch.assert_not_called()

    def test_current_check_preserves_bytes(self):
        before = self.path.read_bytes()

        result, output, errors = self.execute("--check")

        self.assertEqual((result, errors), (0, ""))
        self.assertIn("all five", output)
        self.assertEqual(self.path.read_bytes(), before)

    def test_offline_version_includes_the_packaging_revision(self) -> None:
        """Show the exact revision without querying GitHub."""
        # Arrange
        write_manifest(self.root, future(self.current, 134, "a"))
        output = io.StringIO()

        # Act
        with (
            patch.object(tool_versions, "ROOT", self.root),
            patch.object(binaryen, "fetch_json") as fetch,
            contextlib.redirect_stdout(output),
        ):
            result = tool_versions.main(["--version"])

        # Assert
        self.assertEqual((result, output.getvalue()), (0, "134.a\n"))
        fetch.assert_not_called()

    def test_lettered_stable_release_is_recognized_by_freshness_check(self) -> None:
        """A lettered revision must report an upgrade without editing the current pin."""
        # Arrange
        latest = release(future(self.current, 134, "a"))
        before = self.path.read_bytes()

        # Act
        result, output, errors = self.execute("--check", latest)

        # Assert
        self.assertEqual((result, output), (1, ""))
        self.assertIn("latest stable is 134.a", errors)
        self.assertEqual(self.path.read_bytes(), before)

    def test_stale_check_is_read_only_and_actionable(self):
        before = self.path.read_bytes()

        result, output, errors = self.execute("--check", release(future(self.current)))

        self.assertEqual((result, output), (1, ""))
        self.assertIn("python3 scripts/tool_versions.py --update", errors)
        self.assertEqual(self.path.read_bytes(), before)

    def test_same_number_revision_is_a_distinct_upgrade(self) -> None:
        """The explicit update must publish a lettered build even with the same tool number."""
        # Arrange
        candidate = future(self.current, 133, "a")

        # Act
        with patch.object(tool_versions, "candidate_manifest", return_value=candidate):
            result, output, errors = self.execute("--update", release(candidate))

        # Assert
        self.assertEqual((result, errors), (0, ""))
        self.assertIn("133 -> 133.a", output)
        self.assertEqual(binaryen.read_manifest(self.root), candidate)

    def test_lettered_pin_is_queried_when_a_newer_version_exists(self) -> None:
        """Never strip the pin revision while verifying old artifacts before upgrading."""
        # Arrange
        pinned = future(self.current, 134, "a")
        write_manifest(self.root, pinned)
        documents = [release(future(self.current, 135)), release(pinned)]
        stderr = io.StringIO()

        # Act
        with (
            patch.object(tool_versions, "ROOT", self.root),
            patch.object(binaryen, "fetch_json", side_effect=documents) as fetch,
            contextlib.redirect_stderr(stderr),
        ):
            result = tool_versions.main(["--check"])

        # Assert
        self.assertEqual(result, 1)
        self.assertIn("134.a is outdated", stderr.getvalue())
        fetch.assert_called_with(binaryen.API + "/tags/version_134.a")

    def test_lettered_pin_cannot_be_downgraded_to_its_base(self) -> None:
        """A lower revision cannot replace the same tool number."""
        # Arrange
        pinned = future(self.current, 134, "a")
        write_manifest(self.root, pinned)

        # Act
        with self.assertRaisesRegex(ValueError, "refusing downgrade"):
            tool_versions.update_manifest(self.root, pinned, future(self.current))

        # Assert
        self.assertEqual(binaryen.read_manifest(self.root), pinned)

    def test_same_version_mutated_asset_requires_manual_review(self):
        document = release(self.current)
        document["assets"][0]["digest"] = "sha256:" + "0" * 64

        result, output, errors = self.execute("--update", document)

        self.assertEqual((result, output), (1, ""))
        self.assertIn("content changed", errors)
        self.assertEqual(binaryen.read_manifest(self.root), self.current)

    def test_missing_pinned_release_stops_update(self):
        errors = io.StringIO()
        with (
            patch.object(tool_versions, "ROOT", self.root),
            patch.object(binaryen, "fetch_json", side_effect=[release(future(self.current)), URLError("not found")]),
            patch.object(tool_versions, "candidate_manifest") as candidate,
            contextlib.redirect_stderr(errors),
        ):
            result = tool_versions.main(["--update"])

        self.assertEqual(result, 1)
        self.assertIn("not found", errors.getvalue())
        candidate.assert_not_called()
        self.assertEqual(binaryen.read_manifest(self.root), self.current)

    def test_downgrade_is_rejected(self):
        result, output, errors = self.execute("--update", release(future(self.current, 132)))

        self.assertEqual((result, output), (1, ""))
        self.assertIn("refusing downgrade", errors)
        self.assertEqual(binaryen.read_manifest(self.root), self.current)

    def test_explicit_update_changes_only_manifest(self):
        candidate = future(self.current)
        sibling = self.path.parent / "untouched"
        sibling.write_bytes(b"same")
        with patch.object(tool_versions, "candidate_manifest", return_value=candidate):
            result, output, errors = self.execute("--update", release(candidate))

        self.assertEqual((result, errors), (0, ""))
        self.assertIn("133 -> 134", output)
        self.assertEqual(binaryen.read_manifest(self.root), candidate)
        self.assertEqual(sibling.read_bytes(), b"same")
        self.assertEqual(sorted(item.name for item in self.path.parent.iterdir()), ["binaryen.json", "untouched"])

    def test_same_version_update_does_not_redownload(self):
        with patch.object(tool_versions, "candidate_manifest") as candidate:
            result, _, errors = self.execute("--update")

        self.assertEqual((result, errors), (0, ""))
        candidate.assert_not_called()

    def test_atomic_update_rejects_concurrent_pin_change(self):
        changed = future(self.current, 135)
        write_manifest(self.root, changed)

        with self.assertRaisesRegex(ValueError, "pin changed"):
            tool_versions.update_manifest(self.root, self.current, future(self.current))

        self.assertEqual(binaryen.read_manifest(self.root), changed)
        self.assertEqual(list(self.path.parent.iterdir()), [self.path])

    def test_atomic_update_rejects_downgrade(self):
        before = self.path.read_bytes()

        with self.assertRaisesRegex(ValueError, "refusing downgrade"):
            tool_versions.update_manifest(self.root, self.current, future(self.current, 132))

        self.assertEqual(self.path.read_bytes(), before)

    def test_download_failure_preserves_existing_manifest(self):
        before = self.path.read_bytes()
        with patch.object(tool_versions, "candidate_manifest", side_effect=ValueError("archive digest mismatch")):
            result, output, errors = self.execute("--update", release(future(self.current)))

        self.assertEqual((result, output), (1, ""))
        self.assertIn("archive digest mismatch", errors)
        self.assertEqual(self.path.read_bytes(), before)

    def test_candidate_discovers_every_host_before_update(self):
        latest = release(future(self.current))
        def fake_download(version, record, destination):
            destination.write_bytes(b"authenticated at boundary")
        def fake_unpack(archive, version, record, destination, *, discover):
            self.assertTrue(discover)
            return [{"path": item["path"], "size": 123, "sha256": "a" * 64} for item in record["files"]]
        with (
            patch.object(binaryen, "download_archive", side_effect=fake_download) as download,
            patch.object(binaryen, "unpack_optimizer", side_effect=fake_unpack),
        ):
            candidate = tool_versions.candidate_manifest(self.current, latest)

        self.assertEqual(download.call_count, 5)
        self.assertEqual(candidate["version"], 134)
        self.assertEqual(set(candidate["hosts"]), set(binaryen.HOSTS))
        self.assertEqual(len(candidate["hosts"]["aarch64-apple-darwin"]["files"]), 2)


if __name__ == "__main__":
    unittest.main()
