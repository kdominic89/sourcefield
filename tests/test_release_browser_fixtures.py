"""Keep mandatory icon coverage isolated from the legacy source fixtures."""

import json
import tempfile
import tomllib
import unittest
from pathlib import Path
from typing import Any
from xml.etree import ElementTree

# Bootstrap uninstalled tooling so discovery and direct execution share module identities.
from support import ROOT

from release_browser_fixtures import (
    ICON_KEYS,
    fixture_compositions,
    icon_fixture,
    publication_fixture,
    release_snapshot_fixture,
    require_layout_evidence,
)


class IconFixtureTests(unittest.TestCase):
    """Exercise copied configurations and fail closed on unsupported fixture inputs."""

    def test_three_compositions_cover_builtins_and_custom_without_source_changes(self):
        sources = [
            ROOT / "config/profile.toml",
            ROOT / "config/organization-profile.toml",
            ROOT / "examples/multi-organization.toml",
        ]
        originals = {source: source.read_bytes() for source in sources}
        originals.update({source: source.read_bytes() for source in [
            ROOT / "examples/organization.toml",
            ROOT / "examples/second-organization.toml",
        ]})

        with tempfile.TemporaryDirectory() as temporary:
            copies = [icon_fixture(source, Path(temporary) / str(index) / source.name)
                      for index, source in enumerate(sources)]
            configurations = [tomllib.loads(copy.read_text()) for copy in copies]
            manifests = [tomllib.loads((copies[2].parent / item["path"]).read_text())
                         for item in configurations[2]["imports"]]

            for source, content in originals.items():
                self.assertEqual(source.read_bytes(), content)

            for config in configurations[:2] + manifests:
                self.assertEqual(tuple(project["icon"] for project in config["projects"][:3]), ICON_KEYS)

            for copy in copies:
                shapes = ElementTree.parse(copy.parent / "icons/browser-probe.svg").getroot()
                self.assertEqual(shapes.get("data-radius"), "64")
                self.assertEqual([shape.tag.rpartition("}")[2] for shape in shapes],
                                 ["rect", "circle", "ellipse", "path"])

            self.assertEqual(len(manifests), 2)
            self.assertEqual(configurations[2]["imports"], tomllib.loads(originals[sources[2]].decode())["imports"])
            self.assertEqual([project["size"] for project in configurations[0]["projects"]],
                             [project["size"] for project in
                              tomllib.loads(originals[sources[0]].decode())["projects"]])

    def test_release_matrix_keeps_legacy_and_requires_both_layouts_for_both_variants(self) -> None:
        expected = {"personal", "organization", "multiple-organizations", "personal-compact",
                    "personal-detailed", "organization-compact", "organization-detailed"}

        actual = fixture_compositions(ROOT)

        self.assertEqual({name for name, _, _ in actual}, expected)
        self.assertEqual(len(actual), 7)

    def test_new_layouts_include_layered_hub_curve_badges_and_mixed_inventory(self) -> None:
        sources = [ROOT / "config/profile.toml", ROOT / "config/organization-profile.toml"]
        originals = {source: source.read_bytes() for source in sources}

        with tempfile.TemporaryDirectory() as temporary:
            for source in sources:
                for layout in ["compact", "detailed"]:
                    with self.subTest(source=source.name, layout=layout):
                        target = Path(temporary) / source.stem / layout / "profile.toml"

                        publication_fixture(source, target, layout)
                        config = tomllib.loads(target.read_text())

                        self.assertEqual(config["presentation"]["publication_layout"], layout)
                        owner = config.get("owner") or config["owners"][0]
                        self.assertEqual(owner["icon"], "browser-hub")
                        hub = ElementTree.parse(target.parent / "icons/browser-hub.svg").getroot()
                        self.assertEqual(len(hub), 2)
                        slots = [slot for place in config["layout"]["hubs"] for slot in place["slots"]]
                        self.assertEqual(len([slot for slot in slots if "curve" in slot]), 1)
                        machines = [machine.get("icon") for machine in config["presentation"].get("hardware", [])]
                        self.assertIn(machines, [[], ["server", None, None]])
                        family = self.family(config)
                        planned = [item["id"] for item in family["known"] if item.get("planned")]
                        self.assertEqual(len(planned), 1)
                        self.assertGreater(len(family["known"]), 2)
                        self.assertEqual(len(family["badges"]), 2)
                        self.assertEqual(family["badges"][1]["package"], planned[0])
                        self.assertEqual(tuple(project["icon"] for project in config["projects"][:3]), ICON_KEYS)

            for source, original in originals.items():
                self.assertEqual(source.read_bytes(), original)

    def test_compact_fixture_exercises_a_version_before_a_second_icon(self) -> None:
        """Exercise wide digits and punctuation next to an actual provider target."""
        with tempfile.TemporaryDirectory() as temporary:
            # Arrange
            target = Path(temporary) / "profile.toml"

            # Act
            publication_fixture(ROOT / "config/profile.toml", target, "compact")

            # Assert
            config = tomllib.loads(target.read_text(encoding="utf-8"))
            badges = self.family(config)["badges"]
            self.assertEqual(badges[0]["label"], "MySQL 8.0.36 (2024-01-16)")
            self.assertEqual(badges[1]["icon"], "browser-hub")

    def test_compact_organization_places_an_inset_icon_after_the_version(self) -> None:
        """Exercise a neighbor without a full-layer hit circle in the real browser gate."""
        with tempfile.TemporaryDirectory() as temporary:
            # Arrange
            target = Path(temporary) / "organization-profile.toml"

            # Act
            publication_fixture(ROOT / "config/organization-profile.toml", target, "compact")

            # Assert
            config = tomllib.loads(target.read_text(encoding="utf-8"))
            badges = self.family(config)["badges"]
            self.assertEqual(badges[1]["icon"], "builtin:database-safe")

    def test_release_snapshots_cover_both_layouts_and_profiles_without_inventing_packages(self) -> None:
        cases = [(name, layout) for name in ["profile.toml", "organization-profile.toml"]
                 for layout in ["compact", "detailed"]]

        for name, layout in cases:
            with self.subTest(profile=name, layout=layout), tempfile.TemporaryDirectory() as temporary:
                target = Path(temporary)
                config = publication_fixture(ROOT / "config" / name, target / name, layout)

                snapshot = release_snapshot_fixture(ROOT / "config/offline-snapshot.json", config,
                                                    target / "snapshot.json")

                data = json.loads(snapshot.read_text())
                lines = list(data["release_lines"].values())
                self.assertEqual([[line["major"] for line in family] for family in lines], [[10, 9], [10]])
                self.assertEqual(set(lines[0][1]["versions"].values()), {"9.0.0-rc.10"})
                self.assertEqual(lines[1][0]["frameworks"], [8, 9, 10])
                observed = {package["id"].lower() for package in data["packages"]}
                self.assertTrue(all(set(line["versions"]) <= observed for family in lines for line in family))
                families = [project["packages"] for project in tomllib.loads(config.read_text())["projects"]
                            if "packages" in project]
                self.assertEqual([family["release_lines"] for family in families], [True, True, False])

    def test_release_snapshot_rejects_an_unverified_package_owner(self) -> None:
        with tempfile.TemporaryDirectory() as temporary:
            target = Path(temporary)
            config = publication_fixture(ROOT / "config/profile.toml", target / "profile.toml", "compact")
            snapshot = json.loads((ROOT / "config/offline-snapshot.json").read_text())
            snapshot["packages"][0]["owner"] = "other-owner"
            source = target / "source.json"
            source.write_text(json.dumps(snapshot))

            with self.assertRaisesRegex(ValueError, "verified owner"):
                release_snapshot_fixture(source, config, target / "snapshot.json")

            self.assertFalse((target / "snapshot.json").exists())

    def test_unknown_publication_layout_is_rejected_before_writing(self) -> None:
        with tempfile.TemporaryDirectory() as temporary:
            target = Path(temporary) / "profile.toml"

            with self.assertRaisesRegex(ValueError, "compact or detailed"):
                publication_fixture(ROOT / "config/profile.toml", target, "expanded")

            self.assertFalse(target.exists())

    @staticmethod
    def family(config: dict[str, Any]) -> dict[str, Any]:
        """Return the first package group, which carries the added cases."""
        return next(project["packages"] for project in config["projects"] if "packages" in project)

    @staticmethod
    def layout_report() -> dict[str, Any]:
        """Return independent evidence so each failure changes just one condition."""
        return {"passed": True, "checks": {
            "icons": {"fullLayers": {"count": 1}},
            "publications": {"layout": "detailed", "families": 1, "planned": 1, "packages": 2},
            "field": {"connections": {"authoredCurves": 1}},
        }}

    def test_browser_layout_evidence_requires_the_declared_layout(self) -> None:
        report = self.layout_report()

        with self.assertRaisesRegex(AssertionError, "required publication layout"):
            require_layout_evidence(report, "compact")

    def test_browser_layout_evidence_requires_all_feature_checks(self) -> None:
        for key, message in [("icons", "layered hub"), ("publications", "publication layout"),
                             ("field", "authored curve")]:
            with self.subTest(missing=key):
                report = self.layout_report()
                del report["checks"][key]

                with self.assertRaisesRegex(AssertionError, message):
                    require_layout_evidence(report, "detailed")

    def test_detailed_evidence_requires_mixed_inventory(self) -> None:
        for field in ["planned", "packages"]:
            with self.subTest(empty=field):
                report = self.layout_report()
                report["checks"]["publications"][field] = 0

                with self.assertRaisesRegex(AssertionError, "mixed published"):
                    require_layout_evidence(report, "detailed")

    def test_compact_evidence_requires_a_measured_pair(self) -> None:
        """A wrapped fixture cannot exercise a neighboring icon on the same row."""
        # Arrange
        report = self.layout_report()
        report["checks"]["publications"].update(layout="compact", summaries=1, badgePairs=0)

        # Act / Assert
        with self.assertRaisesRegex(AssertionError, "adjacent badges"):
            require_layout_evidence(report, "compact")

    def release_report(self, layout: str) -> dict[str, Any]:
        """Build independent evidence for the two release families in either adaptive layout."""
        report = self.layout_report()
        report["checks"]["publications"].update(
            layout=layout, families=2, summaries=2, badgePairs=1, releaseFrameworks=3,
            releaseHeaders=2 if layout == "compact" else 0,
            releaseLines={"multiRelease": 1, "multiTarget": 1, "plannedRows": 2, "badges": 2, "rows": 3},
        )

        return report

    def test_complete_release_evidence_passes(self) -> None:
        """Both layouts require one framework measurement per release row."""
        for layout in ("compact", "detailed"):
            with self.subTest(layout=layout):
                report = self.release_report(layout)

                result = require_layout_evidence(report, layout)

                self.assertIsNone(result)

    def test_release_evidence_requires_each_layout_feature(self) -> None:
        """Removing any required release shape or layout feature must fail the gate."""
        for layout, extra in (("compact", "badges"), ("detailed", "plannedRows")):
            for field in ("multiRelease", "multiTarget", extra):
                with self.subTest(layout=layout, field=field):
                    report = self.release_report(layout)
                    del report["checks"]["publications"]["releaseLines"][field]

                    with self.assertRaisesRegex(AssertionError, "release"):
                        require_layout_evidence(report, layout)

    def test_release_framework_evidence_requires_all_rows(self) -> None:
        """Reject absent, empty and partial measurements in both layouts."""
        for layout in ("compact", "detailed"):
            for count in (None, 0, 2):
                with self.subTest(layout=layout, count=count):
                    report = self.release_report(layout)
                    publication = report["checks"]["publications"]

                    if count is None:
                        del publication["releaseFrameworks"]
                    else:
                        publication["releaseFrameworks"] = count

                    with self.assertRaisesRegex(AssertionError, "release framework"):
                        require_layout_evidence(report, layout)

    def test_compact_release_evidence_requires_both_header_measurements(self) -> None:
        """One successful header measurement cannot stand in for the second family."""
        report = self.release_report("compact")
        report["checks"]["publications"]["releaseHeaders"] = 1

        with self.assertRaisesRegex(AssertionError, "release title/count"):
            require_layout_evidence(report, "compact")

    def test_detailed_evidence_requires_measured_summaries(self) -> None:
        """A nominal detailed layout must exercise the rendered summary bounds."""
        # Arrange
        report = self.layout_report()

        # Act / Assert
        with self.assertRaisesRegex(AssertionError, "summary"):
            require_layout_evidence(report, "detailed")

    def test_ci_and_release_share_the_required_fixture_gate(self) -> None:
        validation = (ROOT / ".github/workflows/validate.yml").read_text()
        release = (ROOT / ".github/workflows/release.yml").read_text()

        profiles = validation.split("        profile:\n", 1)[1].split("    runs-on:", 1)[0].replace("- ", "").split()

        self.assertEqual(profiles, ["provider", *(name for name, _, _ in fixture_compositions(ROOT))])
        self.assertIn("scripts/release_browser_fixtures.py --binary", validation)
        self.assertIn("uses: ./.github/workflows/validate.yml", release)

    def test_import_escape_is_rejected_before_reading_outside_fixture(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            source = root / "profile.toml"
            source.write_text('[[imports]]\nid="outside"\npath="../outside.toml"\n')

            with self.assertRaisesRegex(ValueError, "must stay beside"):
                icon_fixture(source, root / "copy/profile.toml")

            self.assertFalse((root / "copy").exists())

    def test_remote_import_is_rejected_without_fetching(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            source = root / "profile.toml"
            source.write_text('[[imports]]\nrepository="example-labs/.github"\npath="organization.toml"\n')

            with self.assertRaisesRegex(ValueError, "require local"):
                icon_fixture(source, root / "copy/profile.toml")

            self.assertFalse((root / "copy").exists())

    def test_missing_fixture_projects_fails_instead_of_skipping_icons(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            source = root / "profile.toml"
            source.write_text("schema_version = 3\n")

            with self.assertRaisesRegex(ValueError, "requires three projects"):
                icon_fixture(source, root / "copy/profile.toml")

            self.assertFalse((root / "copy").exists())


if __name__ == "__main__":
    unittest.main()
