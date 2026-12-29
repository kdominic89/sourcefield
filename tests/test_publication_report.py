"""Verify the synthetic publisher and catalog checks without publishing evidence."""

import json
import subprocess
import unittest
from unittest.mock import patch

from support import ROOT

import publication_report as producer


class ReportTests(unittest.TestCase):
    """No CLI failure, ambiguous output or wrong identity can create evidence."""

    def setUp(self):
        """Use public fixture values only."""
        self.extension = {
            "publisher": {"publisherName": "example"},
            "flags": 260,
            "extensionName": "ink",
            "versions": [
                {"version": "2.0.0", "flags": 1, "targetPlatform": "win32-x64"},
                {"version": "1.0.0", "flags": 1, "targetPlatform": "darwin-arm64"},
            ],
        }
        self.environment = {
            "GITHUB_REPOSITORY": "example/ink",
            "GITHUB_REPOSITORY_ID": "42",
            "GITHUB_SHA": "a" * 40,
            "GITHUB_REF": "refs/heads/main",
            "GITHUB_WORKFLOW_REF": "example/ink/.github/workflows/check.yml@refs/heads/main",
        }

    def test_public_projection_and_refresh_binding(self):
        """Retain exact listings and bind the report to this run."""
        # Arrange
        self.extension["shortDescription"] = "excluded"
        with (
            patch.dict(producer.os.environ, self.environment),
            patch.object(producer, "read", return_value=json.dumps(self.extension)) as command,
        ):
            # Act
            report = producer.produce("vscode-marketplace", "example.ink", "a" * 24)

        # Assert
        command.assert_called_once_with("vsce", "show", "example.ink", "--json")
        self.assertEqual(report["versions"][1]["target"], "darwin-arm64")
        self.assertEqual(report["repository_id"], 42)
        self.assertEqual(report["refresh_id"], "a" * 24)
        self.assertNotIn("excluded", json.dumps(report))

    def test_hidden_or_unpublished_listing(self):
        """A syntactically valid public response can contain an ineligible listing."""
        # Arrange
        self.extension["flags"] = "validated, public, unpublished"
        read = patch.object(producer, "read", return_value=json.dumps(self.extension))

        # Act
        with read, self.assertRaises(ValueError) as failure:
            producer.marketplace("example.ink")

        # Assert
        self.assertNotIn("example", str(failure.exception))

    def test_wrong_publisher(self):
        """The extension leaf alone cannot identify its publisher."""
        # Arrange
        read = patch.object(producer, "read", return_value=json.dumps(self.extension))

        # Act
        with read, self.assertRaises(ValueError) as failure:
            producer.marketplace("other.ink")

        # Assert
        self.assertNotIn("example", str(failure.exception))

    def test_failed_producer(self):
        """Never convert command failure into a fresh report."""
        # Arrange
        error = subprocess.CalledProcessError(1, ["vsce"])
        read = patch.object(producer, "read", side_effect=error)

        # Act
        with (
            patch.dict(producer.os.environ, self.environment),
            read,
            self.assertRaises(subprocess.CalledProcessError) as failure,
        ):
            producer.produce("vscode-marketplace", "example.ink", "a" * 24)

        # Assert
        self.assertIs(failure.exception, error)

    def test_community_check_updates_authorized_catalog_first(self):
        """Check tool order, source identity and exact ID handling on the Windows path."""
        # Arrange
        source = {
            "Name": "winget",
            "Identifier": "Microsoft.Winget.Source_8wekyb3d8bbwe",
            "Type": "Microsoft.PreIndexed.Package",
            "Arg": producer.SOURCE,
        }
        responses = [json.dumps(source), "Done", "Found App [Example.App]\nVersion\n-------\n1.0"]
        read = patch.object(producer, "read", side_effect=responses)

        # Act
        with patch.object(producer.os, "name", "nt"), read as command:
            versions = producer.winget("Example.App")

        # Assert
        self.assertEqual(versions, [{"version": "1.0", "target": "", "prerelease": False}])
        self.assertEqual(command.call_args_list[1].args[1:3], ("source", "update"))
        self.assertEqual(
            command.call_args_list[2].args,
            (
                "winget",
                "show",
                "--source",
                "winget",
                "--id",
                "Example.App",
                "--exact",
                "--versions",
                "--disable-interactivity",
            ),
        )

    def test_foreign_catalog_is_never_queried(self):
        """A renamed source can still point at an unrelated feed."""
        # Arrange
        read = patch.object(producer, "read", return_value='{"Name":"winget","Arg":"https://example.invalid"}')

        # Act
        with patch.object(producer.os, "name", "nt"), read as command, self.assertRaises(ValueError):
            producer.winget("Example.App")

        # Assert
        command.assert_called_once_with("winget", "source", "export", "winget")

    def test_community_versions(self):
        """Keep exact, independently selectable catalog versions."""
        # Arrange
        text = "Found App [Example.App]\r\nVersion\r\n-------\r\n2.0\r\n1.0\r\n"

        # Act
        result = producer.catalog_versions(text, "Example.App")

        # Assert
        self.assertEqual([row["version"] for row in result], ["2.0", "1.0"])

    def test_ambiguous_or_foreign_catalog(self):
        """Reject foreign IDs, incomplete tables and changed output shapes."""
        # Arrange
        table = "Found App [Example.App]\nVersion\n-------\n2.0"
        inputs = [table.replace(".App]", ".App2]"), table + "\n" + table, "2.0", table.replace("Version", "Unknown")]

        # Act
        with self.subTest("catalog"):
            for text in inputs:
                with self.assertRaises(ValueError) as failure:
                    producer.catalog_versions(text, "Example.App")

        # Assert
        self.assertEqual(str(failure.exception), "unrecognized publication evidence")

    def test_inactive_producer_template(self):
        """The exact file being attested must be the one published."""
        # Arrange
        template = ROOT / "scripts/publication-report.yml"

        # Act
        workflow = template.read_text(encoding="ascii")

        # Assert
        self.assertIn("vars.REPORT_AUTHORIZED == 'true'", workflow)
        self.assertIn("subject-path: ${{ runner.temp }}/report.json", workflow)
        self.assertIn('ReadAllBytes("$env:RUNNER_TEMP/report.json")', workflow)
