"""Validate generated geometry and animation inventory independently of test discovery.

Why Python: Check the producer's public SVG against the graph without using its Rust code.
"""

from __future__ import annotations

import json
import math
import re
import xml.etree.ElementTree as ET
from pathlib import Path

from sourcefield_tools.release_lines import ReleaseLine, release_families, validate_release_section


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


def _links(element: ET.Element) -> list[str]:
    """Collect outbound destinations only, excluding local vector resources."""
    # WHY: SVG 1.1 aliases must count as destinations even when an SVG 2 href is also present.
    return [
        value for child in element.iter() for key, value in child.attrib.items()
        if key.rsplit('}', 1)[-1] == 'href'
    ]


def _validate_rows(
    family: ET.Element, members: dict, plans: list, scale: float, releases: list[ReleaseLine]
) -> None:
    """Compare detailed row identity, link targets and consecutive ring boundaries."""
    rows = [e for e in family.iter() if 'data-package-row' in e.attrib]
    published = [e.get('data-node-id') for e in rows if e.get('data-node-kind') == 'package']
    planned = [e.get('data-package-id') for e in rows if e.get('data-planned') == 'true']
    require(len(rows) == len(members) + len(plans) and published == list(members)
            and planned == [entry['id'] for entry in plans], 'detailed package row inventory differs')
    lines = [numbers(e.get('d', '')) for e in family.iter() if e.get('class') == 'package-connector']
    require(len(lines) == max(len(rows) - 1, 0), 'expected one connector between adjacent rows')

    previous = None
    for index, row in enumerate(rows):
        require(row.get('data-package-row') == str(index), 'detailed row order changed')
        transforms = (element.get('transform', '') for element in row.iter())
        center = numbers(next((t for t in transforms if t.startswith('translate(')), ''))
        require(len(center) == 2, 'missing package position')
        x, y = center
        if row.get('data-planned') == 'true':
            require('data-node-id' not in row.attrib and not _links(row), 'planned row cannot be linked')
            if releases:
                validate_release_section(row, releases, row.attrib['data-package-id'], {}, None, None)
        else:
            key = row.attrib['data-node-id']
            member = members[key]
            links = [member['url']]
            if releases:
                links.extend(
                    validate_release_section(row, releases, member['label'], {key: member}, member['url'], None)
                )

            require(_links(row) == links, 'published row must link its own package')
            require(math.dist([x * scale, y * scale], [member['x'], member['y']]) < .01,
                    'package position differs from state')

        if previous is not None:
            line = lines[index - 1]
            require(x == previous[0] and y > previous[1] + 60 and len(line) == 3
                    and math.dist(line, [x, previous[1] + 30, y - 30]) < .01,
                    'package connector misses the preceding or following ring')

        previous = (x, y)


def _caption(members: dict, plans: int, versions: dict) -> str:
    """Only complete version coverage authorizes a version caption for the family."""
    count = len(members)
    if count == 0:
        if plans:
            return f"{plans} package{'s' if plans != 1 else ''} planned"

        return '0 packages'

    observed = {versions.get(member['label'].casefold()) for member in members.values()}
    parts = []
    if all(value and value.strip() for value in observed):
        parts.append(next(iter(observed)) if len(observed) == 1 else 'Mixed versions')

    parts.append(f"{count} package{'s' if count != 1 else ''}")
    if plans:
        parts.append(f'{plans} planned')

    return ' / '.join(parts)


def _validate_card(
    group: ET.Element, node: dict, members: dict, versions: dict, releases: list[ReleaseLine]
) -> None:
    """Verify the primary package and badge destinations in display order."""
    require(not any('data-package-row' in child.attrib for child in group.iter()),
            'compact families must not include package rows')
    info = node.get('family_info', {})
    plans = len(info.get('planned', []))
    links = [node['url']] if node.get('url') else []
    by_name = {item['label'].casefold(): item['url'] for item in members.values()}
    primary = by_name.get(node.get('label', '').casefold(), next(iter(by_name.values()), None))
    if releases:
        links.extend(validate_release_section(group, releases, node['label'], members, primary, plans))
    else:
        caption = _caption(members, plans, versions)
        require(any(child.text == caption and child.tag.rsplit('}', 1)[-1] == 'text' for child in group.iter()),
                'compact caption differs from family observations')
        if primary:
            links.append(primary)

    for badge in info.get('badges', []):
        target = members.get(f"package:{badge['package']}") if badge.get('package') else None
        if target is not None:
            links.append(target['url'])

    require(_links(group) == links, 'compact links differ from selected family and badges')


def _family_artwork(node: dict, members: dict, project: dict | None, layout: str) -> list[tuple[str, float]]:
    """Resolve artwork in display order, using the design radius at each occurrence."""
    info = node.get('family_info', {})
    if layout == 'detailed':
        icons = info.get('package_icons', {})
        names = [item['label'] for item in members.values()]
        names.extend(plan['id'] for plan in info.get('planned', []))

        return [(icons[name], 30.0) for name in names if name in icons]

    artwork = []
    if project and project.get('domain') == node.get('domain') and project.get('icon'):
        artwork.append((project['icon'], 49.0))

    artwork.extend((badge['icon'], 13.6) for badge in info.get('badges', []) if badge.get('icon'))

    return artwork


def _validate_artwork(group: ET.Element, expected: list[tuple[str, float]], catalog: dict, motion: bool) -> None:
    """Check all reused motifs, including their independently scaled layers."""
    rendered = [element for element in group.iter() if 'data-icon' in element.attrib]
    require([e.attrib['data-icon'] for e in rendered] == [key for key, _ in expected],
            'family artwork differs from selected icons')

    for (key, radius), element in zip(expected, rendered):
        definition = catalog.get(key, {})
        if definition.get('layers'):
            require(element.get('data-full-icon') == 'true', 'expected full family artwork')
            _validate_full_icon(element, key, definition, radius, motion)


def validate_publications(svg: ET.Element, state: dict, *, motion: bool = True) -> None:
    """Check compact and detailed families against the same published and planned inventory."""
    layout = state.get('presentation', {}).get('publication_layout', 'legacy')
    releases = release_families(state)
    sections_with_lines = sum(e.get('data-section') == 'release-lines' for e in svg.iter())
    if layout == 'legacy':
        require(not sections_with_lines, 'unexpected release section in legacy presentation')
        validate_packages(svg)
        return

    visible = {node['id']: node for node in state['nodes'] if node['show_in_readme']}
    families = {key: {} for key, node in visible.items() if node['kind'] == 'publication'}
    sections = [e for e in svg.iter() if e.get('data-module') == 'publications']
    if not sections and not families and layout in ('compact', 'detailed'):
        require(not sections_with_lines, 'unexpected release section outside a family')
        return

    require(layout in ('compact', 'detailed') and len(sections) == 1 and sections[0].get('data-layout') == layout,
            'rendered publication layout differs from state')
    section = sections[0]
    groups = [e for e in section.iter() if e.get('data-node-kind') == 'publication']
    require(len(groups) == len(families) and {e.get('data-node-id') for e in groups} == set(families),
            'visible publication families differ from state')

    for edge in state['edges']:
        if (edge['kind'] == 'publishes' and edge['show_in_readme']
                and edge['from'] in families and edge['to'] in visible):
            families[edge['from']][edge['to']] = visible[edge['to']]

    versions = {item['id'].casefold(): item.get('version') for item in state.get('packages', [])}
    planned = 0
    expected_sections = 0
    for group in groups:
        key = group.attrib['data-node-id']
        node = visible[key]
        members = families[key]
        plans = node.get('family_info', {}).get('planned', [])
        planned += len(plans)
        active = releases.get(key, [])
        if active:
            expected_sections += 1 if layout == 'compact' else len(members) + len(plans)
        else:
            approved = {member['url'] for member in members.values()}
            if node.get('url'):
                approved.add(node['url'])

            require(set(_links(group)) <= approved, 'family link is not an approved destination')

        if layout == 'detailed':
            _validate_rows(group, members, plans, state['canvas']['width'] / 1800, active)
            if active:
                links = [node['url']]
                for row in group.iter():
                    if 'data-package-row' in row.attrib:
                        links.extend(_links(row))

                require(_links(group) == links, 'family link is not an approved destination')
        else:
            _validate_card(group, node, members, versions, active)

        project = visible.get(key.replace('publication:', 'project:', 1))
        expected = _family_artwork(node, members, project, layout)
        _validate_artwork(group, expected, state.get('icons', {}), motion)

    require(sections_with_lines == expected_sections, 'unexpected release section outside its assigned family')
    headings = [e.text for e in section if e.tag.rsplit('}', 1)[-1] == 'text' and e.text]
    count = sum(map(len, families.values()))
    suffix = 'PACKAGE' if count == 1 else 'PACKAGES'
    require(f'NUGET / {count} PUBLISHED {suffix}' in headings, 'published count differs from visible packages')
    counts = [title.split(' / ')[-1] for title in headings if title.endswith(' PLANNED')]
    require(counts == ([f'{planned} PLANNED'] if planned else []), 'planned count differs from family inventory')


def validate_projection(svg: ET.Element, state: dict, *, motion: bool) -> None:
    """Apply identical checks to a release fixture or one already parsed consumer SVG."""
    validate_geometry(svg, state)
    validate_ornaments(svg, state, motion=motion)
    validate_publications(svg, state, motion=motion)


def validate_presentation(assets: Path) -> None:
    """Check all three actual generated flavors at an explicit asset directory."""
    state = json.loads((assets / 'profile-state.json').read_text(encoding='utf-8'))
    require(state.get('schema_version') == 3, 'presentation state requires schema_version 3')

    for flavor in ('dark', 'light', 'static'):
        svg = ET.parse(assets / f'sourcefield.{flavor}.svg').getroot()
        validate_projection(svg, state, motion=flavor != 'static')
