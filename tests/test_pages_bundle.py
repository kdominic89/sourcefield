"""Exercise completeness and integrity checks against isolated Pages trees."""

import json
import tempfile
import unittest
from pathlib import Path

# Bootstrap uninstalled tooling so discovery and direct execution share module identities.
from support import ROOT

import validate_artifact as validator
from sourcefield_tools.artifacts import digest_file
from sourcefield_tools.runtime import RUNTIME_FILES


class PagesBundleTests(unittest.TestCase):
    """Check that the public site carries all runtime and presentation bytes."""

    def setUp(self) -> None:
        """Create a small self-consistent consumer with all generated file names."""
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.root = Path(temporary.name).resolve()
        self.docs = self.root / "docs"
        self.manifest = self.docs / "runtime-manifest.json"
        files = (
            "README.md",
            "config/profile.toml",
            "assets/profile-state.json",
            "docs/profile-state.json",
            *(f"{folder}/{name}" for name in validator.SVG_FILES for folder in ("assets", "docs")),
            *(f"docs/{name}" for name in RUNTIME_FILES),
        )

        for name in files:
            path = self.root / name
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_bytes(b"fixture")

        (self.docs / "index.html").write_bytes((ROOT / "runtime/index.html").read_bytes())
        self.hashes = {name: digest_file(self.docs / name) for name in RUNTIME_FILES}
        self.write_manifest()

    def write_manifest(self) -> None:
        """Publish the fixture's current runtime hash inventory."""
        data = {"schema_version": 1, "files": self.hashes}
        self.manifest.write_text(json.dumps(data), encoding="ascii")

    def test_complete_runtime_is_accepted(self) -> None:
        """A complete generated bundle must work with a relocated docs directory."""
        target = self.root / "pages"
        self.docs.rename(target)

        warning = validator.validate_runtime(True, target)

        self.assertIsNone(warning)

    def test_missing_dark_svg_fails(self) -> None:
        """A missing dark asset cannot silently fall back to another theme."""
        (self.docs / "sourcefield.dark.svg").unlink()

        with self.assertRaisesRegex(AssertionError, r"missing required.*sourcefield\.dark\.svg"):
            validator.require_files(self.root)

    def test_missing_light_svg_fails(self) -> None:
        """A missing light asset cannot silently fall back to another theme."""
        (self.docs / "sourcefield.light.svg").unlink()

        with self.assertRaisesRegex(AssertionError, r"missing required.*sourcefield\.light\.svg"):
            validator.require_files(self.root)

    def test_mismatched_pages_svg_fails(self) -> None:
        """The checked README copy must match the served Pages bytes."""
        (self.docs / "sourcefield.static.svg").write_bytes(b"other")

        with self.assertRaisesRegex(AssertionError, r"differ.*sourcefield\.static\.svg"):
            validator.require_files(self.root)

    def test_missing_module_fails(self) -> None:
        """The page cannot start without every module that it imports."""
        (self.docs / "scene.js").unlink()

        with self.assertRaisesRegex(AssertionError, r"missing required.*scene\.js"):
            validator.validate_runtime(True, self.docs)

    def test_missing_manifest_fails(self) -> None:
        """The file list is mandatory when the caller asks for it."""
        self.manifest.unlink()

        with self.assertRaisesRegex(AssertionError, r"missing required.*runtime-manifest"):
            validator.validate_runtime(True, self.docs)

    def test_incomplete_inventory_fails(self) -> None:
        """A missing entry cannot exempt a required asset from verification."""
        del self.hashes["app.css"]
        self.write_manifest()

        with self.assertRaisesRegex(AssertionError, "inventory"):
            validator.validate_runtime(True, self.docs)

    def test_mismatched_runtime_fails(self) -> None:
        """A changed module cannot keep the identity of the released one."""
        (self.docs / "scene.js").write_bytes(b"other")

        with self.assertRaisesRegex(AssertionError, r"digest.*scene\.js"):
            validator.validate_runtime(True, self.docs)

    def test_present_manifest_is_always_checked(self) -> None:
        """A missing module in a published bundle is a failure even in preview mode."""
        (self.docs / "scene.js").unlink()

        with self.assertRaisesRegex(AssertionError, r"missing required.*scene\.js"):
            validator.validate_runtime(False, self.docs)

    def test_linked_module_is_rejected(self) -> None:
        """Matching digests cannot authorize a dependency outside the site."""
        module = self.docs / "scene.js"
        outside = self.root / "other.js"
        module.rename(outside)
        module.symlink_to(outside)

        with self.assertRaisesRegex(AssertionError, "symlink"):
            validator.validate_runtime(True, self.docs)

    def test_absent_optional_manifest_warns(self) -> None:
        """Support local previews, but say that their digests were not checked."""
        self.manifest.unlink()

        warning = validator.validate_runtime(False, self.docs)

        self.assertIn("manifest is absent", warning or "")


if __name__ == "__main__":
    unittest.main()
