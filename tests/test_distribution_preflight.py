"""Reject invalid release files before any network call.

Why Python: These tests exercise the production archive and publication tools with synthetic inputs.
"""

import json
import tempfile
import unittest
import zipfile
from pathlib import Path
from unittest.mock import patch

# Bootstrap uninstalled tooling so discovery and direct execution share module identities.
from support.releases import make_assets, published_state
from support.transports import installation_transport

import bootstrap_release
import release_manifest
import release_package
import release_publish
from sourcefield_tools import release, release_archives
from sourcefield_tools.artifacts import digest_file


class ReleasePreflightTests(unittest.TestCase):
    """Use complete real archive sets to exercise assembly and draft publication independently."""

    def setUp(self) -> None:
        """Create a fresh six-target release for each isolated mutation."""
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        root = Path(temporary.name)
        self.directory = root / "assets"
        self.lock = make_assets(root)
        self.archive = self.directory / self.lock["assets"]["browser"]["name"]
        self.sidecar = self.archive.with_suffix(".zip.sha256")

    def assert_rejected_before_publication(self, diagnostic: str) -> None:
        """Check that local candidate errors abort before even the first provenance lookup."""
        # Arrange
        with (
            patch.dict("os.environ", {"SOURCEFIELD_IMMUTABLE_RELEASES": "true"}),
            patch.object(release_publish.subprocess, "run") as run,
        ):
            # Act
            with self.assertRaisesRegex(ValueError, diagnostic):
                release_publish.publish(
                    self.directory, self.lock["repository"], self.lock["source_commit"], self.lock["release"]
                )

            # Assert
            run.assert_not_called()

    def assert_rejected_before_assembly(self, diagnostic: str) -> None:
        """Ensure no candidate metadata is written for invalid incoming artifacts."""
        # Arrange
        outputs = (self.directory / "sourcefield.lock.json", self.directory / "SHA256SUMS")
        for path in outputs:
            path.unlink()

        # Act
        with self.assertRaisesRegex(ValueError, diagnostic):
            release_manifest.manifest(self.directory, self.lock["source_commit"], self.lock["release"])

        # Assert
        self.assertFalse(any(path.exists() for path in outputs))

    def replace_payload(self, target: str, changes: dict[str, bytes | None]) -> None:
        """Alter an otherwise genuine test ZIP and recompute all candidate checksums."""
        asset = self.lock["assets"][target]
        archive = self.directory / asset["name"]
        with zipfile.ZipFile(archive) as original:
            files = {name: original.read(name) for name in original.namelist()}

        with zipfile.ZipFile(archive, "w") as modified:
            for name, payload in (files | changes).items():
                if payload is not None:
                    modified.writestr(name, payload)

        digest = digest_file(archive)
        archive.with_suffix(".zip.sha256").write_text(f"{digest}  {archive.name}\n", encoding="ascii")
        asset["sha256"] = digest
        lock_path = self.directory / "sourcefield.lock.json"
        lock_path.write_text(json.dumps(self.lock), encoding="ascii")
        (self.directory / "SHA256SUMS").write_bytes(release_archives.checksum_summary(self.lock, lock_path))

    def test_assembly_rejects_metadata_only_native_archive(self) -> None:
        """A valid release identity and checksum cannot substitute for an executable."""
        self.replace_payload("x86_64-unknown-linux-gnu", {"sourcefield": None})

        self.assert_rejected_before_assembly("missing release member: sourcefield")

    def test_assembly_rejects_missing_metadata_with_targeted_error(self) -> None:
        """Report an incomplete release instead of exposing a ZIP lookup error."""
        self.replace_payload("browser", {"release-metadata.json": None})

        self.assert_rejected_before_assembly("missing release member: release-metadata.json")

    def test_assembly_rejects_empty_metadata_before_json_decoding(self) -> None:
        """A missing metadata payload should identify the archive member that needs repair."""
        self.replace_payload("browser", {"release-metadata.json": b""})

        self.assert_rejected_before_assembly("empty release member: release-metadata.json")

    def test_assembly_rejects_wrong_windows_executable_name(self) -> None:
        """The Windows executable must include its platform extension."""
        self.replace_payload("x86_64-pc-windows-msvc", {"sourcefield.exe": None, "sourcefield": b"binary"})

        self.assert_rejected_before_assembly("missing release member: sourcefield.exe")

    def test_publication_rejects_empty_native_executable(self) -> None:
        """Do not publish placeholder executables with valid signed identities."""
        self.replace_payload("aarch64-apple-darwin", {"sourcefield": b""})

        self.assert_rejected_before_publication("empty release member: sourcefield")

    def test_publication_rejects_missing_runtime_manifest(self) -> None:
        """The browser payload includes the provenance document alongside runtime files."""
        self.replace_payload("browser", {"runtime/runtime-manifest.json": None})

        self.assert_rejected_before_publication("missing release member: runtime/runtime-manifest.json")

    def test_publication_rejects_empty_browser_file(self) -> None:
        """Reject an empty WebAssembly module even if every expected name exists."""
        self.replace_payload("browser", {"runtime/pkg/sourcefield_wasm_bg.wasm": b""})

        self.assert_rejected_before_publication("empty release member: runtime/pkg/sourcefield_wasm_bg.wasm")

    def test_assembly_rejects_unexpected_runtime_file(self) -> None:
        """No incidental file can be installed from the browser bundle."""
        self.replace_payload("browser", {"runtime/extra.js": b"extra"})

        self.assert_rejected_before_assembly("unexpected release member: runtime/extra.js")

    def test_publication_rejects_extra_native_member(self) -> None:
        """The upload path independently enforces the exact native file set."""
        self.replace_payload("x86_64-unknown-linux-gnu", {"sourcefield.exe": b"extra"})

        self.assert_rejected_before_publication("unexpected release member: sourcefield.exe")

    def test_installer_rejects_unexpected_payload_before_running_the_binary(self) -> None:
        """A matching release pin cannot authorize unexpected archive members."""
        # Arrange
        root = self.directory.parent
        self.replace_payload("browser", {"runtime/extra.js": b"extra"})
        with patch.object(bootstrap_release.subprocess, "run", side_effect=installation_transport(root)) as run:
            # Act
            with self.assertRaisesRegex(ValueError, "unexpected release member: runtime/extra.js"):
                bootstrap_release.install(self.lock, root / "installed", "x86_64-unknown-linux-gnu")

            # Assert
            self.assertFalse((root / "installed").exists())
            self.assertFalse(any("--version" in call.args[0] for call in run.call_args_list))

    def test_packaging_refuses_an_empty_executable(self) -> None:
        """A missing build must fail before packaging any candidate."""
        # Arrange
        root = self.directory.parent
        binary = root / "empty"
        binary.touch()

        # Act
        with self.assertRaisesRegex(ValueError, "empty release member: sourcefield"):
            release_package.package(
                root, root / "output", "x86_64-unknown-linux-gnu", "a" * 40, "v1.2.3", binary
            )

        # Assert
        self.assertFalse((root / "output").exists())

    def test_assembly_rejects_large_compressed_archive(self) -> None:
        """Bound the physical ZIP file independently of its uncompressed payload."""
        with patch.object(release, "MAX_ARCHIVE_BYTES", self.archive.stat().st_size - 1):
            self.assert_rejected_before_assembly("archive exceeds compressed size limit")

    def test_publication_rechecks_compressed_size(self) -> None:
        """Refuse an archive above the transfer limit even when its digest is valid."""
        with patch.object(release, "MAX_ARCHIVE_BYTES", self.archive.stat().st_size - 1):
            self.assert_rejected_before_publication("archive exceeds compressed size limit")

    def test_assembly_rejects_too_many_members(self) -> None:
        """Apply the consumer entry limit during assembly."""
        with patch.object(release_archives, "MAX_MEMBERS", 2):
            self.assert_rejected_before_assembly("extraction resource limits")

    def test_publication_rechecks_member_count(self) -> None:
        """Apply the consumer entry limit again before creating a draft."""
        with patch.object(release_archives, "MAX_MEMBERS", 2):
            self.assert_rejected_before_publication("extraction resource limits")

    def test_assembly_rejects_excessive_expansion(self) -> None:
        """Use real compression so only the uncompressed data exceeds the limit."""
        with zipfile.ZipFile(self.archive, "a", compression=zipfile.ZIP_DEFLATED) as bundle:
            bundle.writestr("payload", bytes(65536))

        self.sidecar.write_text(f"{digest_file(self.archive)}  {self.archive.name}\n", encoding="ascii")
        with patch.object(release, "MAX_ARCHIVE_BYTES", 32768):
            self.assert_rejected_before_assembly("extraction resource limits")

    def test_publication_rejects_excessive_expansion_even_with_a_matching_pin(self) -> None:
        """Simulate a mutated local candidate with internally consistent checksums."""
        with zipfile.ZipFile(self.archive, "a", compression=zipfile.ZIP_DEFLATED) as bundle:
            bundle.writestr("payload", bytes(65536))

        digest = digest_file(self.archive)
        self.sidecar.write_text(f"{digest}  {self.archive.name}\n", encoding="ascii")
        self.lock["assets"]["browser"]["sha256"] = digest
        lock_path = self.directory / "sourcefield.lock.json"
        lock_path.write_text(json.dumps(self.lock), encoding="ascii")
        (self.directory / "SHA256SUMS").write_bytes(release_archives.checksum_summary(self.lock, lock_path))

        with patch.object(release, "MAX_ARCHIVE_BYTES", 32768):
            self.assert_rejected_before_publication("extraction resource limits")

    def test_assembly_rejects_an_extra_archive(self) -> None:
        """A new build artifact needs a declared target before joining the matrix."""
        (self.directory / "additional.zip").write_bytes(b"unexpected archive")

        self.assert_rejected_before_assembly("incomplete or unexpected")

    def test_assembly_checks_sidecars_before_writing_lock(self) -> None:
        """Do not bless an incorrect checksum downloaded from a build job."""
        self.sidecar.write_text("invalid\n", encoding="ascii")

        self.assert_rejected_before_assembly("checksum mismatch")

    def test_publication_rejects_wrong_sidecar_name_for_valid_digest(self) -> None:
        """Bind a checksum to the exact archive it names."""
        self.sidecar.write_text(f"{digest_file(self.archive)}  other.zip\n", encoding="ascii")

        self.assert_rejected_before_publication("checksum mismatch")

    def test_publication_rejects_missing_sidecar(self) -> None:
        """Never upload a partial candidate."""
        self.sidecar.unlink()

        self.assert_rejected_before_publication("incomplete or unexpected")

    def test_publication_rejects_extra_file(self) -> None:
        """Exclude files unrelated to the verified release."""
        (self.directory / "unexpected.txt").write_text("extra", encoding="ascii")

        self.assert_rejected_before_publication("incomplete or unexpected")

    def test_publication_rejects_non_file_entries(self) -> None:
        """A directory cannot be an upload candidate even when its name is expected."""
        self.sidecar.unlink()
        self.sidecar.mkdir()

        self.assert_rejected_before_publication("expected a regular release file")

    def test_publication_rejects_modified_summary(self) -> None:
        """Validate aggregate checksums as well as individual sidecars."""
        (self.directory / "SHA256SUMS").write_bytes(b"incorrect\n")

        self.assert_rejected_before_publication("checksum mismatch")

    def test_assembly_accepts_windows_checksum_line_endings(self) -> None:
        """Accept sidecars produced by release_package.py on Windows hosts."""
        # Arrange
        self.sidecar.write_bytes(f"{digest_file(self.archive)}  {self.archive.name}\r\n".encode("ascii"))

        # Act
        path = release_manifest.manifest(self.directory, self.lock["source_commit"], self.lock["release"])

        # Assert
        self.assertEqual(release.read_lock(path), self.lock)

    def test_upload_must_match_preflight_even_when_local_bytes_change(self) -> None:
        """A matching modified upload and local file cannot replace the original candidate."""
        # Arrange
        expected = release_archives.verified_candidate(self.directory, self.lock)
        self.sidecar.write_bytes(b"changed after preflight")
        uploaded = list(published_state(self.directory.parent)["assets"].values())

        # Act
        with self.assertRaisesRegex(ValueError, "complete verified candidate"):
            release_publish.verify_inventory(expected, {"assets": uploaded})

        # Assert
        self.assertNotEqual(expected[self.sidecar.name][0], self.sidecar.stat().st_size)

    def test_extraction_accepts_the_exact_member_limit(self) -> None:
        """All 256 files must be extracted when the independent size budget is respected."""
        # Arrange
        archive = self.directory.parent / "many.zip"
        destination = self.directory.parent / "output"
        with zipfile.ZipFile(archive, "w") as bundle:
            for index in range(256):
                bundle.writestr(str(index), str(index))

        # Act
        bootstrap_release.extract_archive(archive, destination)

        # Assert
        self.assertEqual(len(list(destination.iterdir())), 256)
        self.assertEqual((destination / "255").read_bytes(), b"255")

    def test_extraction_rejects_too_many_members_before_creating_directory(self) -> None:
        """Reject the same target at the installation boundary without leaving a partial tree."""
        # Arrange
        destination = self.directory.parent / "output"

        # Act
        with (
            patch.object(release_archives, "MAX_MEMBERS", 2),
            self.assertRaisesRegex(ValueError, "extraction resource limits"),
        ):
            bootstrap_release.extract_archive(self.archive, destination)

        # Assert
        self.assertFalse(destination.exists())
