"""Verify verification gates and authoritative toolchain dependency consumers."""

import json
import os
import subprocess
import tempfile
import unittest
from pathlib import Path

# Bootstrap uninstalled tooling so discovery and direct execution share module identities.
from support import ROOT


class VerificationGateTests(unittest.TestCase):
    """Missing tools or a missing lockfile must fail rather than silently skip checks."""

    def test_missing_tool_is_a_failure(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            (root / "scripts").mkdir()
            original = ROOT / "scripts/verify.sh"
            (root / "scripts/verify.sh").write_text(original.read_text())
            tools = root / "bin"
            tools.mkdir()
            # dirname is needed to locate the script, before tool checks begin.
            (tools / "dirname").symlink_to("/usr/bin/dirname")

            result = subprocess.run(
                ["/bin/bash", str(root / "scripts/verify.sh")],
                env={**os.environ, "PATH": str(tools)},
                capture_output=True,
                text=True,
                check=False,
            )

            self.assertNotEqual(result.returncode, 0)
            self.assertIn(
                "Required verification tool is missing: python3", result.stderr
            )

    def test_missing_lockfile_is_a_failure(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            (root / "scripts").mkdir()
            original = ROOT / "scripts/verify.sh"
            (root / "scripts/verify.sh").write_text(original.read_text())
            tools = root / "bin"
            tools.mkdir()
            (tools / "dirname").symlink_to("/usr/bin/dirname")
            for name in ("python3", "node", "cargo", "rustc"):
                (tools / name).symlink_to("/usr/bin/true")

            result = subprocess.run(
                ["/bin/bash", str(root / "scripts/verify.sh")],
                env={**os.environ, "PATH": str(tools)},
                capture_output=True,
                text=True,
                check=False,
            )

            self.assertNotEqual(result.returncode, 0)
            self.assertIn("The committed Cargo.lock is required", result.stderr)
            self.assertFalse((root / "Cargo.lock").exists())


class ToolAuthorityTests(unittest.TestCase):
    """Verify exact authored dependencies and every local/CI pin consumer."""

    def test_browser_manifest_and_lock_agree_on_exact_dependency_closure(self):
        manifest = json.loads((ROOT / "tools/browser/package.json").read_text(encoding="ascii"))
        lock = json.loads((ROOT / "tools/browser/package-lock.json").read_text(encoding="ascii"))

        packages = lock["packages"]

        self.assertEqual(set(manifest["devDependencies"]), {"playwright"})
        self.assertRegex(manifest["devDependencies"]["playwright"],
                         r"^(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)$")
        self.assertEqual(packages[""]["devDependencies"], manifest["devDependencies"])
        self.assertEqual(set(packages), {"", "node_modules/playwright", "node_modules/playwright-core"})
        self.assertEqual(lock["lockfileVersion"], 3)
        self.assertEqual(packages["node_modules/playwright"]["dependencies"],
                         {"playwright-core": manifest["devDependencies"]["playwright"]})
        for name in ("playwright", "playwright-core"):
            entry = packages[f"node_modules/{name}"]
            self.assertEqual(entry["version"], manifest["devDependencies"]["playwright"])
            self.assertEqual(entry["resolved"], f"https://registry.npmjs.org/{name}/-/{name}-{entry['version']}.tgz")
            self.assertRegex(entry["integrity"], r"^sha512-[A-Za-z0-9+/]{86}==$" )

    def test_workflows_bind_the_runtime_before_they_use_it(self):
        # Arrange
        steps = {
            "validate.yml": "bash scripts/verify.sh",
            "release.yml": "scripts/release_package.py --target browser",
        }

        for name, consumer in steps.items():
            with self.subTest(workflow=name):
                # Act
                source = (ROOT / ".github/workflows" / name).read_text(encoding="ascii")

                # Assert
                self.assertLess(source.index("python3 scripts/runtime_manifest.py"), source.index(consumer))

    def test_dependabot_covers_authored_tools(self):
        """Check each independent tool location in the repository maintenance configuration."""
        # Arrange
        path = ROOT / ".github/dependabot.yml"

        # Act
        source = path.read_text(encoding="ascii")

        # Assert
        self.assertIn("package-ecosystem: npm\n    directory: /tools/browser", source)
        self.assertIn("package-ecosystem: npm\n    directory: /tools/publication-proof", source)
        self.assertIn("package-ecosystem: rust-toolchain\n    directory: /", source)


if __name__ == "__main__":
    unittest.main()
