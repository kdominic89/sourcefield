"""Protect release-line evidence and target links independently of native rendering.

Why Python: Exercise the publication gate with synthetic graph and XML inputs.
"""

import json
import unittest
import xml.etree.ElementTree as ET

# Bootstrap uninstalled tools before importing the publication checks.
from support import temporary_workspace

import validate_artifact
from sourcefield_tools.presentation import validate_presentation, validate_publications

REPOSITORY = 'team/Example.Lib'
PROJECT = f'https://github.com/{REPOSITORY}'
PACKAGE = 'https://www.nuget.org/packages/Example.Lib/'
ADAPTER = 'https://www.nuget.org/packages/Example.Lib.Adapter/'


def fixture(
    *, detailed: bool = False, planned: bool = False, version: str = '11.2.3',
) -> tuple[ET.Element, dict]:
    """Two active lines of one published package, or a single not-yet-published plan."""
    name = 'Example.Lib'
    family = {'id': 'publication:example', 'kind': 'publication', 'label': name, 'domain': 'team',
              'url': PROJECT, 'family_info': {'release_policy': True}, 'show_in_readme': True}
    active = [{'major': 11, 'frameworks': [10, 11]}]
    state = {
        'schema_version': 3,
        'canvas': {'width': 1800},
        'presentation': {'publication_layout': 'detailed' if detailed else 'compact'},
        'nodes': [family],
        'edges': [],
        'packages': [],
        'release_lines': {REPOSITORY: active},
    }

    svg = ET.fromstring('<svg xmlns="http://www.w3.org/2000/svg"><g data-module="publications"/></svg>')
    section = svg[0]
    section.set('data-layout', state['presentation']['publication_layout'])
    if planned:
        family['family_info']['planned'] = [{'id': name, 'label': 'Library', 'summary': 'Planned support'}]
        ET.SubElement(section, 'text').text = 'NUGET / 0 PUBLISHED PACKAGES'
        ET.SubElement(section, 'text').text = 'LIB / 1 PLANNED'
    else:
        add_package(state, name, PACKAGE)
        active[0]['versions'] = {'example.lib': version}
        active.append({'major': 9, 'frameworks': [8]})
        ET.SubElement(section, 'text').text = 'NUGET / 1 PUBLISHED PACKAGE'

    group = ET.SubElement(section, 'g', {'data-node-id': family['id'], 'data-node-kind': 'publication'})
    ET.SubElement(group, 'a', {'href': PROJECT})
    parent = group
    if detailed:
        parent = ET.SubElement(group, 'g', {'data-package-row': '0'})
        if planned:
            parent.attrib.update({'data-planned': 'true', 'data-package-id': name})
            anchor = parent
        else:
            parent.attrib.update({'data-node-kind': 'package', 'data-node-id': f'package:{name}'})
            anchor = ET.SubElement(parent, 'a', {'href': PACKAGE})

        ET.SubElement(anchor, 'g', {'transform': 'translate(100 200)'})

    lines = ET.SubElement(parent, 'g', {'data-section': 'release-lines'})
    if not detailed:
        count = ET.SubElement(lines, 'g') if planned else ET.SubElement(lines, 'a', {'href': PACKAGE})
        ET.SubElement(count, 'text', {'data-part': 'count', 'class': 'mono'}).text = '1 package'

    qualifier = ' (planned)' if planned else ' on NuGet'
    base = name + (qualifier if detailed else ', 1 package')
    suffix = 'Planned for .NET 10 / 11' if planned else f'{version} for .NET 10 / 11, 9.x missing for .NET 8'
    parent.set('aria-label', f'{base}, {suffix}')
    if planned:
        add_line(lines, 'Planned', '.NET 10 / 11')
    else:
        add_line(lines, version, '.NET 10 / 11', PACKAGE)
        add_line(lines, '9.x missing', '.NET 8')

    return svg, state


def add_package(state: dict, name: str, url: str) -> None:
    """Bind the visible package to one graph family and a known registry owner."""
    key = f'package:{name}'
    state['nodes'].append({'id': key, 'kind': 'package', 'label': name, 'url': url, 'show_in_readme': True,
                           'x': 100, 'y': 200})

    state['edges'].append({'kind': 'publishes', 'from': 'publication:example', 'to': key, 'show_in_readme': True})
    state['packages'].append({'id': name, 'owner': 'team', 'version': '11.2.3'})


def add_line(group: ET.Element, label: str, frameworks: str, package: str = '') -> None:
    """Create one visible release row independently of the validator."""
    row = ET.SubElement(group, 'g')
    if package:
        row.tag = 'a'
        row.attrib.update({'href': f'{package}{label}/', 'rel': 'noopener noreferrer', 'target': '_blank',
                           'aria-label': f'Example.Lib {label} for {frameworks}'})

    ET.SubElement(row, 'text', {'data-part': 'version', 'class': 'mono'}).text = label
    ET.SubElement(row, 'text', {'data-part': 'framework'}).text = frameworks


def split_versions(label: str) -> tuple[ET.Element, dict]:
    """Independently construct a partial or mixed compact family."""
    svg, state = fixture()
    add_package(state, 'Example.Lib.Adapter', ADAPTER)
    svg[0][0].text = 'NUGET / 2 PUBLISHED PACKAGES'
    family = svg[0][-1]
    family[1][0][0].text = '2 packages'
    family.set('aria-label', f'Example.Lib, 2 packages, {label} for .NET 10 / 11, 9.x missing for .NET 8')
    line = family[-1][1]
    line.attrib.clear()
    line.tag = 'g'
    line[0].text = label

    return svg, state


def policy_config(state: dict) -> dict:
    """Bind the final state to one explicitly approved GitHub repository and NuGet owner."""
    state['stats'] = {'package_count': 1}
    config = {
        'projects': [{'id': 'example', 'domain': 'team', 'repository': REPOSITORY, 'visibility': 'public',
                      'show_in_readme': True}],
        'publications': [{'id': 'example', 'domain': 'team', 'owner': 'team', 'packages': [{'id': 'Example.Lib'}],
                          'family_info': {'release_policy': True}}],
    }

    return config


class ReleasePresentationTests(unittest.TestCase):
    """Distinguish common, mixed, partial, missing and planned observations."""

    def test_compact_verified_version_and_missing_line(self) -> None:
        """A missing older version never inherits the current published version."""
        # Arrange
        svg, state = fixture()

        # Act / Assert
        validate_publications(svg, state)

    def test_detailed_package_links_to_its_own_release(self) -> None:
        """Detailed lines link each observation without duplicating package rows."""
        # Arrange
        svg, state = fixture(detailed=True)

        # Act / Assert
        validate_publications(svg, state)

    def test_planned_family_has_no_nuget_links(self) -> None:
        """Planned-only counts remain separate from the published inventory."""
        # Arrange
        svg, state = fixture(planned=True)

        # Act / Assert
        validate_publications(svg, state)

    def test_detailed_planned_row_without_links(self) -> None:
        """A planned row still carries its independently acquired framework evidence."""
        # Arrange
        svg, state = fixture(detailed=True, planned=True)

        # Act / Assert
        validate_publications(svg, state)

    def test_compact_mixed_observations(self) -> None:
        """Two distinct releases cannot be projected as a single common version."""
        # Arrange
        svg, state = split_versions('11.x mixed')
        state['release_lines'][REPOSITORY][0]['versions']['example.lib.adapter'] = '11.3.0'

        # Act / Assert
        validate_publications(svg, state)

    def test_compact_partial_observations(self) -> None:
        """A package without a version leaves the family only partially observed."""
        # Arrange
        svg, state = split_versions('11.x partial')

        # Act / Assert
        validate_publications(svg, state)

    def test_partial_label_cannot_claim_consensus(self) -> None:
        """Reject a representative version masquerading as family-wide evidence."""
        # Arrange
        svg, state = split_versions('11.2.3')

        # Act / Assert
        with self.assertRaisesRegex(AssertionError, 'version label'):
            validate_publications(svg, state)

    def test_compact_unverified_framework(self) -> None:
        """Frameworks belong to each line independently of its major."""
        # Arrange
        svg, state = fixture()
        svg[0][-1][-1][1][1].text = '.NET 11'

        # Act / Assert
        with self.assertRaisesRegex(AssertionError, 'framework label'):
            validate_publications(svg, state)

    def test_wrong_version_target(self) -> None:
        """The destination must match the displayed version and package."""
        # Arrange
        svg, state = fixture()
        svg[0][-1][-1][1].set('href', f'{PACKAGE}11.1.0/')

        # Act / Assert
        with self.assertRaisesRegex(AssertionError, 'version link'):
            validate_publications(svg, state)

    def test_detailed_row_cannot_link_another_package(self) -> None:
        """A URL on the right registry can still lead to an unrelated package."""
        # Arrange
        svg, state = fixture(detailed=True)
        svg[0][-1][-1][-1][0].set('href', f'{ADAPTER}11.2.3/')

        # Act / Assert
        with self.assertRaisesRegex(AssertionError, 'version link'):
            validate_publications(svg, state)

    def test_missing_line_cannot_be_linked(self) -> None:
        """An absence must never get a link, even to the correct unversioned package."""
        # Arrange
        svg, state = fixture()
        line = svg[0][-1][-1][2]
        line.tag = 'a'
        line.set('href', PACKAGE)

        # Act / Assert
        with self.assertRaisesRegex(AssertionError, 'unlinked release'):
            validate_publications(svg, state)

    def test_duplicate_release_lines(self) -> None:
        """Each observed package major appears once."""
        # Arrange
        svg, state = fixture()
        svg[0][-1][-1].append(svg[0][-1][-1][0])

        # Act / Assert
        with self.assertRaisesRegex(AssertionError, 'release row'):
            validate_publications(svg, state)

    def test_unobserved_repository_cannot_inject_lines(self) -> None:
        """Even a correct unlinked plan must be backed by policy evidence."""
        # Arrange
        svg, state = fixture(detailed=True, planned=True)
        del state['release_lines']

        # Act / Assert
        with self.assertRaisesRegex(AssertionError, 'release section'):
            validate_publications(svg, state)

    def test_legacy_caption_when_policy_is_unavailable(self) -> None:
        """An opted-in family without any policy result keeps its original caption."""
        # Arrange
        svg, state = fixture()
        del state['release_lines']
        group = svg[0][-1]
        group.remove(group[-1])
        anchor = ET.SubElement(group, 'a', {'href': PACKAGE})
        ET.SubElement(anchor, 'text').text = '11.2.3 / 1 package'

        # Act / Assert
        validate_publications(svg, state)

    def test_artifact_rejects_mismatched_registry_owner(self) -> None:
        """A valid package ID does not authorize observations from a different owner."""
        # Arrange
        _, state = fixture()
        state['packages'][0]['owner'] = 'another'
        config = policy_config(state)

        # Act / Assert
        with self.assertRaisesRegex(AssertionError, 'verified owner'):
            validate_artifact.validate_package_inventory(config, state)

    def test_contract_applies_to_all_generated_flavors(self) -> None:
        """Use a real artifact directory so static and motion checks follow the same path."""
        # Arrange
        svg, state = fixture()
        with temporary_workspace() as root:
            (root / 'profile-state.json').write_text(json.dumps(state), encoding='utf-8')
            for flavor in ('dark', 'light', 'static'):
                ET.ElementTree(svg).write(root / f'sourcefield.{flavor}.svg')

            # Act / Assert
            validate_presentation(root)

    def test_planned_family_with_multiple_lines(self) -> None:
        """Show each planned major explicitly when they target different frameworks."""
        # Arrange
        svg, state = fixture(planned=True)
        state['release_lines'][REPOSITORY].append({'major': 10, 'frameworks': [10]})
        group = svg[0][-1]
        group[-1][1][0].text = '11.x planned'
        add_line(group[-1], '10.x planned', '.NET 10')
        group.set('aria-label', 'Example.Lib, 1 package, 11.x planned for .NET 10 / 11, 10.x planned for .NET 10')

        # Act / Assert
        validate_publications(svg, state)

    def test_plan_and_published_package_share_one_family(self) -> None:
        """A planned adapter affects counts but not version consensus."""
        # Arrange
        svg, state = fixture()
        state['nodes'][0]['family_info']['planned'] = [{'id': 'Example.Lib.Adapter'}]
        group = svg[0][-1]
        svg[0].insert(1, ET.fromstring('<text>LIB / 1 PLANNED</text>'))
        group[-1][0][0].text = '1 package / 1 planned'
        group.set('aria-label', group.attrib['aria-label'].replace('1 package', '1 package / 1 planned'))

        # Act / Assert
        validate_publications(svg, state)

    def test_incorrect_accessible_version_is_rejected(self) -> None:
        """The version link must announce the same package and framework that it displays."""
        # Arrange
        svg, state = fixture()
        svg[0][-1][-1][1].set('aria-label', 'Incorrect package')

        # Act / Assert
        with self.assertRaisesRegex(AssertionError, 'accessible name'):
            validate_publications(svg, state)

    def test_extraneous_namespace_link_is_rejected(self) -> None:
        """The legacy SVG hyperlink attribute must not bypass package ownership checks."""
        # Arrange
        svg, state = fixture(planned=True)
        ET.SubElement(svg[0][-1][-1][1], 'a', {'{http://www.w3.org/1999/xlink}href': PACKAGE})

        # Act / Assert
        with self.assertRaisesRegex(AssertionError, 'compact links'):
            validate_publications(svg, state)

    def test_prerelease_link_matches_the_observed_version(self) -> None:
        """A release candidate has the same evidence and link requirements as a stable version."""
        # Arrange
        svg, state = fixture(version='11.2.3-rc.1')

        # Act / Assert
        validate_publications(svg, state)

    def test_malformed_prerelease_cannot_authorize_a_link(self) -> None:
        """A version in a detached state must be safe as a single normalized URL segment."""
        for suffix in ('', 'rc..1', 'rc.01', 'rc/1', 'rc+build', 'rc?', 'rc%2f', 'rc#', 'rc_1', 'rc\n',
                       'RC.1', 'a' * 58):
            with self.subTest(suffix=suffix):
                # Arrange
                svg, state = fixture()
                state['release_lines'][REPOSITORY][0]['versions']['example.lib'] = f'11.2.3-{suffix}'

                # Act / Assert
                with self.assertRaisesRegex(AssertionError, 'normalized'):
                    validate_publications(svg, state)

    def test_nonzero_fourth_component_is_preserved(self) -> None:
        """The fourth component remains in the displayed version and the NuGet link."""
        # Arrange
        svg, state = fixture(version='11.2.3.4')

        # Act / Assert
        validate_publications(svg, state)

    def test_noncanonical_fourth_component_is_rejected(self) -> None:
        """An all-zero revision must be omitted."""
        # Arrange
        svg, state = fixture()
        state['release_lines'][REPOSITORY][0]['versions']['example.lib'] = '11.2.3.0'

        # Act / Assert
        with self.assertRaisesRegex(AssertionError, 'normalized release'):
            validate_publications(svg, state)

    def test_version_major_must_match_line(self) -> None:
        """Versions from an older branch cannot appear in the current line."""
        # Arrange
        svg, state = fixture()
        state['release_lines'][REPOSITORY][0]['versions']['example.lib'] = '10.2.3'

        # Act / Assert
        with self.assertRaisesRegex(AssertionError, 'normalized release'):
            validate_publications(svg, state)

    def test_release_evidence_cannot_escape_repository(self) -> None:
        """Every policy belongs to one visible publication."""
        # Arrange
        svg, state = fixture()
        state['release_lines']['team/Other'] = state['release_lines'].pop(REPOSITORY)

        # Act / Assert
        with self.assertRaisesRegex(AssertionError, 'unexpected release repository'):
            validate_publications(svg, state)

    def test_planned_id_is_not_observed(self) -> None:
        """Only emitted package nodes can receive version evidence."""
        # Arrange
        svg, state = fixture(planned=True)
        state['release_lines'][REPOSITORY][0]['versions'] = {'example.lib': '11.2.3'}

        # Act / Assert
        with self.assertRaisesRegex(AssertionError, 'published family'):
            validate_publications(svg, state)

    def test_bool_is_not_a_package_major(self) -> None:
        """Reject booleans despite the Python integer subtype relation."""
        # Arrange
        svg, state = fixture()
        state['release_lines'][REPOSITORY][1]['major'] = True

        # Act / Assert
        with self.assertRaisesRegex(AssertionError, 'release majors'):
            validate_publications(svg, state)

    def test_repeated_major_is_invalid(self) -> None:
        """A repeated release line is not a second version target."""
        # Arrange
        svg, state = fixture()
        state['release_lines'][REPOSITORY][1]['major'] = 11

        # Act / Assert
        with self.assertRaisesRegex(AssertionError, 'release majors'):
            validate_publications(svg, state)

    def test_frameworks_must_be_sorted(self) -> None:
        """The published order must not depend on branch inspection order."""
        # Arrange
        svg, state = fixture()
        state['release_lines'][REPOSITORY][0]['frameworks'] = [11, 10]

        # Act / Assert
        with self.assertRaisesRegex(AssertionError, 'release frameworks'):
            validate_publications(svg, state)

    def test_artifact_accepts_observed_member_with_matching_owner(self) -> None:
        """Registry casing does not affect a scoped owner match."""
        # Arrange
        _, state = fixture()
        config = policy_config(state)
        state['packages'][0]['owner'] = 'TEAM'

        # Act / Assert
        validate_artifact.validate_package_inventory(config, state)

    def test_artifact_rejects_misattributed_package_from_the_same_owner(self) -> None:
        """An edge cannot move an approved package across the owner's families."""
        # Arrange
        _, state = fixture()
        config = policy_config(state)
        packages = config['publications'][0].pop('packages')
        config['publications'].append({'id': 'other', 'owner': 'team', 'packages': packages})

        # Act / Assert
        with self.assertRaisesRegex(AssertionError, 'verified owner'):
            validate_artifact.validate_package_inventory(config, state)

    def test_duplicate_unmarked_version_label(self) -> None:
        """An extra unmarked version cannot contradict an otherwise valid row."""
        # Arrange
        svg, state = fixture()
        ET.SubElement(svg[0][-1][-1][1], 'text').text = '11.9.9'

        # Act / Assert
        with self.assertRaisesRegex(AssertionError, 'release text inventory'):
            validate_publications(svg, state)
