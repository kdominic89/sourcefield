"""Exercise build publication boundaries without trusting installed packaging tools."""

import hashlib
import io
import json
import os
import subprocess
import sys
import tempfile
import unittest
from contextlib import contextmanager
from pathlib import Path, PureWindowsPath
from unittest.mock import patch

# Bootstrap uninstalled tooling so discovery and direct execution share module identities.
import support

import build_wasm


class CargoArtifactTests(unittest.TestCase):
    """Cargo's explicit target and artifact protocol must survive configured defaults."""

    def setUp(self):
        """Create one artifact and a process double with actual protocol bytes."""
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.root = Path(temporary.name)
        self.wasm = self.root / "custom-target/sourcefield_wasm.wasm"
        self.wasm.parent.mkdir()
        self.wasm.write_bytes(build_wasm.WASM_HEADER)

    def process(self, messages, code=0):
        """Model only the streamed process methods consumed by the build boundary."""
        class Process:
            stdout = io.BytesIO(b"".join(json.dumps(value).encode() + b"\n" for value in messages))
            returncode = code

            def wait(self):
                return self.returncode

            def poll(self):
                return self.returncode

        return Process()

    def message(self):
        """Return a cdylib artifact with the Cargo-selected custom output path."""
        return {"reason": "compiler-artifact", "target": {"name": "sourcefield_wasm", "crate_types": ["cdylib"]},
                "filenames": [str(self.wasm)]}

    def test_explicit_wasm_target_and_locked_release_override_native_environment(self):
        # Arrange
        process = self.process([self.message()])
        with patch.dict(os.environ, {"CARGO_BUILD_TARGET": "aarch64-apple-darwin"}), \
                patch.object(build_wasm.subprocess, "Popen", return_value=process) as spawn:
            # Act
            artifact = build_wasm.cargo_artifact(self.root, "sourcefield-wasm", "wasm32-unknown-unknown", offline=True)

        # Assert
        self.assertEqual(artifact, self.wasm)
        command = spawn.call_args.args[0]
        self.assertEqual(command[command.index("--target") + 1], "wasm32-unknown-unknown")
        self.assertIn("--locked", command)
        self.assertIn("--release", command)
        self.assertIn("--offline", command)

    def test_rustc_host_probe_ignores_loader_overrides(self) -> None:
        """Protect the host probe before selecting a platform-specific optimizer."""
        # Arrange
        response = subprocess.CompletedProcess(["rustc", "-vV"], 0, stdout="host: x86_64-unknown-linux-gnu")
        with patch.dict(os.environ, {"DYLD_FRAMEWORK_PATH": "override"}), \
                patch.object(build_wasm.subprocess, "run", return_value=response) as probe:

            # Act
            host = build_wasm.host_target(self.root)

        # Assert
        self.assertEqual(host, "x86_64-unknown-linux-gnu")
        self.assertIsNone(probe.call_args.kwargs["env"].get("DYLD_FRAMEWORK_PATH"))

    def test_cargo_keeps_build_settings_without_loader_overrides(self) -> None:
        """Keep ordinary Cargo configuration available to the isolated process."""
        # Arrange
        process = self.process([self.message()])
        with patch.dict(os.environ, {"LD_AUDIT": "override", "CARGO_TARGET_DIR": "target"}), \
                patch.object(build_wasm.subprocess, "Popen", return_value=process) as spawn:

            # Act
            build_wasm.cargo_artifact(self.root, "sourcefield-wasm", "wasm32-unknown-unknown", offline=True)

        # Assert
        environment = spawn.call_args.kwargs["env"]
        self.assertIsNone(environment.get("LD_AUDIT"))
        self.assertEqual(environment["CARGO_TARGET_DIR"], "target")

    def test_duplicate_artifacts_are_rejected(self):
        # Act / Assert
        with (
            patch.object(build_wasm.subprocess, "Popen", return_value=self.process([self.message()] * 2)),
            self.assertRaisesRegex(ValueError, "exactly one"),
        ):
            build_wasm.cargo_artifact(self.root, "sourcefield-wasm", "wasm32-unknown-unknown", offline=False)

    def test_failed_compiler_cannot_reuse_reported_artifact(self):
        # Act / Assert
        with (
            patch.object(build_wasm.subprocess, "Popen", return_value=self.process([self.message()], code=9)),
            self.assertRaises(subprocess.CalledProcessError),
        ):
            build_wasm.cargo_artifact(self.root, "sourcefield-wasm", "wasm32-unknown-unknown", offline=False)

    def test_native_adapter_uses_the_explicit_host_artifact(self):
        # Arrange
        message = {"reason": "compiler-artifact", "target": {"name": "sourcefield-wasm-build"},
                   "executable": str(self.wasm)}
        with patch.object(build_wasm.subprocess, "Popen", return_value=self.process([message])) as spawn:
            # Act
            result = build_wasm.cargo_artifact(
                self.root, "sourcefield-wasm-build", "aarch64-apple-darwin", offline=False
            )

        # Assert
        self.assertEqual(result, self.wasm)
        command = spawn.call_args.args[0]
        self.assertEqual(command[command.index("--target") + 1], "aarch64-apple-darwin")


class BuildPublicationTests(unittest.TestCase):
    """Every failed producer stage must invalidate stale success provenance."""

    def setUp(self):
        """Prepare old output and deterministic producer doubles, never external tools."""
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.root = Path(temporary.name).resolve()
        # Mock results and command checks must share the host's native path spelling.
        tools = self.root / "build tools"
        self.input_wasm = tools / "input.wasm"
        self.bindings = tools / "adapter"
        self.cached_optimizer = tools / "cache/wasm-opt"
        self.private_optimizer = tools / "private/wasm-opt"

        (self.root / "Cargo.lock").write_text("locked", encoding="ascii")
        (self.root / "runtime/pkg").mkdir(parents=True)
        self.manifest = self.root / "runtime/runtime-manifest.json"
        self.manifest.write_text("old manifest", encoding="ascii")
        (self.root / "runtime/pkg/sourcefield_wasm.js").write_text("old module", encoding="ascii")
        self.calls = []

    def producer(self, command, **kwargs):
        """Write only the same named stage outputs as real binding generation and optimization."""
        self.calls.append(command)
        if command[0] == str(self.bindings):
            output = Path(command[2])
            for name in ("sourcefield_wasm.js", "sourcefield_wasm.d.ts", "sourcefield_wasm_bg.wasm.d.ts"):
                (output / name).write_text("export {};", encoding="ascii")

            (output / "sourcefield_wasm_bg.wasm").write_bytes(build_wasm.WASM_HEADER)
        elif command[0] == str(self.private_optimizer):
            Path(command[command.index("-o") + 1]).write_bytes(build_wasm.WASM_HEADER + b"optimized")
        else:
            raise AssertionError(f"unexpected build tool: {command[0]}")

    @contextmanager
    def dependencies(self, producer=None, snapshot=None):
        """Patch external boundaries while retaining real staging, validation and publication."""
        with patch.object(build_wasm, "read_manifest", return_value={"optimizer_flags": ["-O"]}), \
                patch.object(build_wasm, "host_target", return_value="aarch64-apple-darwin"), \
                patch.object(build_wasm, "ensure_optimizer", return_value=self.cached_optimizer) as optimizer, \
                patch.object(build_wasm, "cargo_artifact", side_effect=[self.input_wasm, self.bindings]), \
                patch.object(build_wasm.subprocess, "run", side_effect=producer or self.producer), \
                patch.object(build_wasm, "source_fingerprint", return_value="new"), \
                patch.object(build_wasm, "snapshot_optimizer", side_effect=snapshot,
                             return_value=self.private_optimizer), \
                patch.object(build_wasm, "create_manifest", return_value={"source_fingerprint": "new"}) as manifest:
            yield optimizer, manifest

    def test_producers_ignore_loader_overrides_without_changing_parent(self) -> None:
        """Both native tools must run with bounded workers and no external loader controls."""
        # Arrange
        overrides = dict.fromkeys((
            "LD_PRELOAD", "LD_LIBRARY_PATH", "LD_AUDIT", "LD_DEBUG_OUTPUT",
            "DYLD_LIBRARY_PATH", "DYLD_INSERT_LIBRARIES", "DYLD_FALLBACK_LIBRARY_PATH",
            "DYLD_FRAMEWORK_PATH", "DYLD_FALLBACK_FRAMEWORK_PATH", "DYLD_VERSIONED_LIBRARY_PATH",
        ), "override")

        environments = []

        def observe(command: list[str], *, env: dict[str, str], **kwargs: object) -> None:
            """Record only test settings so an assertion cannot log the caller's environment."""
            environments.append((overrides.keys() & env.keys(), env["RAYON_NUM_THREADS"], env["BINARYEN_CORES"]))
            self.producer(command, env=env, **kwargs)

        with patch.dict(os.environ, overrides), self.dependencies(producer=observe):

            # Act
            build_wasm.build(self.root, offline=True)

            # Assert
            self.assertEqual(environments, [(set(), "1", "1"), (set(), "1", "1")])
            self.assertEqual(os.environ["LD_AUDIT"], "override")

    def test_success_publishes_fresh_pair_before_manifest(self):
        # Arrange
        with self.dependencies() as (optimizer, manifest):
            # Act
            build_wasm.build(self.root, offline=True)

        # Assert
        self.assertEqual(json.loads(self.manifest.read_text()), {"source_fingerprint": "new"})
        self.assertEqual((self.root / "runtime/pkg/sourcefield_wasm_bg.wasm").read_bytes(),
                         build_wasm.WASM_HEADER + b"optimized")
        self.assertEqual(self.calls[1][0], str(self.private_optimizer))
        self.assertTrue(optimizer.call_args.kwargs["offline"])
        manifest.assert_called_once()
        self.assertTrue((self.root / "build/.wasm-build.lock").is_file())

    def test_binding_failure_removes_old_manifest_and_preserves_old_module(self):
        # Arrange
        error = subprocess.CalledProcessError(1, "adapter")

        # Act / Assert
        with (
            self.dependencies(producer=lambda *args, **kwargs: (_ for _ in ()).throw(error)) as (_, manifest),
            self.assertRaises(subprocess.CalledProcessError),
        ):
            build_wasm.build(self.root)

        self.assertFalse(self.manifest.exists())
        self.assertEqual((self.root / "runtime/pkg/sourcefield_wasm.js").read_text(), "old module")
        manifest.assert_not_called()

    def test_optimizer_failure_cannot_publish_bindings(self):
        # Arrange
        def producer(command, **kwargs):
            if command[0] == str(self.private_optimizer):
                raise subprocess.CalledProcessError(2, command)

            self.producer(command, **kwargs)

        # Act / Assert
        with (
            self.dependencies(producer) as (_, manifest),
            self.assertRaises(subprocess.CalledProcessError),
        ):
            build_wasm.build(self.root)

        self.assertFalse(self.manifest.exists())
        self.assertEqual((self.root / "runtime/pkg/sourcefield_wasm.js").read_text(), "old module")
        manifest.assert_not_called()

    def test_missing_optimizer_output_cannot_publish_stale_wasm(self):
        # Arrange
        def producer(command, **kwargs):
            if command[0] == str(self.bindings):
                self.producer(command, **kwargs)
            else:
                self.assertEqual(command[0], str(self.private_optimizer))
                self.calls.append(command)

        # Act / Assert
        with (
            self.dependencies(producer) as (_, manifest),
            self.assertRaisesRegex(ValueError, "build file must be regular"),
        ):
            build_wasm.build(self.root)

        self.assertEqual([command[0] for command in self.calls],
                         [str(self.bindings), str(self.private_optimizer)])
        self.assertFalse(self.manifest.exists())
        manifest.assert_not_called()

    def test_changed_producer_inputs_cannot_receive_fresh_provenance(self):
        # Act / Assert
        with (
            self.dependencies() as (_, manifest),
            patch.object(build_wasm, "source_fingerprint", side_effect=["old", "changed"]),
            self.assertRaisesRegex(ValueError, "producer inputs changed"),
        ):
            build_wasm.build(self.root)

        self.assertFalse(self.manifest.exists())
        self.assertEqual((self.root / "runtime/pkg/sourcefield_wasm.js").read_text(), "old module")
        manifest.assert_not_called()

    def test_cache_replaced_during_compilation_cannot_execute(self):
        # Arrange
        cache = self.root.resolve() / "build/cache/bin/wasm-opt"
        cache.parent.mkdir(parents=True)
        approved = b"approved optimizer"
        cache.write_bytes(approved)
        policy = json.loads((support.ROOT / "tools/binaryen.json").read_text())
        host = "x86_64-unknown-linux-gnu"
        policy["hosts"][host]["files"] = [{"path": "bin/wasm-opt", "size": len(approved),
                                         "sha256": hashlib.sha256(approved).hexdigest()}]

        def compile_stage(root, package, target, *, offline):
            if package == "sourcefield-wasm":
                cache.write_bytes(b"replaced optimizer")

            return self.input_wasm if package == "sourcefield-wasm" else self.bindings

        # Act / Assert
        with (
            self.dependencies(snapshot=build_wasm.snapshot_optimizer) as (_, manifest),
            patch.object(build_wasm, "read_manifest", return_value=policy),
            patch.object(build_wasm, "host_target", return_value=host),
            patch.object(build_wasm, "ensure_optimizer", return_value=cache),
            patch.object(build_wasm, "cargo_artifact", side_effect=compile_stage),
            self.assertRaisesRegex(ValueError, "size|SHA-256"),
        ):
            build_wasm.build(self.root)

        self.assertEqual([call[0] for call in self.calls], [str(self.bindings)])
        self.assertFalse(self.manifest.exists())
        manifest.assert_not_called()

    def windows_tool_paths(self):
        """Exercise drive letters, spaces and exe suffixes while staging stays native."""
        root = PureWindowsPath("C:/sourcefield build")
        self.input_wasm = root / "input.wasm"
        self.bindings = root / "adapter.exe"
        self.cached_optimizer = root / "cache/wasm-opt.exe"
        self.private_optimizer = root / "private/wasm-opt.exe"

    def test_windows_executable_paths_publish_the_fresh_pair(self):
        # Arrange
        self.windows_tool_paths()
        with self.dependencies() as (_, manifest):
            # Act
            build_wasm.build(self.root)

        # Assert
        self.assertEqual([command[0] for command in self.calls],
                         [str(self.bindings), str(self.private_optimizer)])
        self.assertEqual(self.calls[0][1], str(self.input_wasm))
        self.assertEqual((self.root / "runtime/pkg/sourcefield_wasm_bg.wasm").read_bytes(),
                         build_wasm.WASM_HEADER + b"optimized")
        self.assertEqual(json.loads(self.manifest.read_text()), {"source_fingerprint": "new"})
        manifest.assert_called_once()

    def test_windows_optimizer_failure_preserves_the_old_module(self):
        # Arrange
        self.windows_tool_paths()

        def producer(command, **kwargs):
            if command[0] == str(self.private_optimizer):
                raise subprocess.CalledProcessError(2, command)

            self.producer(command, **kwargs)

        # Act
        with (
            self.dependencies(producer),
            self.assertRaises(subprocess.CalledProcessError) as raised,
        ):
            build_wasm.build(self.root)

        # Assert
        self.assertEqual(raised.exception.cmd[0], str(self.private_optimizer))
        self.assertEqual(raised.exception.returncode, 2)
        self.assertFalse(self.manifest.exists())
        self.assertEqual((self.root / "runtime/pkg/sourcefield_wasm.js").read_text(), "old module")

    def test_unknown_build_tool_is_rejected_without_optimizer_output(self):
        # Arrange
        output = self.root / "unexpected.wasm"
        command = [str(self.root / "unknown.exe"), "-o", str(output)]

        # Act
        with self.assertRaisesRegex(AssertionError, "unexpected build tool"):
            self.producer(command)

        # Assert
        self.assertFalse(output.exists())

    def test_missing_lock_does_not_start_tool_provisioning(self):
        # Arrange
        (self.root / "Cargo.lock").unlink()

        # Act / Assert
        with (
            patch.object(build_wasm, "ensure_optimizer") as optimizer,
            self.assertRaisesRegex(ValueError, "Cargo.lock"),
        ):
            build_wasm.build(self.root)

        self.assertFalse(self.manifest.exists())
        optimizer.assert_not_called()

    def test_interrupted_writer_releases_the_kernel_lock(self) -> None:
        """A hard exit bypasses Python cleanup and must still release the build slot."""
        child = (
            "from pathlib import Path\n"
            "import build_wasm, os, sys\n"
            "with build_wasm.build_lock(Path(sys.argv[1])):\n"
            "    os._exit(23)\n"
        )

        process = subprocess.run(
            [sys.executable, "-B", "-c", child, str(self.root)],
            cwd=support.SCRIPTS,
            check=False,
            timeout=10,
        )

        with build_wasm.build_lock(self.root):
            self.assertEqual(process.returncode, 23)

    def test_symlink_lock_is_rejected(self) -> None:
        """Refuse substituted lock targets before opening a file for writing."""
        target = self.root / "protected"
        target.write_bytes(b"original")
        lock = self.root / "build/.wasm-build.lock"
        lock.parent.mkdir(exist_ok=True)
        lock.symlink_to(target)

        with self.assertRaisesRegex(ValueError, "symlink"), build_wasm.build_lock(self.root):
            self.fail("must not enter with a linked lock")

        self.assertEqual(target.read_bytes(), b"original")

    def test_concurrent_publication_is_rejected(self):
        # Act / Assert
        with (
            build_wasm.build_lock(self.root),
            self.assertRaises(FileExistsError),
            build_wasm.build_lock(self.root),
        ):
            self.fail("must not enter a concurrent build")


if __name__ == "__main__":
    unittest.main()
