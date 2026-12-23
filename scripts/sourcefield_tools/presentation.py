"""Validate generated geometry and animation inventory independently of test discovery.

Why Python: Check the producer's public SVG against the graph without using its Rust code.
"""

from __future__ import annotations

import json
import math
import re
import xml.etree.ElementTree as ET
from pathlib import Path


def numbers(value: str) -> list[float]:
    """Read the renderer's numeric path notation without interpreting arbitrary SVG."""
    return [float(part) for part in re.findall(r'-?\d+(?:\.\d+)?(?:[eE][+-]?\d+)?', value)]


def require(condition: bool, message: str) -> None:
    """Reject an invariant violation with context suitable for a candidate-build report."""
    if not condition:
        raise AssertionError(message)


def _connection_points(group: ET.Element, controls: list) -> list[tuple[float, float]]:
    """Read the exact emitted cubic syntax, including the optional smooth bridge join."""
    paths = list(group)
    require(len(paths) == 2 and paths[0].get('d') == paths[1].get('d'),
            'base and animated connection geometry must agree')
    path = paths[0].get('d', '')
    smooth = len(controls) == 4 and group.get('data-connection') == 'domain-bridge'
    commands = re.sub(r'[-+0-9.eE,\s]', '', path)
    require(commands == ('MCS' if smooth else 'MC'), 'connection commands differ from the selected curve')
    values = numbers(path)
    require(len(values) == (12 if smooth else 8) and all(math.isfinite(value) for value in values),
            'connection requires finite cubic coordinates')
    points = list(zip(values[::2], values[1::2]))

    if controls:
        require(len(controls) == len(points) - 2
                and all(math.dist(a, b) < .001 for a, b in zip(controls, points[1:-1])),
                'connection geometry differs from authored controls')

    if smooth:
        # SVG S reflects the preceding handle through the join to start the second cubic.
        handle, join = points[2:4]
        points.insert(4, (2 * join[0] - handle[0], 2 * join[1] - handle[1]))

    return points


def _check_clearance(points: list[tuple[float, float]], centers: list, radii: list) -> None:
    """Sample each segment separately to catch curves crossing either endpoint disk."""
    for start in range(0, len(points) - 1, 3):
        curve = points[start:start + 4]
        for index in range(501):
            t = index / 500
            weights = ((1 - t) ** 3, 3 * (1 - t) ** 2 * t, 3 * (1 - t) * t * t, t ** 3)
            point = tuple(sum(p[axis] * w for p, w in zip(curve, weights)) for axis in (0, 1))
            require(all(math.dist(point, center) >= radius - .00001
                        for center, radius in zip(centers, radii)), 'connection enters a circle')


def validate_geometry(svg: ET.Element, state: dict) -> None:
    """Verify ownership endpoints, circle clearance and evenly fitted automatic personal ports."""
    curves = state.get('presentation', {}).get('curves', {})
    custom_hubs = set()
    nodes = {node['id']: node for node in state['nodes']}

    rendered = {element.get('data-node-id'): element for element in svg.iter()
                if element.get('data-node-id')}

    pairs = [element for element in svg.iter()
             if element.get('data-edge-id') or element.get('data-connection') == 'domain-bridge']

    departures: dict[str, list[float]] = {}

    for group in pairs:
        identifiers = (group.get('data-from'), group.get('data-to'))
        require(all(identifier in nodes and identifier in rendered for identifier in identifiers),
                'connection endpoints must reference rendered state nodes')
        endpoints = [nodes[identifier] for identifier in identifiers]
        centers = [(node['x'], node['y']) for node in endpoints]
        radii = [node['radius'] for node in endpoints]
        controls = curves.get(identifiers[1], [])
        if controls:
            custom_hubs.add(identifiers[0])

        points = _connection_points(group, controls)
        for tip, handle, center, radius in ((points[0], points[1], centers[0], radii[0]),
                                            (points[-1], points[-2], centers[1], radii[1])):
            require(abs(math.dist(tip, center) - radius) < .00001,
                    'connection must end on the circle boundary')
            ray = (tip[0] - center[0], tip[1] - center[1])
            tangent = (handle[0] - tip[0], handle[1] - tip[1])
            denominator = math.hypot(*ray) * math.hypot(*tangent)
            require(denominator > 0, 'connection must have a nonzero outward endpoint tangent')
            alignment = sum(a * b for a, b in zip(ray, tangent)) / denominator
            require(alignment > .99999, 'connection tangent must point radially outward')

        _check_clearance(points, centers, radii)

        if endpoints[0].get('scope') == 'personal':
            departures.setdefault(identifiers[0], []).append(
                math.atan2(points[0][1] - centers[0][1], points[0][0] - centers[0][0]))

    actual_edges = {(group.get('data-from'), group.get('data-to')) for group in pairs}
    expected_edges = {(edge['from'], edge['to']) for edge in state['edges']
                      if edge.get('show_in_readme') and edge['kind'] == 'contains'
                      and nodes[edge['from']]['kind'] == 'domain'
                      and nodes[edge['to']]['kind'] == 'project'
                      and nodes[edge['from']]['show_in_readme'] and nodes[edge['to']]['show_in_readme']}

    require(expected_edges.issubset(actual_edges), 'visible ownership connections are missing')

    require(set(curves).issubset({target for _, target in actual_edges}), 'configured curve is missing')

    for source, angles in departures.items():
        # A manually positioned departure intentionally changes spacing on this hub only.
        if source in custom_hubs:
            continue

        angles.sort()
        if len(angles) < 2:
            continue

        for index, angle in enumerate(angles):
            gap = (angles[(index + 1) % len(angles)] - angle) % math.tau
            require(abs(gap - math.tau / len(angles)) < .000001, 'personal departures are not evenly distributed')


def _validate_layer(layer: ET.Element, definition: dict, motion: bool) -> None:
    """Validate ordered typed primitives and motion independently of browser CSS."""
    expected = [item['geometry']['shape'] for item in definition['elements']]
    require([item.tag.rsplit('}', 1)[-1] for item in layer] == expected, 'icon layer geometry differs')
    timing = definition.get('motion') if motion else None
    if not timing:
        require(all(name not in layer.attrib for name in ('class', 'data-icon-seconds', 'data-icon-delay')),
                'static layer unexpectedly carries motion')
        return

    kind = timing['kind']
    animation = 'icon-signal-wave' if kind == 'signal' else f'icon-{kind}'
    if timing.get('reverse'):
        animation += ' reverse'

    require(layer.get('class') == animation, 'icon layer animation differs')
    require(float(layer.get('data-icon-seconds', 'nan')) == timing['seconds']
            and float(layer.get('data-icon-delay', 'nan')) == timing.get('delay', 0),
            'icon layer timing differs')


def _validate_full_icon(group: ET.Element, key: str, definition: dict, radius: float, motion: bool) -> None:
    """Bind the rendered full icon to the catalog entry and independently selected radius."""
    require(group.get('data-icon') == key, 'full icon reference differs from node')
    transform = group.get('transform', '')
    scale = re.fullmatch(r'scale\(([^()]+)\)', transform)
    require(definition['radius'] > 0 and scale is not None
            and math.isclose(float(scale[1]), radius / definition['radius'], rel_tol=1e-6),
            'icon scale differs from state radius')
    layers = definition['layers']
    require([element.get('data-icon-layer') for element in group] == [str(i) for i in range(len(layers))],
            'icon layer inventory differs from definition')

    for element, layer in zip(group, layers):
        _validate_layer(element, layer, motion)


def validate_ornaments(svg: ET.Element, state: dict, *, motion: bool = True) -> None:
    """Check selected full art or legacy rings and domain-scoped signals."""
    scale = state.get('canvas', {}).get('width', 1800) / 1800
    catalog = state.get('icons', {})
    visible = [node for node in state['nodes'] if node['show_in_readme']]
    nodes = {element.get('data-node-id'): element for element in svg.iter() if element.get('data-node-id')}

    for node in visible:
        if node['kind'] not in ('domain', 'project'):
            continue

        require(node['id'] in nodes, 'visible field node is missing')
        element = nodes[node['id']]
        key = node.get('icon')
        definition = catalog.get(key, {})
        full = [child for child in element.iter() if child.get('data-full-icon') == 'true']
        if definition.get('layers'):
            require(len(full) == 1, 'expected exactly one full icon')
            _validate_full_icon(full[0], key, definition, node['radius'] / scale, motion)
            continue

        require(not full, 'unexpected full icon on legacy node')
        if node['kind'] == 'project':
            rings = {child.get('data-project-ring'): child for child in element.iter()
                     if child.get('data-project-ring')}

            require(set(rings) == {'outer', 'middle'}, 'project requires independent rings')
            require(rings['outer'].get('class') == 'rotate', 'outer ring direction changed')
            require(rings['middle'].get('class') == 'rotate reverse', 'middle ring direction changed')
            continue

        organization = node.get('scope') == 'organization'
        kind = 'package' if organization else 'project'
        satellite = 'nuget-package' if organization else 'personal-project'
        expected = sum(other['kind'] == kind and other.get('domain') == node.get('domain') for other in visible)
        signals = [child for child in element.iter() if child.get('data-satellite') == satellite]
        require(len(signals) == expected, 'orbital signals must match their owning domain inventory')
        require(len({child.get('data-signal-delay') for child in signals}) == expected,
                'signal timing must be distinct within each domain')

    if any(element.get('data-connection') == 'domain-bridge' for element in svg.iter()):
        gradient = next((element for element in svg.iter() if element.get('id') == 'bridge-gradient'), None)
        require(gradient is not None, 'ownership bridge gradient is missing')
        require([child.get('stop-color') for child in gradient] ==
                ['#4DE7C2', '#8B7CFF', '#D582FF', '#FFB86B'], 'ownership bridge gradient changed')


def validate_packages(svg: ET.Element) -> None:
    """Check publication connectors and alternating rings independently of group counts."""
    packages = [element for element in svg.iter() if element.get('data-node-kind') == 'package']
    lines = [numbers(element.get('d', '')) for element in svg.iter() if element.get('class') == 'package-connector']
    require(len(lines) == len(packages), 'every package requires one incoming connector')
    previous = None

    for package in packages:
        glyph = next(element for element in package.iter() if element.get('transform', '').startswith('translate('))
        x, y = numbers(glyph.get('transform'))
        orbit = next(element for element in glyph if element.get('data-package-row') is not None)
        row = int(orbit.get('data-package-row'))
        require(orbit.get('class') == ('rotate reverse' if row % 2 else 'rotate'), 'package ring direction changed')
        candidates = [line for line in lines if len(line) == 3 and line[0] == x and line[2] == y - 16]
        require(len(candidates) == 1 and candidates[0][1] < candidates[0][2], 'package connector misses its ring')
        if row:
            require(previous is not None and previous[0] == x and candidates[0][1] == previous[1] + 16,
                    'package connector does not start on the preceding ring')

        previous = (x, y)


def validate_projection(svg: ET.Element, state: dict, *, motion: bool) -> None:
    """Apply identical checks to a release fixture or one already parsed consumer SVG."""
    validate_geometry(svg, state)
    validate_ornaments(svg, state, motion=motion)
    validate_packages(svg)


def validate_presentation(assets: Path) -> None:
    """Check all three actual generated flavors at an explicit asset directory."""
    state = json.loads((assets / 'profile-state.json').read_text(encoding='utf-8'))
    require(state.get('schema_version') == 3, 'presentation state requires schema_version 3')

    for flavor in ('dark', 'light', 'static'):
        svg = ET.parse(assets / f'sourcefield.{flavor}.svg').getroot()
        validate_projection(svg, state, motion=flavor != 'static')
