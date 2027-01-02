"""Check public provider evidence against independently authored consumer artifacts."""

import base64
import hashlib
import json
import math
import re
import tomllib
import unittest
import xml.etree.ElementTree as ET
from pathlib import Path

from support import ROOT, temporary_workspace

import validate_artifact as validator
from sourcefield_tools import captures, history
from sourcefield_tools.distributions import validate_destination, validate_section_readme
from sourcefield_tools.observations import release_rank, validate_projection_inputs, validate_snapshot
from sourcefield_tools.timeline import validate_timeline


def section() -> dict:
    """Two tag selections of the same scoped package count as one member."""
    return {
        "id": "demo", "label": "Tools", "provider": "npm", "layout": "compact",
        "domain": "example", "count": 1,
        "rows": [{
            "name": "@example/lib", "label": "Lib", "group": "", "selector": selector, "version": version,
            "url": f"https://www.npmjs.com/package/@example/lib/v/{version}", "status": "live",
            "deprecated": False, "verified": False,
        } for selector, version in (("latest", "1.0.0"), ("next", "2.0.0"))],
    }


def state_fixture() -> dict:
    """A complete archive has graph metadata even when publication sections have no graph nodes."""
    return {
        "schema_version": 4, "sections": [section()], "stats": {"package_count": 1}, "semantic_hash": "A" * 16,
        "generated_at": "2026-01-01T00:00:00Z",
        "nodes": [{"id": "domain:example", "kind": "domain", "x": 20, "y": 20, "radius": 4}],
        "edges": [{"from": "domain:example", "to": "domain:example"}],
        "canvas": {"width": 1800, "height": 1200},
    }


def history_line(state: dict, **fields) -> dict:
    """Write a state in full, so that a test can also publish one that the generator would refuse."""
    collections = {"nodes", "edges", "packages", "activity", "sections"}
    entries = {name: value for name, value in state.items() if name not in collections | {"generated_at"}}
    for name in collections:
        entries |= {f"{name}/{index}": value for index, value in enumerate(state.get(name, []))}

    return {"at": state["generated_at"], "set": entries, "day": {}} | fields


def save_history(directory: Path, state: dict) -> None:
    """Record a legacy state and a new one in the same file."""
    previous = dict(state, schema_version=3, semantic_hash="B" * 16, generated_at="2025-12-31T00:00:00Z")
    previous["stats"] = {"package_count": 0}
    del previous["sections"]
    write_lines(directory, [history_line(previous, version=1), history_line(state)])


def write_lines(directory: Path, lines: list[dict]) -> None:
    """Publish the lines of a history file."""
    (directory / "history.jsonl").write_text("".join(json.dumps(line) + "\n" for line in lines))


class DistributionChecks(unittest.TestCase):
    """Check policy before consuming state or rendering links."""

    def test_explicit_config_version(self):
        """A profile with a new provider keeps it in the resolved view."""
        # Arrange
        with temporary_workspace() as root:
            config = root / "profile.toml"
            config.write_text(
                'schema_version = 3\n[profile]\norganization = "example"\n[readme]\nheight = 1680\n'
                '[[distributions]]\nid = "demo"\nprovider = "npm"\nlabel = "Tools"\n'
                'domain = "example"\nfamily = "demo"\n[[distributions.members]]\nname = "demo"\n'
            )

            # Act
            actual = validator.validate_config(root, config)

            # Assert
            self.assertEqual(actual["distributions"][0]["id"], "demo")

    def test_current_profile_uses_defaults(self):
        """The sole owner, the canvas width and the import source do not have to be written."""
        # Arrange
        with temporary_workspace() as root:
            config = root / "profile.toml"
            config.write_text(
                'schema_version = 3\n[profile]\norganization = "example-labs"\n[readme]\nheight = 1400\n'
                '[owner]\nid = "personal"\n[[imports]]\nrepository = "example-labs/.github"\n'
                '[[distributions]]\nid = "demo"\nprovider = "npm"\nlabel = "Tools"\nfamily = "demo"\n'
                '[[distributions.members]]\nname = "demo"\n'
            )

            # Act
            actual = validator.validate_config(root, config)

            # Assert
            self.assertEqual(actual["render"], {"width": 1800, "height": 1400})
            self.assertEqual(actual["distributions"][0]["domain"], "personal")
            self.assertEqual(actual["imports"], [{"id": "example-labs", "source": {
                "kind": "remote", "repository": "example-labs/.github", "ref": "main",
                "path": "config/organization.toml",
            }}])

    def test_earlier_formats_are_rejected(self):
        """Only the current format has the tables that the checks rely on."""
        for version in (1, 2, 4):
            with self.subTest(version=version), temporary_workspace() as root:
                # Arrange
                config = root / "profile.toml"
                config.write_text(f"schema_version = {version}\n[render]\nwidth = 1800\nheight = 1680\n")

                # Act
                with self.assertRaises(AssertionError) as caught:
                    validator.validate_config(root, config)

                # Assert
                self.assertIn("unsupported configuration format", str(caught.exception))

    def test_canonical_examples(self):
        """Share the exact expected browser destinations across independent readers."""
        # Arrange
        vectors = json.loads((ROOT / "tests/support/provider-links.json").read_bytes())

        # Act
        accepted = []
        for vector in vectors:
            try:
                # Supply the expected host so malformed Go names must fail on their own.
                url = vector["url"]
                if not url and vector["provider"] == "go-modules":
                    url = f"https://pkg.go.dev/{vector['name']}@{vector['version']}"

                validate_destination(vector["provider"], vector["name"], vector["version"], url)
            except AssertionError:
                accepted.append(False)
            else:
                accepted.append(True)

        # Assert
        self.assertEqual(accepted, [vector["url"] is not None for vector in vectors])
        self.assertEqual(len({vector["provider"] for vector in vectors if vector["url"]}), 18)

    def test_foreign_destinations(self):
        """Every independent provider reader must reject a valid-looking foreign host."""
        # Arrange
        vectors = json.loads((ROOT / "tests/support/provider-links.json").read_bytes())

        # Act
        accepted = []
        for vector in vectors:
            if vector["url"]:
                foreign = vector["url"].replace("https://", "https://example.org/", 1)
                try:
                    validate_destination(vector["provider"], vector["name"], vector["version"], foreign)
                except AssertionError:
                    continue

                accepted.append(vector["provider"])

        # Assert
        self.assertEqual(accepted, [])

    def test_release_count(self):
        """Two releases from one repository must not collapse into one package count."""
        # Arrange
        state = state_fixture()
        group = state["sections"][0]
        state["stats"]["package_count"] = 0
        group.update(provider="github-releases", count=2)
        for row in group["rows"]:
            row.update(name="example/demo", url=f'https://github.com/example/demo/releases/tag/{row["version"]}')

        # Act
        validator.validate_sections(state)

        # Assert
        self.assertEqual(group["count"], 2)

    def test_wrong_owner_type(self):
        """The GHCR identity includes its captured ownership classification."""
        # Arrange
        target = "https://github.com/orgs/example/packages/container/package/demo"

        # Act
        with self.assertRaises(AssertionError) as caught:
            validate_destination("ghcr", "example/demo", "stable", target, {"evidence": ["ghcr:users"]})

        # Assert
        self.assertIn("destination", str(caught.exception))

    def test_wrong_installer_commit(self):
        """A syntactically valid WinGet revision can still contradict the collector."""
        # Arrange
        target = f'https://github.com/microsoft/winget-pkgs/tree/{"a" * 40}/manifests/e/Example/Demo/1.0.0'

        # Act
        with self.assertRaises(AssertionError) as caught:
            validate_destination("winget", "Example.Demo", "1.0.0", target, {"revision": "b" * 40})

        # Assert
        self.assertIn("destination", str(caught.exception))

    def test_reject_link_swaps(self):
        """A valid public HTTPS link on the correct host can still describe the wrong release."""
        # Arrange
        state = state_fixture()
        first, second = state["sections"][0]["rows"]
        first["url"], second["url"] = second["url"], first["url"]

        # Act
        with self.assertRaises(AssertionError) as caught:
            validator.validate_sections(state)

        # Assert
        self.assertIn("destination", str(caught.exception))

    def test_member_count(self):
        """Converged channels cannot double count a member."""
        # Arrange
        state = state_fixture()
        state["sections"][0]["count"] = 2

        # Act
        with self.assertRaises(AssertionError) as caught:
            validator.validate_sections(state)

        # Assert
        self.assertIn("count", str(caught.exception))

    def test_optional_section_fields(self):
        """Project, summary and counters are admitted together and rejected one by one."""
        def state(change=lambda section: None) -> dict:
            value = state_fixture()
            value["nodes"].append({"id": "project:kit", "kind": "project", "domain": "example",
                                   "visibility": "public", "x": 20, "y": 20, "radius": 4})
            item = value["sections"][0]
            item["project"] = "kit"
            for row in item["rows"]:
                row["summary"] = "Shared base"

            item["rows"][0]["metrics"] = [{"kind": "downloads", "period": "last-week", "value": 3}]
            change(item)

            return value

        # Act
        validator.validate_sections(state())

        # Assert
        for name, change in {
            "unknown project": lambda item: item.update(project="absent"),
            "unknown field": lambda item: item.update(extra="x"),
            "empty summary": lambda item: [row.update(summary="") for row in item["rows"]],
            "conflicting summary": lambda item: item["rows"][0].update(summary="Other"),
            "empty counters": lambda item: item["rows"][0].update(metrics=[]),
            "boolean counter": lambda item: item["rows"][0]["metrics"][0].update(value=True),
            "missing period": lambda item: item["rows"][0]["metrics"][0].pop("period"),
        }.items():
            with self.subTest(name), self.assertRaises(AssertionError):
                validator.validate_sections(state(change))

    def test_connections(self):
        """Every authored role needs its edge, and every purpose needs an author."""
        # Arrange
        nodes = {"technology:sql", "project:kit", "package:Kit.Core"}
        config = {"projects": [{"id": "kit", "connections": [
            {"technology": "sql", "role": "targets", "purpose": "Server", "package": "kit.core"},
            {"technology": "sql", "role": "integrates"},
            {"technology": "sql", "role": "targets", "package": "Kit.Planned"},
        ]}]}
        edges = [
            {"from": "technology:sql", "to": "package:Kit.Core", "kind": "targets", "purpose": "Server"},
            {"from": "technology:sql", "to": "project:kit", "kind": "integrates"},
        ]

        # Act
        validator.validate_connections(config, edges, nodes)

        # Assert
        extra = {"from": "technology:sql", "to": "project:kit", "kind": "targets", "purpose": "Invented"}
        for name, changed in {
            "missing": edges[:1],
            "changed": [dict(edges[0], purpose="Other"), edges[1]],
            "invented": [*edges, extra],
            "repeated": [*edges, edges[0]],
        }.items():
            with self.subTest(name), self.assertRaises((AssertionError, SystemExit)):
                validator.validate_connections(config, changed, nodes)

    def test_technology_links(self):
        """A technology leads to the configured site or nowhere."""
        # Arrange
        config = {"technologies": [{"id": "rust", "url": "https://www.rust-lang.org/"}, {"id": "own"}]}
        nodes = [
            {"id": "technology:rust", "kind": "technology", "url": "https://www.rust-lang.org/"},
            {"id": "technology:own", "kind": "technology"},
        ]

        # Act
        validator.validate_technology_links(config, nodes)

        # Assert
        for name, changed in {
            "missing": [{"id": "technology:rust", "kind": "technology"}, nodes[1]],
            "changed": [dict(nodes[0], url="https://example.org/"), nodes[1]],
            "invented": [nodes[0], dict(nodes[1], url="https://example.org/")],
        }.items():
            with self.subTest(name), self.assertRaises((AssertionError, SystemExit)):
                validator.validate_technology_links(config, changed)

    def test_repositories(self):
        """Repositories repeat the configuration, stay outside the README image and name only their users."""
        # Arrange
        config = {"repositories": [
            {"id": "lint", "domain": "me", "repository": "me/lint", "summary": "Checks files", "icon": "lint",
             "image": "ghcr.io/me/lint", "used_by": ["app"]},
            {"id": "labs/spec", "domain": "labs", "repository": "labs/spec", "summary": "Checks text"},
        ]}
        nodes = [
            {"id": "repository:lint", "kind": "repository", "domain": "me", "url": "https://github.com/me/lint",
             "summary": "Checks files", "icon": "lint", "visibility": "public", "show_in_readme": False,
             "image": {"name": "ghcr.io/me/lint", "version": "1.4.0"}},
            {"id": "repository:labs/spec", "kind": "repository", "domain": "labs", "summary": "Checks text",
             "url": "https://github.com/labs/spec", "visibility": "public", "show_in_readme": False},
        ]
        edges = [{"from": "project:app", "to": "repository:lint", "kind": "uses"}]

        # Act
        validator.validate_repositories(config, nodes, edges)
        validator.validate_repositories({}, [], [])

        # Assert
        changes = {
            "missing": (nodes[:1], edges),
            "order": (nodes[::-1], edges),
            "summary": ([dict(nodes[0], summary="Other"), nodes[1]], edges),
            "link": ([dict(nodes[0], url="https://github.com/me/other"), nodes[1]], edges),
            "icon": ([dict(nodes[0], icon="other"), nodes[1]], edges),
            "image": ([nodes[0], dict(nodes[1], image={"name": "ghcr.io/labs/spec"})], edges),
            "version": ([dict(nodes[0], image={"name": "ghcr.io/me/lint", "version": "latest"}), nodes[1]], edges),
            "private": ([dict(nodes[0], visibility="private-abstract"), nodes[1]], edges),
            "readme": ([dict(nodes[0], show_in_readme=True), nodes[1]], edges),
            "no user": (nodes, []),
            "repeated user": (nodes, edges * 2),
            "invented user": (nodes, [*edges, {"from": "project:app", "to": "repository:labs/spec", "kind": "uses"}]),
        }
        for name, (changed, links) in changes.items():
            with self.subTest(name), self.assertRaises((AssertionError, SystemExit)):
                validator.validate_repositories(config, changed, links)

    def test_image_versions(self):
        """A snapshot names container images of one registry with complete versions."""
        # Arrange
        def snapshot(images):
            return {"schema_version": 1, "image_versions": images}

        # Act
        validate_snapshot(snapshot({"ghcr.io/me/lint": "1.4.0", "ghcr.io/me/group/lint": "v2.0.0"}))

        # Assert
        for images in ([], {"docker.io/me/lint": "1.4.0"}, {"ghcr.io/lint": "1.4.0"},
                       {"ghcr.io/me/lint:1": "1.4.0"}, {"ghcr.io/me/lint": "latest"}, {"ghcr.io/me/lint": None}):
            with self.subTest(images), self.assertRaises((AssertionError, SystemExit)):
                validate_snapshot(snapshot(images))

    def test_display_order(self):
        """The published order is the configured one and names only existing entries."""
        # Arrange
        ids = {"project:one", "project:two", "technology:rust"}
        order = {"projects": ["project:two", "project:one"], "release_lines": ["section:npm"]}

        # Act
        validator.validate_order(order, order, ids)
        validator.validate_order({}, {}, ids)

        # Assert
        for name, changed, expected in (
            ("missing", {}, order),
            ("changed", dict(order, projects=["project:one", "project:two"]), order),
            ("repeated", {"projects": ["project:one"] * 2}, {"projects": ["project:one"] * 2}),
            ("unknown", {"projects": ["project:absent"]}, {"projects": ["project:absent"]}),
        ):
            with self.subTest(name), self.assertRaises((AssertionError, SystemExit)):
                validator.validate_order(changed, expected, ids)

    def test_archived_links(self):
        """Archived technologies may lead to any public site, everything else only to its publication."""
        for kind, url, accepted in (
            ("technology", "https://en.cppreference.com/w/cpp", True),
            ("technology", "https://wikis.khronos.org/opengl/Core_Language_(GLSL)", True),
            ("technology", "http://example.org/", False),
            ("technology", "https://user@example.org/", False),
            ("technology", "javascript:alert(1)", False),
            ("project", "https://github.com/example/kit", True),
            ("project", "https://example.org/kit", False),
        ):
            with self.subTest(kind=kind, url=url):
                self.assertEqual(captures.safe_link({"kind": kind, "url": url}), accepted)

    def test_legacy_rejects_sections(self):
        """Version drift cannot conceal provider semantics inside a legacy readers' graph."""
        # Arrange
        state = dict(state_fixture(), schema_version=3)

        # Act
        with self.assertRaises(AssertionError) as caught:
            validator.validate_sections(state)

        # Assert
        self.assertIn("schema", str(caught.exception))

    def test_duplicate_keys(self):
        """Duplicate role names are ambiguous before digest or inventory comparison."""
        # Arrange
        with temporary_workspace() as root:
            path = root / "record.json"
            path.write_text('{"inputs":{"layout.json":1,"layout.json":2}}')

            # Act
            with self.assertRaises(AssertionError) as caught:
                validator.load_json(path)

            # Assert
            self.assertIn("duplicate", str(caught.exception))


class HistoryChecks(unittest.TestCase):
    """Every recorded state is restored and checked on its own."""

    def test_mixed_history(self):
        """Read both state schemas from one file."""
        with temporary_workspace() as directory:
            save_history(directory, state_fixture())

            validator.validate_history(directory)

            *states, _ = history.read_history(directory / "history.jsonl")
            self.assertEqual([state["schema_version"] for state in states], [3, 4])

    def test_shared_file(self):
        """Restore the same states and numbers as the generator and the browser."""
        shared = json.loads((ROOT / "tests/fixtures/history.json").read_text())

        def without_nulls(value):
            return ({key: item for key, item in value.items() if item is not None}
                    if isinstance(value, dict) else value)

        expected = [{key: [without_nulls(item) for item in value] if isinstance(value, list) else without_nulls(value)
                     for key, value in state.items() if value is not None} for state in shared["states"]]
        with temporary_workspace() as directory:
            path = directory / "history.jsonl"
            path.write_text(shared["text"])
            *states, timeline = history.read_history(path)
            self.assertEqual(states, expected)
            self.assertEqual(timeline, shared["timeline"])

            repeated = shared["text"].replace('"set":{', '"set":{"mode":"live",', 1)
            for case in [*shared["rejected"], {"name": "repeated entry", "text": repeated}]:
                with self.subTest(case["name"]):
                    path.write_text(case["text"])
                    with self.assertRaises((AssertionError, KeyError, ValueError)):
                        validator.validate_history(directory)

    def test_timeline(self):
        """Agree with the generator and the browser on every shared case."""
        for case in json.loads((ROOT / "tests/fixtures/timelines.json").read_text()):
            with self.subTest(case["name"]):
                if case["valid"]:
                    validate_timeline(case["timeline"])
                else:
                    with self.assertRaises((AssertionError, KeyError, ValueError)):
                        validate_timeline(case["timeline"])

    def test_maximum_size(self):
        """Read files as large as the generator writes."""
        source = (ROOT / "crates/sourcefield-core/src/constants.rs").read_text()
        factors = re.search(r"MAX_HISTORY_BYTES: u64 = ([\d *]+);", source).group(1).split("*")

        self.assertEqual(history.MAX_HISTORY_BYTES, math.prod(int(factor) for factor in factors))

    def test_day_without_numbers(self):
        """A state needs the record of its day, or the slider cannot offer it."""
        with temporary_workspace() as directory:
            line = history_line(state_fixture(), version=1)
            del line["day"]
            write_lines(directory, [line])

            with self.assertRaisesRegex(AssertionError, "no numbers for its day"):
                validator.validate_history(directory)

    def test_missing_file(self):
        """A history directory without its file is incomplete."""
        with temporary_workspace() as directory, self.assertRaises(AssertionError):
            validator.validate_history(directory)

    def test_destination(self):
        """Reject a forged link in an earlier state."""
        with temporary_workspace() as directory:
            state = state_fixture()
            state["sections"][0]["rows"][0]["url"] = "https://example.org"
            save_history(directory, state)

            with self.assertRaisesRegex(AssertionError, "destination"):
                validator.validate_history(directory)


def snapshot_fixture(authority: str = "f" * 64) -> dict:
    """Preserve historical observation time independently from the generated archive time."""
    return {
        "schema_version": 2, "fetched_at": "2026-01-02T11:59:59Z",
        "observations": [{
            "distribution": "demo", "name": "@example/lib", "selector": selector, "version": version,
            "status": "live", "observed_at": "2026-01-01T00:00:00Z", "authority": authority,
            "facts": {}, "verified": False,
        } for selector, version in (("latest", "1.0.0"), ("next", "2.0.0"))],
    }


def generation(root: Path) -> tuple:
    """Author a six-role fixture independently, including a distinct retained legacy capture."""
    path = root / "profile.toml"
    path.write_text(
        'schema_version = 3\n[[distributions]]\nid = "demo"\nprovider = "npm"\nlabel = "Tools"\n'
        'domain = "example"\nfamily = "demo"\n[[distributions.members]]\nname = "@example/lib"\n'
        'label = "Lib"\nselectors = ["latest", "next"]\n'
    )
    authored = tomllib.loads(path.read_text())
    binding = {
        "id": "demo", "domain": "example", "project": None, "family": "demo", "label": "Tools",
        "provider": "npm", "source": "public", "layout": "auto",
        "members": [{
            "name": "@example/lib", "label": "Lib", "selectors": ["latest", "next"], "group": "", "target": None,
            "planned": False, "report": None,
        }],
        "manifest": None, "enabled": True,
    }
    authority = hashlib.sha256(json.dumps(binding, separators=(",", ":")).encode()).hexdigest()
    config = {"schema_version": 2, "distributions": [binding]}
    state = dict(state_fixture(), mode="preview")
    roles = {
        "profile-state.json": state, "resolved-config.json": config, "layout.json": {},
        "import-capture.json": {"schema_version": 1, "imports": []},
        "source-snapshot.json": {"schema_version": 1}, "render-snapshot.json": snapshot_fixture(authority),
    }
    producer = {"generator_version": "0.3.0", "source_revision": "unreleased", "generator_fingerprint": "a" * 64}
    meta = dict(producer, mode="preview", semantic_hash=state["semantic_hash"], generated_at=state["generated_at"],
                node_count=1, edge_count=1)
    (root / "build-meta.json").write_text(json.dumps(meta))
    inputs = {}
    for name, value in roles.items():
        data = json.dumps(value).encode()
        (root / name).write_bytes(data)
        inputs[name] = hashlib.sha256(data).hexdigest()

    record = dict(producer, schema_version=3, inputs=inputs,
                  authored_config_sha256=hashlib.sha256(path.read_bytes()).hexdigest())
    (root / "generation-record.json").write_text(json.dumps(record))

    return path, authored, config, state, root, root


class CaptureChecks(unittest.TestCase):
    """Cover digest, authority and exclusivity independently of the capture timestamp."""

    def icon_capture(self, kind: str) -> tuple[dict, dict]:
        """Authored import and matching capture with one icon file."""
        manifest, icon = 'schema_version = 3\n[organization]\nid = "example"\n', "<svg/>"
        source = {"kind": "local", "path": "organization.toml"}
        item = {"id": "example", "source": source, "manifest": manifest,
                "digest": hashlib.sha256(manifest.encode()).hexdigest(),
                "icons": {"tool": {"digest": hashlib.sha256(icon.encode()).hexdigest(), "text": icon}}}
        if kind == "remote":
            source |= {"kind": "remote", "repository": "example-labs/.github"}
            item |= {"repository": "example-labs/.github", "commit": "a" * 40}
            item["icons"]["tool"]["blob"] = "b" * 40

        return ({"imports": [{"id": "example", "source": dict(source)}]},
                {"schema_version": 1, "imports": [item]})

    def test_captured_icons_are_bound_to_their_checksum(self):
        """A changed drawing or a wrong origin cannot pass as the captured file."""
        for kind in ("local", "remote"):
            authored, capture = self.icon_capture(kind)
            captures._imports(authored, {}, capture)
            origin = {"blob": "b" * 40} if kind == "local" else {"blob": "main"}

            for change in ({"text": "<svg></svg>"}, {"digest": "0" * 64}, origin):
                with self.subTest(kind=kind, change=change):
                    # Arrange
                    authored, capture = self.icon_capture(kind)
                    capture["imports"][0]["icons"]["tool"] |= change

                    # Act
                    with self.assertRaises(AssertionError) as caught:
                        captures._imports(authored, {}, capture)

                    # Assert
                    self.assertIn("captured icon mismatch: tool", str(caught.exception))

    def test_replay_preserves_source(self):
        """A retained legacy capture may differ from the effective input."""
        # Arrange
        with temporary_workspace() as root:
            data = generation(root)
            path = root / "source-snapshot.json"
            original = path.read_bytes()

            # Act
            validator.validate_generation(*data)

            # Assert
            self.assertEqual(original, path.read_bytes())

    def test_changing_authority_after_rehash(self):
        """Passing digest checks cannot legitimize observation reuse after an authority change."""
        # Arrange
        with temporary_workspace() as root:
            data = generation(root)
            source = root / "render-snapshot.json"
            source.write_text(json.dumps(snapshot_fixture()))
            path = root / "generation-record.json"
            record = json.loads(path.read_bytes())
            record["inputs"][source.name] = hashlib.sha256(source.read_bytes()).hexdigest()
            path.write_text(json.dumps(record))

            # Act
            with self.assertRaises(AssertionError) as caught:
                validator.validate_generation(*data)

            # Assert
            self.assertIn("authority", str(caught.exception))

    def test_missing_role(self):
        """A consumer may not erase a role from the replay envelope."""
        # Arrange
        with temporary_workspace() as root:
            data = generation(root)
            path = root / "generation-record.json"
            record = json.loads(path.read_bytes())
            del record["inputs"]["layout.json"]
            path.write_text(json.dumps(record))

            # Act
            with self.assertRaises(AssertionError) as caught:
                validator.validate_generation(*data)

            # Assert
            self.assertIn("inventory", str(caught.exception))

    def test_symlink_with_matching_bytes(self):
        """The digest cannot authorize a symbolic link to other data."""
        # Arrange
        with temporary_workspace() as root:
            data = generation(root)
            path = root / "layout.json"
            original = path.rename(root / "other.json")
            path.symlink_to(original)

            # Act
            with self.assertRaises(AssertionError) as caught:
                validator.validate_generation(*data)

            # Assert
            self.assertIn("layout.json", str(caught.exception))

    def test_homebrew_keeps_compound_versions_and_exact_pins(self):
        """Read the entire compound cask version up to the provider-specific bound."""
        # Arrange
        snapshot = snapshot_fixture()
        version = "1," + "a" * 254
        item = snapshot["observations"][0]
        item.update(name="cask/example@beta", version=version, selector=version)

        # Act
        validate_snapshot(snapshot, {"demo": "homebrew"})

        # Assert
        self.assertEqual((item["selector"], item["version"]), (version, version))

    def test_homebrew_rejects_an_oversized_version(self):
        """A long cask version remains bounded even if the lookup used latest."""
        # Arrange
        snapshot = snapshot_fixture()
        snapshot["observations"][0].update(name="cask/example", version="a" * 257)

        # Act
        with self.assertRaises(AssertionError) as caught:
            validate_snapshot(snapshot, {"demo": "homebrew"})

        # Assert
        self.assertIn("invalid observed version", str(caught.exception))

    def test_homebrew_like_name_cannot_expand_other_registry_limits(self):
        """A repository under an owner called formula is not a Homebrew binding."""
        # Arrange
        snapshot = snapshot_fixture()
        snapshot["observations"][0].update(name="formula/example", selector="a" * 129)

        # Act
        with self.assertRaises(AssertionError) as caught:
            validate_snapshot(snapshot, {"demo": "github-releases"})

        # Assert
        self.assertIn("invalid observation", str(caught.exception))

    def test_fallback_expiry(self):
        """Enforce the exclusive 36-hour boundary against the historical evidence time."""
        # Arrange
        snapshot = snapshot_fixture()
        snapshot["observations"][0]["status"] = "fallback"
        instants = ("11:59:59", "12:00:00", "12:00:01")

        # Act
        accepted = []
        for instant in instants:
            snapshot["fetched_at"] = f"2026-01-02T{instant}Z"
            try:
                validate_snapshot(snapshot)
            except AssertionError:
                accepted.append(False)
            else:
                accepted.append(True)

        # Assert
        self.assertEqual(accepted, [True, False, False])

    def test_revalidation_is_distinct_from_observation(self):
        """The successful revalidation timestamp can extend eligibility until the tighter provider expiry."""
        # Arrange
        snapshot = snapshot_fixture()
        earlier = "2025-12-01T10:00:00Z"
        row = snapshot["observations"][0]
        row.update(observed_at=earlier, status="fallback", revalidated_at="2026-01-02T11:00:00Z",
                   fallback_until="2026-01-02T12:00:00Z")
        validate_snapshot(snapshot)
        snapshot["fetched_at"] = row["fallback_until"]

        # Act
        with self.assertRaises(AssertionError) as caught:
            validate_snapshot(snapshot)

        # Assert
        self.assertIn("expired", str(caught.exception))
        self.assertEqual(row["observed_at"], earlier)

    def test_unsafe_retained_identity(self):
        """Unrecognized historical subjects cannot inject metadata into a retained source capture."""
        # Arrange
        snapshot = snapshot_fixture()
        snapshot["observations"][0]["name"] = "https://example.org"

        # Act
        with self.assertRaises(AssertionError) as caught:
            validate_snapshot(snapshot)

        # Assert
        self.assertIn("identity", str(caught.exception))

    def test_corrupt_facts(self):
        """A captured upstream payload must not replace sanitized summary facts."""
        # Arrange
        snapshot = snapshot_fixture()
        snapshot["observations"][0]["facts"] = {"evidence": ["https://example.org"]}

        # Act
        with self.assertRaises(AssertionError) as caught:
            validate_snapshot(snapshot)

        # Assert
        self.assertIn("unsafe", str(caught.exception))


def projected(*cases: tuple[str, str, str | None, dict], group: str = "", authored: str = "") -> list[dict]:
    """Supply matching output and a fresh authority digest even for adversarial observations."""
    config = {"distributions": []}
    state = {"sections": []}
    snapshot = snapshot_fixture()
    snapshot["observations"] = []
    for provider, name, url, facts in cases:
        policy = {"repository_id": 42, "allowed": ["@example/*"]}
        verified = "npm-sigstore:v1" in facts.get("evidence", []) or (provider == "npm" and "revision" in facts)
        selector = "1.0.0" if provider == "winget" else "latest"
        report = policy if provider in {"winget", "vscode-marketplace"} else None
        member = {"name": name, "label": "", "planned": False, "selectors": [selector], "report": report,
                  "group": authored}
        binding = {
            "id": provider, "domain": "example", "label": provider, "provider": provider,
            "layout": "compact", "enabled": True, "members": [member], "manifest": policy if verified else None,
        }
        authority = hashlib.sha256(json.dumps(binding, separators=(",", ":")).encode()).hexdigest()
        selection = {
            "name": name, "selector": selector, "status": "live" if url else "missing",
            "version": "1.0.0" if url else "", "verified": verified,
        }
        snapshot["observations"].append(dict(selection, distribution=provider, facts=facts,
                                             authority=authority, observed_at="2026-01-02T10:00:00Z"))
        row = dict(selection, url=url, label=name, group=group, deprecated=facts.get("deprecated", False))
        state["sections"].append(dict(binding, rows=[row]))
        config["distributions"].append(binding)

    validate_snapshot(snapshot)
    validate_projection_inputs(config, state, snapshot)

    return [section["rows"][0] for section in state["sections"]]


class SectionOrder(unittest.TestCase):
    """Provider sections follow the display order instead of their declaration."""

    def test_sections(self):
        """Release lines decide first, then the projects."""
        for order, expected in (
            ({}, ["npm", "go"]),
            ({"projects": ["project:b", "project:a"]}, ["go", "npm"]),
            ({"projects": ["project:b", "project:a"], "release_lines": ["section:npm"]}, ["npm", "go"]),
        ):
            with self.subTest(order=order):
                # Arrange
                config = {"presentation": {"order": order}}
                bindings = [{"id": "npm", "project": "a"}, {"id": "go", "project": "b"}]

                # Act
                result = sorted(bindings, key=lambda binding: release_rank(config, binding))

                # Assert
                self.assertEqual([binding["id"] for binding in result], expected)


def signed_listing() -> dict:
    """The producer attests that the exact catalog version had not appeared yet."""
    return {
        "evidence": ["listing:absent", "github-attestation:v1", "repository:42",
                     "report:" + "a" * 40, "producer:" + "b" * 40],
        "digest": "1" * 64,
    }


def attributed_package() -> dict:
    """The producer and registry agree on an artifact built at the declared source revision."""
    return {
        "digest": "sha512-" + base64.b64encode(bytes(range(64))).decode(), "revision": "c" * 40,
        "evidence": ["npm-sigstore:v1", "repository:42", "manifest:" + "a" * 64, "proof:published",
                     "source:" + "d" * 40, "build:" + "d" * 40],
    }


NPM = ("npm", "@example/lib", "https://www.npmjs.com/package/@example/lib/v/1.0.0")
MCP = ("mcp-registry", "org.example/demo",
       "https://registry.modelcontextprotocol.io/v0.1/servers/org.example%2Fdemo/versions/1.0.0")


class EvidenceChecks(unittest.TestCase):
    """Test attribution independently from ordinary listing and directory metadata."""

    def test_signed_negative(self):
        """Catalog absence can coexist with a manifest without a listing link or admitted version."""
        # Arrange
        absence = signed_listing()
        manifest = dict(absence, revision="c" * 40, artifacts=["x64:" + "d" * 64],
                        evidence=absence["evidence"] + ["winget:manifest-only"])
        extension = dict(absence, revision="a" * 40)

        # Act
        rows = projected(("winget", "Example.Demo", None, absence))
        rows += projected(("winget", "Example.Demo", None, manifest))
        rows += projected(("vscode-marketplace", "example.demo", None, extension))

        # Assert
        self.assertEqual([(r["status"], r["url"], r["version"]) for r in rows], [("missing", None, "")] * 3)

    def test_signed_installer_listing(self):
        """Two architectures support exactly one catalog admission at a pinned manifest commit."""
        # Arrange
        facts = signed_listing()
        commit = "c" * 40
        facts.update(revision=commit, artifacts=["arm64:" + "d" * 64, "x64:" + "e" * 64])
        facts["evidence"][0] = "winget:installer-manifest"
        url = f"https://github.com/microsoft/winget-pkgs/tree/{commit}/manifests/e/Example/Demo/1.0.0"

        # Act
        rows = projected(("winget", "Example.Demo", url, facts))

        # Assert
        self.assertEqual([(r["status"], r["url"], r["verified"]) for r in rows], [("live", url, False)])

    def test_invalid_negative(self):
        """Only signed absence for the correct repository may retain installer evidence."""
        # Arrange
        absence = signed_listing()
        markers = absence["evidence"]
        cases = [
            dict(absence, evidence=markers[1:]), dict(absence, evidence=markers + ["repository:43"]),
            dict(absence, evidence=markers + ["winget:manifest-only"]), dict(absence, revision="a" * 40),
            dict(absence, evidence=markers + ["winget:installer-manifest"]),
            dict(absence, evidence=[marker.replace("repository:42", "repository:43") for marker in markers]),
        ]

        # Act
        accepted = []
        for facts in cases:
            try:
                projected(("winget", "Example.Demo", None, facts))
            except AssertionError:
                continue

            accepted.append(facts)

        # Assert
        self.assertEqual(accepted, [])

    def test_verified_build_and_carried_build(self):
        """A previous build needs an explicit record of carry-forward."""
        # Arrange
        fresh = attributed_package()
        previous = dict(fresh, evidence=fresh["evidence"][:-1] + ["build:" + "e" * 40, "carried:v1"])

        # Act
        rows = projected((*NPM, fresh)) + projected((*NPM, previous))

        # Assert
        self.assertEqual([(r["url"], r["verified"]) for r in rows], [(NPM[2], True)] * 2)

    def test_invalid_build_authority(self):
        """Ambiguous fields, malformed SRI and unsupported provenance must prevent admission."""
        # Arrange
        facts = attributed_package()
        tags = facts["evidence"]
        cases = [dict(facts, evidence=tags + [tag]) for tag in [*tags, "carried:v1"]]
        cases.extend(dict(facts, evidence=tags[:i] + tags[i + 1:]) for i in range(len(tags)))
        cases.extend([
            dict(facts, digest="sha512-invalid"), dict(facts, digest=facts["digest"][:-3] + "B=="),
            dict(facts, revision="f" * 39), dict(facts, evidence=tags[:-1] + ["build:" + "f" * 40]),
        ])

        # Act
        accepted = []
        for case in cases:
            try:
                projected((*NPM, case))
            except AssertionError:
                continue

            accepted.append(case)

        # Assert
        self.assertEqual(accepted, [])

    def test_manifest_group_display(self):
        """An explicit member group takes precedence over a captured display label and its key."""
        # Arrange
        facts = attributed_package()
        facts["evidence"].extend(["group:base", "group-label:Base CLI"])

        # Act
        rows = projected((*NPM, facts), group="Base CLI")
        rows += projected((*NPM, facts), group="Core", authored="Core")

        # Assert
        self.assertEqual([row["group"] for row in rows], ["Base CLI", "Core"])

    def test_foreign_proof(self):
        """Registry metadata cannot borrow npm attribution."""
        # Arrange
        facts = attributed_package()
        facts["evidence"].append("status:active")

        # Act
        with self.assertRaises(AssertionError) as caught:
            projected((*MCP, facts))

        # Assert
        self.assertIn("authority", str(caught.exception))

    def test_matching_and_unknown_references(self):
        """Unknown targets remain inert and known targets need an independent publication."""
        # Arrange
        digest = "sha256:" + "a" * 64
        metadata = {"deprecated": True, "evidence": [
            "status:deprecated", "ref|npm|@example/lib|1.0.0|", "ref|pypi|some-lib|1.0.0|",
            "ref|docker-hub|example/demo|1.0.0|" + digest, "ref|crates-io|absent|2.0.0|",
        ]}

        # Act
        rows = projected((*MCP, metadata), (*NPM, {}),
                         ("pypi", "Some_Lib", "https://pypi.org/project/some-lib/1.0.0/", {}),
                         ("docker-hub", "example/demo", "https://hub.docker.com/r/example/demo", {"digest": digest}))

        # Assert
        self.assertEqual([r["name"] for r in rows], [MCP[1], NPM[1], "Some_Lib", "example/demo"])
        self.assertTrue(rows[0]["deprecated"])

    def test_version_skew_does_not_authorize_another_target(self):
        """Keep both independent release links when the registry references another version."""
        # Arrange
        facts = {"deprecated": True, "evidence": [
            "status:deprecated", "ref|npm|@example/lib|2.0.0|",
            "ref|pypi|some-lib|2.0.0|sha256:" + "a" * 64,
        ]}
        python = ("pypi", "Some_Lib", "https://pypi.org/project/some-lib/1.0.0/", {"digest": "sha256:" + "b" * 64})

        # Act
        rows = projected((*MCP, facts), (*NPM, {}), python)

        # Assert
        self.assertEqual([row["url"] for row in rows], [MCP[2], NPM[2], python[2]])
        self.assertEqual([row["deprecated"] for row in rows], [True, False, False])
        self.assertFalse(any(row["verified"] for row in rows))

    def test_unrelated_tag_and_digest_are_inert(self):
        """Neither an unselected image tag nor a distinct digest type can establish an edge."""
        # Arrange
        facts = {"evidence": [
            "status:active", "ref|npm|@example/lib|1.0.0|sha256:" + "a" * 64,
            "ref|docker-hub|example/demo|latest|",
        ]}
        package = {"digest": "sha512-" + base64.b64encode(bytes(range(64))).decode()}
        image = {"digest": "sha256:" + "b" * 64}

        # Act
        rows = projected((*MCP, facts), (*NPM, package),
                         ("docker-hub", "example/demo", "https://hub.docker.com/r/example/demo", image))

        # Assert
        self.assertEqual([row["name"] for row in rows], [MCP[1], NPM[1], "example/demo"])
        self.assertFalse(any(row["verified"] for row in rows))

    def test_missing_target_hash_is_not_confirmation(self):
        """A directory hash cannot supply an independently observed package digest."""
        # Arrange
        reference = "ref|npm|@example/lib|1.0.0|sha256:" + "f" * 64
        facts = {"evidence": ["status:active", reference]}

        # Act
        rows = projected((*MCP, facts), (*NPM, {}))

        # Assert
        self.assertFalse(any(row["verified"] for row in rows))
        self.assertEqual(len(rows), 2)

    def test_conflicting_image_digest(self):
        """Matching OCI tags must not hide a changed digest."""
        # Arrange
        reference = "ref|docker-hub|example/demo|1.0.0|sha256:" + "a" * 64
        facts = {"evidence": ["status:active", reference]}
        image = {"digest": "sha256:" + "b" * 64}

        # Act
        with self.assertRaises(AssertionError) as failure:
            projected((*MCP, facts), ("docker-hub", "example/demo", "https://hub.docker.com/r/example/demo", image))

        # Assert
        self.assertIn("MCP reference conflicts", str(failure.exception))

    def test_contradictory_references(self):
        """No cycles, noncanonical subjects, duplicate edges or malformed digest claims."""
        # Arrange
        ref = "ref|npm|@example/lib|1.0.0|"
        cases = [
            [ref, ref], ["ref|mcp-registry|org.example/demo|1.0.0|"], ["ref|pypi|Some_Lib|1.0.0|"],
            [ref + "sha256:f"],
            [ref + "|extra"], ["status:deprecated"], ["ref|pypi|absent|2.0.0|", "ref|pypi|absent|1.0.0|"],
        ]

        # Act
        accepted = []
        for edges in cases:
            try:
                projected((*MCP, {"evidence": ["status:active", *edges]}), (*NPM, {}))
            except AssertionError:
                continue

            accepted.append(edges)

        # Assert
        self.assertEqual(accepted, [])


def artwork() -> tuple[ET.Element, dict]:
    """Independently place one compact line in the design plane immediately above the footer."""
    state = state_fixture()
    state["profile"] = {"variant": "organization"}
    state["canvas"]["height"] = 1520
    state["sections"][0]["rows"].pop()
    label = "npm / Lib / @example/lib / latest / 1.0.0 / live"
    svg = ET.fromstring(
        '<svg xmlns="http://www.w3.org/2000/svg" role="group"><g transform="scale(1 1)">'
        '<g data-module="distribution" data-section-id="demo" data-provider="npm" data-layout="compact" '
        'data-domain="example" role="group" aria-label="Tools / NPM / 1 PACKAGE"><path d="M64 1277H1736"/>'
        '<text>Tools</text><text>NPM / 1 PACKAGE</text>'
        f'<g data-member="@example/lib" data-selector="latest" data-status="live" role="group" aria-label="{label}">'
        f'<a href="https://www.npmjs.com/package/@example/lib/v/1.0.0" aria-label="{label}">'
        '<rect x="64" y="1349" width="548" height="74"/>'
        '<text x="80" y="1370">Lib</text><text x="80" y="1392">@example/lib</text>'
        '<text x="80" y="1413">latest / 1.0.0</text><text x="596" y="1370">live</text></a></g></g>'
        '<g transform="translate(0 0)"/></g></svg>'
    )

    return svg, state


class ProjectionChecks(unittest.TestCase):
    """Keep the rendered membership, links and layout tied to their specific row."""

    def test_compact_geometry(self):
        """A valid compact card reserves a full gap before the measured footer."""
        # Arrange
        svg, state = artwork()

        # Act
        validator.validate_section_art(svg, state)

        # Assert
        self.assertEqual(svg[0][0][-1][0].get("href"), state["sections"][0]["rows"][0]["url"])

    def test_shifted_card(self):
        """Moving a hit target alone must invalidate the artifact."""
        # Arrange
        svg, state = artwork()
        svg[0][0][-1][0][0].set("x", "71")

        # Act
        with self.assertRaises(AssertionError) as caught:
            validator.validate_section_art(svg, state)

        # Assert
        self.assertIn("geometry", str(caught.exception))

    def test_svg_alias(self):
        """A second legacy anchor alias cannot hide behind an approved SVG 2 destination."""
        # Arrange
        svg, state = artwork()
        svg[0][0][-1][0].set("{http://www.w3.org/1999/xlink}href", "https://example.org")

        # Act
        with self.assertRaises(AssertionError) as caught:
            validator.validate_section_art(svg, state)

        # Assert
        self.assertIn("destination", str(caught.exception))

    def test_readme_selector_swap(self):
        """The selected channel must point at its own version inside the managed region."""
        # Arrange
        state = state_fixture()
        readme = (
            "<!-- sourcefield:packages:start -->\n\n### Tools\n\n"
            "- [@example/lib](https://www.npmjs.com/package/@example/lib/v/1.0.0) 1.0.0\n"
            "- [@example/lib](https://www.npmjs.com/package/@example/lib/v/2.0.0) 2.0.0 [next]\n"
            "<!-- sourcefield:packages:end -->"
        )
        validate_section_readme(readme, state)

        # Act
        with self.assertRaises(AssertionError) as caught:
            validate_section_readme(readme.replace("/v/2.0.0", "/v/1.0.0"), state)

        # Assert
        self.assertIn("README", str(caught.exception))


if __name__ == "__main__":
    unittest.main()
