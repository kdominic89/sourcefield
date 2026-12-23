"""Verify configurable field artwork and package projections against independent state facts.

Why Python: Generated SVG projections need checks independent of the Rust renderer.
"""

import unittest
import xml.etree.ElementTree as ET

# Bootstrap uninstalled tooling so discovery and direct execution share module identities.
import support

from sourcefield_tools.presentation import (
    validate_geometry,
    validate_ornaments,
    validate_publications,
)


def bridge_fixture() -> tuple[ET.Element, dict]:
    """Two connected hubs with a planned join and an independently attached project."""
    path = 'M110 100C150 100 170 120 200 120S250 100 290 100'
    spoke = 'M100 110C100 150 100 250 100 290'
    svg = ET.fromstring(
        '<svg xmlns="http://www.w3.org/2000/svg">'
        '<g data-node-id="domain:left"/><g data-node-id="domain:right"/><g data-node-id="project:tool"/>'
        '<g data-connection="domain-bridge" data-from="domain:left" data-to="domain:right">'
        f'<path d="{path}"/><path d="{path}"/></g>'
        '<g data-edge-id="spoke" data-from="domain:left" data-to="project:tool">'
        f'<path d="{spoke}"/><path d="{spoke}"/></g></svg>'
    )
    state = {
        'presentation': {'curves': {'domain:right': [[150, 100], [170, 120], [200, 120], [250, 100]]}},
        'nodes': [
            {'id': 'domain:left', 'kind': 'domain', 'scope': 'personal', 'x': 100, 'y': 100, 'radius': 10},
            {'id': 'domain:right', 'kind': 'domain', 'scope': 'organization', 'x': 300, 'y': 100, 'radius': 10},
            {'id': 'project:tool', 'kind': 'project', 'x': 100, 'y': 300, 'radius': 10},
        ],
        'edges': [],
    }

    return svg, state


class CurveTests(unittest.TestCase):
    """Custom departures keep all geometric checks except uniform spacing on the authored hub."""

    def test_smooth_bridge_between_two_hubs(self) -> None:
        # Arrange
        svg, state = bridge_fixture()

        # Act / Assert
        validate_geometry(svg, state)

    def test_smooth_bridge_must_be_declared(self) -> None:
        # Arrange
        svg, state = bridge_fixture()
        state['presentation']['curves'].clear()

        # Act / Assert
        with self.assertRaisesRegex(AssertionError, 'connection commands'):
            validate_geometry(svg, state)

    def test_bridge_join_matches_approved_control(self) -> None:
        # Arrange
        svg, state = bridge_fixture()
        state['presentation']['curves']['domain:right'][2][0] = 201

        # Act / Assert
        with self.assertRaisesRegex(AssertionError, 'authored controls'):
            validate_geometry(svg, state)

    def test_reflected_handle_cannot_pull_second_segment_inside_circle(self) -> None:
        # Arrange
        svg, state = bridge_fixture()
        state['presentation']['curves']['domain:right'][1] = [0, 150]
        for path in svg[3]:
            path.set('d', 'M110 100C150 100 0 150 200 120S250 100 290 100')

        # Act / Assert
        with self.assertRaisesRegex(AssertionError, 'enters a circle'):
            validate_geometry(svg, state)

    def test_second_segment_must_end_on_hub_boundary(self) -> None:
        # Arrange
        svg, state = bridge_fixture()
        state['nodes'][1]['radius'] = 12

        # Act / Assert
        with self.assertRaisesRegex(AssertionError, 'circle boundary'):
            validate_geometry(svg, state)

    def test_configured_spoke_cannot_be_removed(self) -> None:
        # Arrange
        svg, state = bridge_fixture()
        state['presentation']['curves']['project:tool'] = [[100, 150], [100, 250]]
        svg.remove(svg[4])

        # Act / Assert
        with self.assertRaisesRegex(AssertionError, 'configured curve'):
            validate_geometry(svg, state)


def layered_fixture() -> tuple[ET.Element, dict]:
    """The same complete icon can adorn a hub or project, independently of inventory."""
    svg = ET.fromstring(
        '<svg xmlns="http://www.w3.org/2000/svg"><g data-node-id="domain:team">'
        '<g data-full-icon="true" data-icon="team/hub" transform="scale(2)">'
        '<g data-icon-layer="0"><path d="M0 1L2 3"/></g>'
        '<g data-icon-layer="1" class="icon-orbit reverse" data-icon-seconds="39" data-icon-delay="0">'
        '<circle r="49"/></g></g></g></svg>'
    )
    state = {
        'canvas': {'width': 1800},
        'nodes': [{'id': 'domain:team', 'kind': 'domain', 'icon': 'team/hub', 'radius': 98,
                   'show_in_readme': True}],
        'icons': {'team/hub': {
            'radius': 49,
            'layers': [
                {'elements': [{'geometry': {'shape': 'path'}}]},
                {'motion': {'kind': 'orbit', 'reverse': True, 'seconds': 39},
                 'elements': [{'geometry': {'shape': 'circle'}}]},
            ],
        }},
    }

    return svg, state


class LayeredIconTests(unittest.TestCase):
    """A full icon must replace ordinary ornamentation and follow the selected artwork."""

    def test_complete_domain_icon(self) -> None:
        # Arrange
        svg, state = layered_fixture()

        # Act / Assert
        validate_ornaments(svg, state)

    def test_complete_project_icon_without_legacy_rings(self) -> None:
        # Arrange
        svg, state = layered_fixture()
        state['nodes'][0].update(id='project:tool', kind='project')
        svg[0].set('data-node-id', 'project:tool')

        # Act / Assert
        validate_ornaments(svg, state)

    def test_full_artwork_missing(self) -> None:
        # Arrange
        svg, state = layered_fixture()
        svg[0].remove(svg[0][0])

        # Act / Assert
        with self.assertRaisesRegex(AssertionError, 'full icon'):
            validate_ornaments(svg, state)

    def test_wrong_icon_reference(self) -> None:
        # Arrange
        svg, state = layered_fixture()
        svg[0][0].set('data-icon', 'team/other')

        # Act / Assert
        with self.assertRaisesRegex(AssertionError, 'full icon'):
            validate_ornaments(svg, state)

    def test_radius_controls_scale(self) -> None:
        # Arrange
        svg, state = layered_fixture()
        state['nodes'][0]['radius'] = 90

        # Act / Assert
        with self.assertRaisesRegex(AssertionError, 'icon scale'):
            validate_ornaments(svg, state)

    def test_missing_layer(self) -> None:
        # Arrange
        svg, state = layered_fixture()
        svg[0][0].remove(svg[0][0][0])

        # Act / Assert
        with self.assertRaisesRegex(AssertionError, 'layer inventory'):
            validate_ornaments(svg, state)

    def test_empty_layer(self) -> None:
        # Arrange
        svg, state = layered_fixture()
        svg[0][0][0].remove(svg[0][0][0][0])

        # Act / Assert
        with self.assertRaisesRegex(AssertionError, 'layer geometry'):
            validate_ornaments(svg, state)

    def test_rotation_direction(self) -> None:
        # Arrange
        svg, state = layered_fixture()
        svg[0][0][1].set('class', 'icon-orbit')

        # Act / Assert
        with self.assertRaisesRegex(AssertionError, 'layer animation'):
            validate_ornaments(svg, state)

    def test_wrong_orbit_period(self) -> None:
        # Arrange
        svg, state = layered_fixture()
        svg[0][0][1].set('data-icon-seconds', '40')

        # Act / Assert
        with self.assertRaisesRegex(AssertionError, 'layer timing'):
            validate_ornaments(svg, state)

    def test_static_artwork_has_no_motion(self) -> None:
        # Arrange
        svg, state = layered_fixture()
        svg[0][0][1].attrib = {'data-icon-layer': '1'}

        # Act / Assert
        validate_ornaments(svg, state, motion=False)

    def test_motion_in_static_artwork(self) -> None:
        # Arrange
        svg, state = layered_fixture()

        # Act / Assert
        with self.assertRaisesRegex(AssertionError, 'static layer'):
            validate_ornaments(svg, state, motion=False)


def family_fixture(layout: str) -> tuple[ET.Element, dict]:
    """One published package and one unlinked plan in the same family."""
    url = 'https://www.nuget.org/packages/Example.Lib/'
    plan = {'id': 'Example.Lib.Adapter', 'label': 'Adapter', 'summary': 'Planned support'}
    state = {
        'presentation': {'publication_layout': layout},
        'canvas': {'width': 1800},
        'nodes': [
            {'id': 'publication:example', 'kind': 'publication', 'surface_label': 'Example',
             'family_info': {'planned': [plan]}, 'show_in_readme': True},
            {'id': 'package:Example.Lib', 'kind': 'package', 'url': url, 'label': 'Example.Lib',
             'x': 100, 'y': 200, 'show_in_readme': True},
        ],
        'edges': [{'kind': 'publishes', 'from': 'publication:example', 'to': 'package:Example.Lib',
                   'show_in_readme': True}],
    }
    details = (
        '<g data-node-id="package:Example.Lib" data-node-kind="package" data-package-row="0">'
        f'<a href="{url}"><g transform="translate(100 200)"/></a></g>'
        '<path class="package-connector" d="M100 230V270"/>'
        '<g data-planned="true" data-package-id="Example.Lib.Adapter" data-package-row="1">'
        '<g transform="translate(100 300)"/><text>Adapter</text></g>'
    )
    summary = f'<a href="{url}"><text>1 package / 1 planned</text></a>'
    svg = ET.fromstring(
        '<svg xmlns="http://www.w3.org/2000/svg">'
        f'<g data-module="publications" data-layout="{layout}">'
        '<text>NUGET / 1 PUBLISHED PACKAGE</text><text>EXAMPLE / 1 PLANNED</text>'
        '<g data-node-id="publication:example" data-node-kind="publication">'
        f'{details if layout == "detailed" else summary}</g></g></svg>'
    )

    return svg, state


class FamilyLayoutTests(unittest.TestCase):
    """Neither layout may present a planned package as published."""

    def test_empty_section_is_omitted_when_no_family_is_visible(self) -> None:
        # Arrange
        svg, state = family_fixture('compact')
        state['nodes'].clear()
        state['edges'].clear()
        svg.remove(svg[0])

        # Act / Assert
        validate_publications(svg, state)

    def test_empty_section_cannot_hide_a_visible_family(self) -> None:
        # Arrange
        svg, state = family_fixture('compact')
        svg.remove(svg[0])

        # Act / Assert
        with self.assertRaisesRegex(AssertionError, 'publication layout'):
            validate_publications(svg, state)

    def test_legacy_documentation_preview(self) -> None:
        # Arrange
        path = support.ROOT / 'docs' / 'preview' / 'sourcefield.dark.svg'
        svg = ET.parse(path).getroot()

        # Act / Assert
        validate_publications(svg, {})

    def test_compact_summary_cannot_imply_a_version_without_an_observation(self) -> None:
        # Arrange
        svg, state = family_fixture('compact')
        svg[0][2][0][0].text = '1.0 / 1 package / 1 planned'

        # Act / Assert
        with self.assertRaisesRegex(AssertionError, 'compact caption'):
            validate_publications(svg, state)

    def test_compact_summary_shows_one_verified_version(self) -> None:
        # Arrange
        svg, state = family_fixture('compact')
        state['packages'] = [{'id': 'example.lib', 'version': '2.0'}]
        svg[0][2][0][0].text = '2.0 / 1 package / 1 planned'

        # Act / Assert
        validate_publications(svg, state)

    def test_badge_link_does_not_replace_primary_package_link(self) -> None:
        # Arrange
        svg, state = family_fixture('compact')
        svg[0][2][0].attrib.clear()

        # Act / Assert
        with self.assertRaisesRegex(AssertionError, 'compact links'):
            validate_publications(svg, state)

    def test_missing_badge_icon(self) -> None:
        # Arrange
        svg, state = family_fixture('compact')
        state['nodes'][0]['family_info']['badges'] = [{'label': 'Provider', 'icon': 'team/provider'}]

        # Act / Assert
        with self.assertRaisesRegex(AssertionError, 'family artwork'):
            validate_publications(svg, state)

    def test_detailed_icon_must_match_planned_member(self) -> None:
        # Arrange
        svg, state = family_fixture('detailed')
        state['nodes'][0]['family_info']['package_icons'] = {'Example.Lib.Adapter': 'team/planned'}
        ET.SubElement(svg[0][2][2][0], 'g', {'data-icon': 'team/other'})

        # Act / Assert
        with self.assertRaisesRegex(AssertionError, 'family artwork'):
            validate_publications(svg, state)

    def test_compact_summary(self) -> None:
        # Arrange
        svg, state = family_fixture('compact')

        # Act / Assert
        validate_publications(svg, state)

    def test_detailed_rows(self) -> None:
        # Arrange
        svg, state = family_fixture('detailed')

        # Act / Assert
        validate_publications(svg, state)

    def test_compact_links_must_be_scoped_to_the_family(self) -> None:
        # Arrange
        svg, state = family_fixture('compact')
        svg[0][2][0].set('href', 'https://www.nuget.org/packages/Example.Lib.Adapter/')

        # Act / Assert
        with self.assertRaisesRegex(AssertionError, 'family link'):
            validate_publications(svg, state)

    def test_publication_count_excludes_plans(self) -> None:
        # Arrange
        svg, state = family_fixture('compact')
        svg[0][0].text = 'NUGET / 2 PUBLISHED PACKAGES'

        # Act / Assert
        with self.assertRaisesRegex(AssertionError, 'published count'):
            validate_publications(svg, state)

    def test_missing_plan_heading(self) -> None:
        # Arrange
        svg, state = family_fixture('compact')
        svg[0].remove(svg[0][1])

        # Act / Assert
        with self.assertRaisesRegex(AssertionError, 'planned count'):
            validate_publications(svg, state)

    def test_detailed_plans_require_unlinked_rows(self) -> None:
        # Arrange
        svg, state = family_fixture('detailed')
        ET.SubElement(svg[0][2][2], 'a', {'href': state['nodes'][1]['url']})

        # Act / Assert
        with self.assertRaisesRegex(AssertionError, 'planned row'):
            validate_publications(svg, state)

    def test_family_cannot_drop_published_link(self) -> None:
        # Arrange
        svg, state = family_fixture('detailed')
        svg[0][2][0][0].attrib.clear()

        # Act / Assert
        with self.assertRaisesRegex(AssertionError, 'published row'):
            validate_publications(svg, state)

    def test_ring_centers_must_match_state_coordinates(self) -> None:
        # Arrange
        svg, state = family_fixture('detailed')
        state['nodes'][1]['x'] += 10

        # Act / Assert
        with self.assertRaisesRegex(AssertionError, 'package position'):
            validate_publications(svg, state)

    def test_connector_must_meet_both_rows(self) -> None:
        # Arrange
        svg, state = family_fixture('detailed')
        svg[0][2][1].set('d', 'M100 225V270')

        # Act / Assert
        with self.assertRaisesRegex(AssertionError, 'connector'):
            validate_publications(svg, state)

    def test_missing_detailed_plan(self) -> None:
        # Arrange
        svg, state = family_fixture('detailed')
        svg[0][2].remove(svg[0][2][2])

        # Act / Assert
        with self.assertRaisesRegex(AssertionError, 'row inventory'):
            validate_publications(svg, state)


if __name__ == '__main__':
    unittest.main()
