"""Verify opt-in NuGet release lines against public ownership and visible SVG content.

Why Python: Independently derive release labels and links from evidence at publication time.
"""

from __future__ import annotations

import re
import xml.etree.ElementTree as ET
from dataclasses import dataclass

_REPOSITORY = re.compile(r'https://github\.com/([a-zA-Z0-9-]+/(?!\.{1,2}$)[a-zA-Z0-9_.-]+)')
_PACKAGE = re.compile(r'[a-z0-9_]+(?:[.-][a-z0-9_]+)*')
_VERSION = re.compile(r'(?:0|[1-9][0-9]{0,9})(?:\.(?:0|[1-9][0-9]{0,9})){2}(?:\.[1-9][0-9]{0,9})?')


@dataclass(frozen=True)
class ReleaseLine:
    """One validated package major with its independent framework and registry evidence."""

    major: int
    framework: str
    versions: dict[str, str]

    def reading(self, members: list[str], planned: bool, single: bool) -> tuple[str, bool]:
        """Only complete agreement among the represented packages authorizes a version link."""
        if planned:
            return ('Planned' if single else f'{self.major}.x planned'), False

        observed = [self.versions[key] for key in members if key in self.versions]
        if not observed:
            return f'{self.major}.x missing', False

        if len(observed) != len(members):
            return f'{self.major}.x partial', False

        if len(set(observed)) != 1:
            return f'{self.major}.x mixed', False

        return observed[0], True


def _object(raw: object, section: str) -> dict:
    """Reject explicit null and arrays where an omitted JSON object defaults to an empty map."""
    if isinstance(raw, dict):
        return raw

    raise AssertionError(f'{section} must be a map')


def _normalized(value: object, major: int) -> bool:
    """Check the canonical lowercase NuGet link segment independently of the renderer."""
    if not isinstance(value, str) or len(value) > 64:
        return False

    core, separator, label = value.partition('-')
    if not _VERSION.fullmatch(core):
        return False

    if separator:
        for part in label.split('.'):
            if not re.fullmatch(r'[a-z0-9-]+', part):
                return False

            if len(part) > 1 and part.startswith('0') and part.isdigit():
                return False

    parts = core.split('.')

    return int(parts[0]) == major and all(int(part) <= 2_147_483_647 for part in parts)


def _line(raw: dict, previous: int, published: set[str]) -> ReleaseLine:
    """Validate an individual line before interpreting its version map or comparing numbers."""
    if not isinstance(raw, dict) or raw.keys() - {'major', 'frameworks', 'versions'}:
        raise AssertionError('invalid release line fields')

    major = raw.get('major')
    frameworks = raw.get('frameworks')
    versions = raw.get('versions', {})
    if type(major) is not int or not 0 <= major < previous:
        raise AssertionError('release majors must be descending, distinct and within 0..999')

    if (not isinstance(frameworks, list) or not 1 <= len(frameworks) <= 4
            or any(type(value) is not int or not 1 <= value <= 999 for value in frameworks)
            or frameworks != sorted(set(frameworks))):
        raise AssertionError('release frameworks must be one to four ascending distinct majors')

    for name, value in _object(versions, 'release versions').items():
        if not isinstance(name, str) or len(name) > 100 or not _PACKAGE.fullmatch(name) or name not in published:
            raise AssertionError('release version requires a lowercase ID from the published family')

        if not _normalized(value, major):
            raise AssertionError('expected a normalized release version matching its major')

    return ReleaseLine(major, '.NET ' + ' / '.join(map(str, frameworks)), versions)


def release_families(state: dict) -> dict[str, list[ReleaseLine]]:
    """Bind release evidence to visible opted-in publications and their own package edges."""
    evidence = _object(state.get('release_lines', {}), 'release lines')
    if not evidence:
        return {}

    nodes = {item['id']: item for item in state['nodes'] if item['show_in_readme']}
    published: dict[str, set[str]] = {}
    for edge in state['edges']:
        member = nodes.get(edge['to'])
        if edge['kind'] == 'publishes' and edge['show_in_readme'] and member and member['kind'] == 'package':
            published.setdefault(edge['from'], set()).add(member['label'].lower())

    remaining = set(evidence)
    result: dict[str, list[ReleaseLine]] = {}
    for key, node in nodes.items():
        if node['kind'] != 'publication' or node.get('family_info', {}).get('release_policy') is not True:
            continue

        match = _REPOSITORY.fullmatch(node.get('url') or '')
        if not match:
            raise AssertionError('release policy requires a public GitHub repository')

        repository = match[1]
        if repository not in evidence:
            continue

        if repository not in remaining:
            raise AssertionError('release repository belongs to multiple families')

        remaining.remove(repository)
        lines = evidence[repository]
        if not isinstance(lines, list) or not 1 <= len(lines) <= 4:
            raise AssertionError('expected one to four release lines per repository')

        result[key] = []
        previous = 1000
        members = published.get(key, set())
        for entry in lines:
            line = _line(entry, previous, members)
            result[key].append(line)
            previous = line.major

    if remaining:
        raise AssertionError('unexpected release repository outside opted-in families')

    return result


def _tag(element: ET.Element) -> str:
    """Accept the generated SVG namespace and namespace-free test fragments."""
    return element.tag.rsplit('}', 1)[-1]


def _part(row: ET.Element, part: str, expected: str) -> None:
    """Compare visible text exactly, rejecting hidden substitutes in nested elements."""
    matches = [child for child in row if child.get('data-part') == part]
    if len(matches) != 1 or _tag(matches[0]) != 'text' or len(matches[0]) or matches[0].text != expected:
        raise AssertionError(f'release {part} label differs from evidence')


def _link(row: ET.Element, target: str | None, label: str | None = None) -> None:
    """Require a single explicit destination or an entirely unlinked row."""
    if not target:
        if _tag(row) != 'g' or row.get('href') is not None:
            raise AssertionError('expected an unlinked release row')

        return

    if _tag(row) != 'a' or row.get('href') != target:
        raise AssertionError('release version link differs from the package or observation')

    if label and (row.get('aria-label') != label or row.get('rel') != 'noopener noreferrer'
                  or row.get('target') != '_blank'):
        raise AssertionError('release version link lacks its accessible name or safe anchor attributes')


def validate_release_section(
    parent: ET.Element, lines: list[ReleaseLine], name: str, members: dict, primary: str | None, plans: int | None
) -> list[str]:
    """Check compact or detailed release rows and return the exact allowed links in document order."""
    sections = [child for child in parent if child.get('data-section') == 'release-lines']
    if len(sections) != 1 or _tag(sections[0]) != 'g':
        raise AssertionError('expected one release section directly inside its assigned row or family')

    rows = [child for child in sections[0] if _tag(child) != 'path']
    compact = plans is not None
    if len(rows) != len(lines) + int(compact):
        raise AssertionError('release row count differs from active majors')

    links = []
    identifiers = []
    for member in members.values():
        identifier = member['label'].lower()
        canonical = f'https://www.nuget.org/packages/{identifier}'
        if ((member.get('url') or '').removesuffix('/').lower() != canonical
                or member['id'] != f"package:{member['label']}"):
            raise AssertionError('release version link requires its canonical NuGet package')

        identifiers.append(identifier)

    if compact:
        total = len(identifiers) or plans
        caption = f"{total} package{'s' if total != 1 else ''}"
        if identifiers and plans:
            caption += f' / {plans} planned'

        count = rows.pop(0)
        _part(count, 'count', caption)
        _link(count, primary)
        if primary:
            links.append(primary)

        accessible = f'{name}, {caption}'
    else:
        accessible = f'{name} on NuGet' if identifiers else f'{name} (planned)'

    planned = not identifiers and (not compact or bool(plans))
    for row, line in zip(rows, lines, strict=True):
        version, verified = line.reading(identifiers, planned, len(lines) == 1)
        _part(row, 'version', version)
        _part(row, 'framework', line.framework)
        description = f'{version} for {line.framework}'
        accessible += f', {description}'
        if verified:
            if not primary:
                raise AssertionError('release version link requires a primary package')

            target = f"{primary.removesuffix('/')}/{version}/"
            _link(row, target, f'{name} {description}')
            links.append(target)
        else:
            _link(row, None)

    parts = [child.get('data-part') for child in sections[0].iter() if _tag(child) == 'text']
    expected = (['count'] if compact else []) + ['version', 'framework'] * len(lines)
    if parts != expected:
        raise AssertionError('release text inventory differs from the active lines')

    if parent.get('aria-label') != accessible:
        raise AssertionError('accessible release label differs from visible observations')

    return links
