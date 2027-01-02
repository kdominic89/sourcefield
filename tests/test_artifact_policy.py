"""Verify public SVG admission, imported authority and semantic state schemas.

Why Python: Enforce policy on generated consumer bytes outside the generator.
"""

import json
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

# Bootstrap uninstalled tooling so discovery and direct execution share module identities.
import support

import validate_artifact as validator


class SvgPolicyTests(unittest.TestCase):
    """Ensure public links remain useful without admitting executable/resource payloads."""

    def test_allows_public_anchor_and_local_paint(self):
        source = (
            '<svg xmlns="http://www.w3.org/2000/svg"><a href="https://www.nuget.org/packages/test">'
            '<rect fill="url(#paint)"/></a></svg>'
        )

        validator.validate_svg_payload(source)

    def assert_svg_rejected(self, payload: str, diagnostic: str) -> None:
        """Submit one active or externally linked payload inside an otherwise plain SVG root."""
        # Arrange
        source = f'<svg xmlns="http://www.w3.org/2000/svg">{payload}</svg>'

        # Act
        with self.assertRaises(AssertionError) as error:
            validator.validate_svg_payload(source)

        # Assert
        self.assertIn(diagnostic, str(error.exception))

    def test_rejects_svg_image_set_style(self):
        """Reject image-set resource syntax in inline style."""
        self.assert_svg_rejected(
            '<rect style="fill: image-set(&quot;https://example.com/a&quot;)"/>',
            'unsafe or obfuscated SVG style value',
        )

    def test_rejects_svg_script_element(self):
        """Reject executable script elements."""
        self.assert_svg_rejected('<script/>', 'forbidden SVG element: script')

    def test_rejects_svg_foreign_object(self):
        """Reject embedded foreign-object content."""
        self.assert_svg_rejected('<foreignObject/>', 'forbidden SVG element: foreignObject')

    def test_rejects_svg_event_handler(self):
        """Reject event-handler attributes."""
        self.assert_svg_rejected('<rect onload="alert(1)"/>', 'forbidden SVG attribute: onload')

    def test_rejects_svg_external_use(self):
        """Reject use references to external resources."""
        self.assert_svg_rejected('<use href="https://example.com/resource"/>', 'external SVG resource or unsafe anchor')

    def test_rejects_svg_javascript_link(self):
        """Reject JavaScript anchor destinations."""
        self.assert_svg_rejected('<a href="javascript:alert(1)"/>', 'external SVG resource or unsafe anchor')

    def test_rejects_svg_external_paint(self):
        """Reject paint references to external resources."""
        self.assert_svg_rejected('<rect fill="url(https://example.com/image)"/>', 'external SVG CSS resource')

    def test_rejects_svg_stylesheet_import(self):
        """Reject stylesheet imports."""
        self.assert_svg_rejected(
            '<style>@import "https://example.com";</style>',
            'unsafe or obfuscated SVG style value',
        )

    def test_rejects_svg_escaped_external_url(self):
        """Reject CSS-escaped external resource references."""
        self.assert_svg_rejected(
            '<style>.a { fill: u\\72l(https://example.com); }</style>',
            'unsafe or obfuscated SVG style value',
        )

    def test_rejects_svg_animated_link(self):
        """Reject animation that changes an anchor destination."""
        self.assert_svg_rejected(
            '<animate attributeName="href" values="javascript:alert(1)"/>',
            'animation target is outside the presentation allowlist',
        )

    def test_rejects_svg_credentialed_link(self):
        """Reject public links containing credentials."""
        self.assert_svg_rejected('<a href="https://user:pass@example.com"/>', 'external SVG resource or unsafe anchor')

    def test_rejects_svg_external_xml_base(self):
        """Reject an XML base that redirects resource resolution."""
        self.assert_svg_rejected('<rect xml:base="https://example.com"/>', 'forbidden SVG attribute: base')

    def test_allows_plain_accessibility_text_that_looks_like_css(self):
        source = ('<svg xmlns="http://www.w3.org/2000/svg" '
                  'aria-label="Metadata: image(foo) and data: documentation"/>')

        validator.validate_svg_payload(source)

    def test_static_documentation_preview_has_distinct_resources(self) -> None:
        # Arrange
        path = support.ROOT / "docs" / "preview" / "sourcefield.static.svg"
        svg = path.read_text(encoding="utf-8")

        # Act / Assert
        validator.validate_svg_payload(svg)

    def test_rejects_duplicate_resource_ids(self) -> None:
        """One motif reused at multiple scales must have distinct paint/clip IDs."""
        self.assert_svg_rejected(
            '<defs><linearGradient id="paint"/><clipPath id="paint"/></defs>',
            'duplicate SVG ID',
        )

    def test_rejects_entity_declarations(self):
        source = '<!DOCTYPE svg [<!ENTITY x "payload">]><svg xmlns="http://www.w3.org/2000/svg"/>'

        with self.assertRaises(AssertionError):
            validator.validate_svg_payload(source)


class SvgArtifactTests(unittest.TestCase):
    """Cover the file-level parser and its diagnostics independently of renderer fixtures."""

    def setUp(self) -> None:
        """Create minimal variants with matching dimensions and motion policies."""
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.root = Path(temporary.name)
        self.config = {"render": {"width": 24}}
        assets = self.root / "assets"
        assets.mkdir()
        (assets / "profile-state.json").write_text('{"canvas":{"height":24}}', encoding="ascii")
        self.first = assets / validator.SVG_FILES[0]
        for name in validator.SVG_FILES:
            motion = "" if name.endswith("static.svg") else '<animate attributeName="opacity"/>'
            source = (
                '<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24">'
                f'<title>Test</title><desc>Test fixture</desc>{motion}</svg>'
            )

            (assets / name).write_text(source, encoding="ascii")

    def test_variants_parse_once_each(self) -> None:
        """Share a single tree between size, accessibility and payload checks."""
        # Arrange
        with patch.object(validator.ET, "fromstring", wraps=validator.ET.fromstring) as parse:

            # Act
            validator.validate_svg(self.root, self.config)

        # Assert
        self.assertEqual(parse.call_count, len(validator.SVG_FILES))

    def test_declarations_never_reach_parser(self) -> None:
        """Reject entity declarations before any XML parsing or expansion."""
        # Arrange
        declaration = '<!DOCTYPE svg [<!ENTITY x "payload">]>'
        self.first.write_text(declaration + self.first.read_text(encoding="ascii"), encoding="ascii")

        # Act
        with (
            patch.object(validator.ET, "fromstring", wraps=validator.ET.fromstring) as parse,
            self.assertRaises(AssertionError) as caught,
        ):
            validator.validate_svg(self.root, self.config)

        # Assert
        self.assertEqual(str(caught.exception), "SVG declarations are forbidden")
        parse.assert_not_called()

    def test_malformed_xml_identifies_variant(self) -> None:
        """Preserve the failing file name in parse errors."""
        # Arrange
        self.first.write_text("<svg>", encoding="ascii")

        # Act
        with self.assertRaises(AssertionError) as caught:
            validator.validate_svg(self.root, self.config)

        # Assert
        self.assertIn(f"invalid SVG {self.first.name}:", str(caught.exception))

    def test_file_validation_enforces_payload_policy(self) -> None:
        """A valid document shape cannot admit a forbidden child."""
        # Arrange
        source = self.first.read_text(encoding="ascii").replace("</svg>", "<script/></svg>")
        self.first.write_text(source, encoding="ascii")

        # Act
        with self.assertRaises(AssertionError) as caught:
            validator.validate_svg(self.root, self.config)

        # Assert
        self.assertEqual(str(caught.exception), "forbidden SVG element: script")


class PagePolicyTests(unittest.TestCase):
    """The authored page keeps the strict policy and nothing that would need an exception."""

    page = (Path(__file__).resolve().parents[1] / "runtime/index.html").read_text(encoding="utf-8")

    def check(self, html: str) -> None:
        """Validate one document like a published page."""
        parser = validator.HtmlResources()
        parser.feed(html)
        validator.validate_page_policy(parser)

    def test_authored_page_is_strict(self) -> None:
        self.check(self.page)

    def test_weaker_policies_are_rejected(self) -> None:
        start = self.page.index('  <meta http-equiv="Content-Security-Policy"')
        policy = self.page[start:self.page.index("\n", start) + 1]

        for name, html in {
            "inline styles": self.page.replace("style-src 'self'", "style-src 'self' 'unsafe-inline'"),
            "another host": self.page.replace("connect-src 'self'", "connect-src 'self' https://example.org"),
            "missing rule": self.page.replace("; base-uri 'none'", ""),
            "repeated rule": self.page.replace("script-src 'self'", "script-src *; script-src 'self'"),
            "no policy": self.page.replace(policy, ""),
            "second policy": self.page.replace(policy, policy * 2),
            "late policy": self.page.replace(policy, "").replace("</head>", f"{policy}</head>"),
        }.items():
            with self.subTest(name):
                self.assertNotEqual(html, self.page)
                with self.assertRaisesRegex(AssertionError, "content policy"):
                    self.check(html)

    def test_inline_code_is_rejected(self) -> None:
        for name, addition in {
            "script": "<script>run()</script>", "style": "<style>a{}</style>",
            "attribute": '<p style="color:red"></p>', "handler": '<p onclick="run()"></p>',
        }.items():
            with self.subTest(name), self.assertRaisesRegex(AssertionError, "inline"):
                self.check(self.page.replace("</body>", f"{addition}</body>"))


class ImportedAuthorityTests(unittest.TestCase):
    """Supplemental checks consume merged configuration, never infer approval from output nodes."""

    def test_merged_imported_packages_are_authoritative(self):
        authored = {"profile": {"username": "example"}, "imports": [{"id": "other"}]}
        resolved = {"schema_version": 1, "profile": authored["profile"],
                    "publications": [{"packages": [{"id": "Other.Provider"}]}]}

        with tempfile.TemporaryDirectory() as temporary:
            assets = Path(temporary)
            (assets / "resolved-config.json").write_text(json.dumps(resolved))

            result = validator.effective_config(authored, assets)

            self.assertEqual(result["publications"][0]["packages"][0]["id"], "Other.Provider")

    def test_missing_import_capture_is_rejected(self):
        authored = {"imports": [{"id": "other"}]}
        with (
            tempfile.TemporaryDirectory() as temporary,
            self.assertRaisesRegex(AssertionError, "require resolved-config"),
        ):
            validator.effective_config(authored, Path(temporary))

    def test_changed_captured_identity_is_rejected(self):
        authored = {"profile": {"username": "example"}}
        resolved = {"schema_version": 1, "profile": {"username": "someone-else"}}
        with tempfile.TemporaryDirectory() as temporary:
            assets = Path(temporary)
            (assets / "resolved-config.json").write_text(json.dumps(resolved))

            with self.assertRaisesRegex(AssertionError, "does not match"):
                validator.effective_config(authored, assets)


class MixedPackageCountTests(unittest.TestCase):
    """Keep package inventory separate from image repositories and release channels."""

    def inventory(self) -> tuple[dict, dict]:
        """One legacy package plus twelve identities across the ten package and module providers."""
        cases = json.loads((Path(__file__).parent / "support/provider-links.json").read_text())
        sections = {}
        for case in cases:
            if not case["url"]:
                continue

            provider = case["provider"]
            section = sections.setdefault(provider, {
                "provider": provider, "id": provider, "domain": "one", "layout": "compact",
                "label": provider, "rows": [], "count": 0,
            })
            section["rows"].append({
                "name": case["name"], "label": case["name"], "group": "", "url": case["url"],
                "status": "live", "selector": "latest", "version": case["version"],
                "verified": False, "deprecated": False,
            })
            section["count"] += 1

        npm = sections["npm"]["rows"]
        npm.append(dict(npm[0], selector="stable", status="fallback"))
        npm.append(dict(npm[0], name="plan", status="planned", url=None, version=""))
        npm.append(dict(npm[0], name="absent", status="missing", url=None, version=""))
        config = {"publications": [{"packages": [{"id": "Demo"}]}]}
        state = {
            "schema_version": 4, "sections": list(sections.values()),
            "nodes": [{"kind": "domain", "id": "domain:one"},
                      {"kind": "package", "id": "package:Demo", "label": "Demo"}],
            "stats": {"package_count": 13, "package_downloads": None},
        }

        return config, state

    def test_mixed_provider_union(self):
        """Count package and module names once per provider regardless of selector count."""
        config, state = self.inventory()

        validator.validate_sections(state)
        validator.validate_package_inventory(config, state)

        self.assertEqual(len(state["sections"]), 18)

    def test_distribution_capacity(self):
        """The same admission limit governs configuration and detached projections."""
        _, state = self.inventory()
        template = state["sections"][1]
        bindings = []
        sections = []
        for index in range(513):
            name = f"component-{index}"
            bindings.append({"id": name, "label": name, "family": name, "provider": "npm",
                             "members": [{"name": name}]})
            row = dict(template["rows"][0], name=name, url=None, version="", status="missing")
            sections.append(dict(template, id=name, count=0, rows=[row]))

        validator.validate_distributions({"schema_version": 2, "distributions": bindings[:512]})
        validator.validate_sections(dict(state, sections=sections[:512]))

        with self.assertRaisesRegex(AssertionError, "distribution inventory"):
            validator.validate_distributions({"schema_version": 2, "distributions": bindings})
        with self.assertRaisesRegex(AssertionError, "provider sections"):
            validator.validate_sections(dict(state, sections=sections))

    def test_legacy_only_count_is_incomplete(self):
        """Reject a total derived only from graph nodes."""
        config, state = self.inventory()
        state["stats"]["package_count"] = 1

        with self.assertRaisesRegex(AssertionError, "package_count"):
            validator.validate_package_inventory(config, state)

    def test_partial_download_total(self):
        """A real zero from one provider is still incomplete coverage."""
        config, state = self.inventory()
        state["stats"]["package_downloads"] = 0

        with self.assertRaisesRegex(AssertionError, "package_downloads"):
            validator.validate_package_inventory(config, state)

    def test_duplicate_legacy_owner(self):
        """A differently spelled legacy NuGet ID is still the same provider identity."""
        config, state = self.inventory()
        config["publications"][0]["packages"][0]["id"] = "Example.LIB"
        state["nodes"][1].update(id="package:Example.LIB", label="Example.LIB")

        with self.assertRaisesRegex(AssertionError, "duplicate"):
            validator.validate_package_inventory(config, state)

    def test_history_rejects_duplicate_section_members(self):
        """A duplicated section must fail even when the archived count has been inflated to match."""
        _, state = self.inventory()
        state["sections"].append(dict(state["sections"][0], id="extra"))
        state["stats"]["package_count"] += 1
        state.update(semantic_hash="A" * 16, generated_at="2026-01-01T00:00:00Z", edges=[])
        for node in state["nodes"]:
            node.update(x=10, y=15, radius=5)

        collections = {"nodes", "sections", "edges", "generated_at"}
        entries = {name: value for name, value in state.items() if name not in collections}
        for name in ("nodes", "sections"):
            entries |= {f"{name}/{index}": value for index, value in enumerate(state[name])}

        line = {"version": 1, "at": state["generated_at"], "set": entries, "day": {}}
        with tempfile.TemporaryDirectory() as temporary:
            path = Path(temporary)
            (path / "history.jsonl").write_text(json.dumps(line) + "\n")

            with self.assertRaisesRegex(AssertionError, "duplicate provider identity"):
                validator.validate_history(path)


class StateSchemaTests(unittest.TestCase):
    """Validate the one current schema while refusing legacy and future formats."""

    def write_state(self, root: Path, schema: int) -> dict:
        """Arrange paired synthetic public state copies for an independent case."""
        config = {
            "render": {"width": 1800, "height": 1680},
            "profile": {"username": "example", "organization": "example-org"},
            "projects": [{"id": "example"}],
        }

        state = {
            "schema_version": schema,
            "semantic_hash": "A" * 16,
            "canvas": config["render"],
            "profile": config["profile"],
            "nodes": [
                {
                    "id": "project:example",
                    "kind": "project",
                    "x": 100,
                    "y": 100,
                    "radius": 20,
                }
            ],
            "edges": [{"from": "project:example", "to": "project:example"}],
            "packages": [],
            "stats": {"package_count": 0},
        }

        for directory in ("assets", "docs"):
            (root / directory).mkdir()
            (root / directory / "profile-state.json").write_text(json.dumps(state))

        return config

    def test_current_schema_is_accepted(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            config = self.write_state(root, 3)

            result = validator.validate_state(root, config)

            self.assertEqual(result["schema_version"], 3)

    def test_authored_packages_without_cached_observations_are_valid(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            config = self.write_state(root, 3)
            config["publications"] = [{"packages": [{"id": "Example.Package"}]}]
            state = json.loads((root / "assets/profile-state.json").read_text())
            state["nodes"].append({"id": "package:Example.Package", "kind": "package",
                                   "x": 200, "y": 200, "radius": 16})
            state["stats"]["package_count"] = 1
            for name in ("assets", "docs"):
                (root / name / "profile-state.json").write_text(json.dumps(state))

            result = validator.validate_state(root, config)

            self.assertEqual(result["stats"]["package_count"], 1)
            self.assertEqual(result["packages"], [])

    def family_state(self, root: Path) -> tuple[dict, dict]:
        """One independently authored plan with no publication in either rendering surface."""
        config = self.write_state(root, 3)
        info = {"planned": [{"id": "Example.Lib.Sql", "label": "SQL", "summary": "Database provider"}]}
        config["publications"] = [{
            "id": "lib", "owner": "example", "discovery_prefixes": ["Example.Lib"], "family_info": info,
        }]
        state = json.loads((root / "assets/profile-state.json").read_text())
        state["nodes"].append({
            "id": "publication:lib", "kind": "publication", "x": 200, "y": 200, "radius": 16,
            "family_info": info.copy(),
        })

        return config, state

    def write_copies(self, root: Path, state: dict) -> None:
        """Keep the two public copies byte-identical while mutating a single invariant."""
        for name in ("assets", "docs"):
            (root / name / "profile-state.json").write_text(json.dumps(state))

    def test_plan_is_not_a_published_package(self) -> None:
        # Arrange
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            config, state = self.family_state(root)
            self.write_copies(root, state)

            # Act
            result = validator.validate_state(root, config)

            # Assert
            self.assertEqual(result["stats"]["package_count"], 0)

    def test_unobserved_plan_cannot_disappear(self) -> None:
        # Arrange
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            config, state = self.family_state(root)
            state["nodes"][-1]["family_info"].clear()
            self.write_copies(root, state)

            # Act / Assert
            with self.assertRaisesRegex(AssertionError, "family inventory"):
                validator.validate_state(root, config)

    def test_state_keeps_the_authored_hardware(self) -> None:
        # Arrange
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            config, state = self.family_state(root)
            machine = {"label": "Machine", "detail": "Details", "icon": "server"}
            config["presentation"] = {**config.get("presentation", {}), "hardware": [machine]}
            state["presentation"] = {**state.get("presentation", {}), "hardware": [machine]}
            self.write_copies(root, state)

            # Act
            result = validator.validate_state(root, config)
            state["presentation"]["hardware"] = [{**machine, "icon": "laptop"}]
            self.write_copies(root, state)

            # Assert
            self.assertEqual(result["presentation"]["hardware"], [machine])
            with self.assertRaisesRegex(AssertionError, "state hardware"):
                validator.validate_state(root, config)

    def test_unapproved_plan_cannot_be_added(self) -> None:
        # Arrange
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            config, state = self.family_state(root)
            state["nodes"][-1]["family_info"]["planned"] = [{"id": "Other.Preview"}]
            self.write_copies(root, state)

            # Act / Assert
            with self.assertRaisesRegex(AssertionError, "family inventory"):
                validator.validate_state(root, config)

    def promote_plan(self, state: dict) -> None:
        """A lower-case registry observation must resolve to the original authored spelling."""
        state["mode"] = "live"
        state["nodes"][-1]["family_info"].clear()
        state["nodes"].append({
            "id": "package:Example.Lib.Sql", "kind": "package", "x": 200, "y": 250, "radius": 16,
        })
        state["packages"] = [{"id": "example.lib.sql", "owner": "EXAMPLE", "version": "1.0.0"}]
        state["stats"]["package_count"] = 1

    def test_verified_adaptation_matches_canonical_spelling(self) -> None:
        # Arrange
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            config, state = self.family_state(root)
            self.promote_plan(state)
            self.write_copies(root, state)

            # Act
            result = validator.validate_state(root, config)

            # Assert
            self.assertEqual(result["stats"]["package_count"], 1)

    def test_preview_observation_cannot_promote_plan(self) -> None:
        # Arrange
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            config, state = self.family_state(root)
            self.promote_plan(state)
            state["mode"] = "preview"
            self.write_copies(root, state)

            # Act / Assert
            with self.assertRaisesRegex(AssertionError, "unverified planned package"):
                validator.validate_state(root, config)

    def test_unavailable_source_cannot_promote_plan(self) -> None:
        # Arrange
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            config, state = self.family_state(root)
            self.promote_plan(state)
            state["sources"] = [{"source": "nuget:Example.Lib.Sql", "status": "missing"}]
            self.write_copies(root, state)

            # Act / Assert
            with self.assertRaisesRegex(AssertionError, "unverified planned package"):
                validator.validate_state(root, config)

    def test_state_cannot_switch_package_layout(self) -> None:
        # Arrange
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            config, state = self.family_state(root)
            config["presentation"] = {"publication_layout": "detailed"}
            state["presentation"] = {"publication_layout": "compact"}
            self.write_copies(root, state)

            # Act / Assert
            with self.assertRaisesRegex(AssertionError, "publication layout"):
                validator.validate_state(root, config)

    def test_measured_compact_canvas_can_shrink(self) -> None:
        # Arrange
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            config, state = self.family_state(root)
            state["presentation"] = config["presentation"] = {"publication_layout": "compact"}
            state["canvas"]["height"] = 1400
            self.write_copies(root, state)

            # Act
            result = validator.validate_state(root, config)

            # Assert
            self.assertEqual(result["canvas"]["height"], 1400)

    def test_legacy_canvas_cannot_shrink(self) -> None:
        # Arrange
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            config, state = self.family_state(root)
            state["canvas"]["height"] = 1400
            self.write_copies(root, state)

            # Act / Assert
            with self.assertRaisesRegex(AssertionError, "canvas differs"):
                validator.validate_state(root, config)

    def test_configured_hub_radius_cannot_change(self) -> None:
        # Arrange
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            config, state = self.family_state(root)
            config["domains"] = [{"id": "sample"}]
            config["layout"] = {"radii": {"domain:sample": 98}}
            state["nodes"].append({"kind": "domain", "id": "domain:sample", "x": 400, "y": 400, "radius": 61})
            self.write_copies(root, state)

            # Act / Assert
            with self.assertRaisesRegex(AssertionError, "hub radius"):
                validator.validate_state(root, config)

    def test_state_cannot_omit_approved_hub_artwork(self) -> None:
        # Arrange
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            config, state = self.family_state(root)
            config["domains"] = [{"id": "sample", "icon": "orbital"}]
            state["nodes"].append({"kind": "domain", "id": "domain:sample", "x": 400, "y": 400, "radius": 98})
            self.write_copies(root, state)

            # Act / Assert
            with self.assertRaisesRegex(AssertionError, "icon selection"):
                validator.validate_state(root, config)

    def test_legacy_schema_is_rejected(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            config = self.write_state(root, 2)

            with self.assertRaisesRegex(
                AssertionError, "state schema_version must be 3"
            ):
                validator.validate_state(root, config)

    def test_future_schema_is_rejected(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            config = self.write_state(root, 4)

            with self.assertRaisesRegex(
                AssertionError, "state schema_version must be 3"
            ):
                validator.validate_state(root, config)


class ConfigurationPolicyTests(unittest.TestCase):
    """Keep the artifact validator independent of an individual profile."""

    def test_generic_configuration_accepts_another_profile(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            (root / "config").mkdir()
            (root / "config/profile.toml").write_text(
                'schema_version = 3\n[profile]\norganization = "example"\n[readme]\nheight = 1680\n'
            )

            config = validator.validate_config(root)

            self.assertEqual(config["render"]["width"], 1800)


if __name__ == "__main__":
    unittest.main()
