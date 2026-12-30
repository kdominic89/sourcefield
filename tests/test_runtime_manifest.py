"""Verify deterministic runtime identities and bounded manifest inputs."""

from __future__ import annotations

import json
import re
import shutil
import tempfile
import unittest
from pathlib import Path

# Bootstrap uninstalled tooling so discovery and direct execution share module identities.
from support import ROOT

from sourcefield_tools import runtime as MANIFEST


class RuntimeManifestTests(unittest.TestCase):
    """Use synthetic source trees; no native binary or real account data is required."""

    def setUp(self) -> None:
        """Create every declared source and browser asset in an isolated root."""
        self.temporary = tempfile.TemporaryDirectory(prefix="sourcefield-manifest-")
        self.addCleanup(self.temporary.cleanup)
        self.root = Path(self.temporary.name)
        for name in MANIFEST.SOURCE_INPUTS:
            path = self.root / name
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_text(f"fixture: {name}\n", encoding="ascii")

        (self.root / "Cargo.toml").write_text('[workspace.package]\nversion = "0.1.0"\n', encoding="ascii")

    def test_complete_local_manifest_is_deterministic(self) -> None:
        """A local build uses honest unreleased provenance and all required file digests."""
        first = MANIFEST.create_manifest(self.root)
        second = MANIFEST.create_manifest(self.root)

        self.assertEqual(first, second)
        self.assertEqual(first["source_revision"], "unreleased")
        self.assertEqual(first["generator_version"], "0.1.0")
        self.assertEqual(set(first["files"]), set(MANIFEST.RUNTIME_FILES))
        self.assertEqual(len(first["source_fingerprint"]), 64)
        self.assertTrue(json.dumps(first).isascii())

    def test_fingerprint_does_not_depend_on_checkout_path(self) -> None:
        """Relocation preserves source identity across release matrix runners."""
        other = self.root / "other-checkout"
        for name in MANIFEST.SOURCE_INPUTS:
            destination = other / name
            destination.parent.mkdir(parents=True, exist_ok=True)
            shutil.copyfile(self.root / name, destination)

        original = MANIFEST.source_fingerprint(self.root)
        relocated = MANIFEST.source_fingerprint(other)

        self.assertEqual(original, relocated)

    def test_source_change_changes_fingerprint(self) -> None:
        """A modified module cannot retain an older runtime source identity."""
        before = MANIFEST.source_fingerprint(self.root)
        source = self.root / "runtime/scene.js"

        source.write_text("changed scene", encoding="ascii")
        after = MANIFEST.source_fingerprint(self.root)

        self.assertNotEqual(before, after)

    def test_rust_and_python_inputs_have_identical_order(self) -> None:
        """Both implementations hash the same authored paths in the same sequence."""
        root = ROOT
        source = (root / "crates/sourcefield-cli/build.rs").read_text(encoding="ascii")
        declaration = source.split("const INPUTS: &[&str] = &[", 1)[1].split("];", 1)[0]

        rust_inputs = tuple(re.findall(r'"([^"]+)"', declaration))

        self.assertEqual(rust_inputs, MANIFEST.SOURCE_INPUTS)

    def test_every_module_of_the_page_is_part_of_the_bundle(self) -> None:
        """A new import cannot be published without its file."""
        names = {path.name for path in (ROOT / "runtime").iterdir() if path.suffix in {".js", ".css", ".html", ".svg"}}
        sources = [(ROOT / "runtime" / name).read_text(encoding="ascii") for name in names if name.endswith(".js")]

        imports = {name for source in sources for name in re.findall(r"^import .* from '\./(.+)';$", source, re.MULTILINE)}

        self.assertLessEqual(names, set(MANIFEST.RUNTIME_FILES))
        self.assertLessEqual(imports, names)

    @unittest.skipUnless(hasattr(Path, "symlink_to"), "symlink support required")
    def test_symlinked_source_is_rejected(self) -> None:
        """A source link cannot substitute unchecked code into a trusted identity."""
        source = self.root / "scripts/runtime_manifest.py"
        original = self.root / "original.py"
        source.rename(original)
        try:
            source.symlink_to(original)
        except OSError as error:
            self.skipTest(f"symlink creation unavailable: {error}")

        with self.assertRaisesRegex(ValueError, "symlink"):
            MANIFEST.source_fingerprint(self.root)

    def test_full_release_revision_is_preserved(self) -> None:
        """Release manifests retain the explicit full immutable source commit."""
        revision = "a" * 40

        result = MANIFEST.create_manifest(self.root, revision)

        self.assertEqual(result["source_revision"], revision)

    def test_short_revision_is_rejected(self) -> None:
        """Human-friendly abbreviated commits cannot become provenance claims."""
        with self.assertRaisesRegex(ValueError, "full commit SHA"):
            MANIFEST.create_manifest(self.root, "abc123")

    def test_missing_module_is_rejected(self) -> None:
        """A manifest cannot describe a partial bundle."""
        (self.root / "runtime/scene.js").unlink()

        with self.assertRaisesRegex(ValueError, "regular file"):
            MANIFEST.create_manifest(self.root)

    def test_traversal_input_is_rejected(self) -> None:
        """Even direct helper calls cannot escape the explicitly selected bundle."""
        with self.assertRaisesRegex(ValueError, "within the bundle"):
            MANIFEST.read_regular(self.root, "../outside")

    def test_oversized_input_is_rejected(self) -> None:
        """Sparse huge files are rejected before their contents are allocated."""
        with (self.root / "runtime/app.js").open("wb") as handle:
            handle.truncate(MANIFEST.MAX_FILE_BYTES + 1)

        with self.assertRaisesRegex(ValueError, "16 MiB"):
            MANIFEST.create_manifest(self.root)

    @unittest.skipUnless(hasattr(Path, "symlink_to"), "symlink support required")
    def test_symlinked_bundle_directory_is_rejected(self) -> None:
        """Reject directory symlinks as well as final-component file links."""
        runtime = self.root / "runtime"
        runtime.rename(self.root / "actual-runtime")
        try:
            runtime.symlink_to("actual-runtime", target_is_directory=True)
        except OSError as error:
            self.skipTest(f"symlink creation unavailable: {error}")

        with self.assertRaisesRegex(ValueError, "symlink"):
            MANIFEST.create_manifest(self.root)


if __name__ == "__main__":
    unittest.main()
