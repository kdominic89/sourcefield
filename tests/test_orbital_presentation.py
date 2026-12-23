"""Verify configurable field artwork against independent state facts.

Why Python: Generated SVG projections need checks independent of the Rust renderer.
"""

import unittest
import xml.etree.ElementTree as ET

# Bootstrap uninstalled tooling so discovery and direct execution share module identities.
import support
from sourcefield_tools.presentation import (
    validate_geometry,
    validate_ornaments,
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
