import assert from 'node:assert/strict';
import test from 'node:test';
import { expectedPackageLinks } from './integration/publications.mjs';

/** A family has one primary, one published adapter, and one unpublished badge target. */
function fixture(layout) {
    return {
        presentation: { publication_layout: layout },
        nodes: [
            { id: 'family', kind: 'publication', show_in_readme: true, label: 'Core',
                family_info: { badges: [{ package: 'Adapter' }, { package: 'Planned' }] } },
            { id: 'core', kind: 'package', show_in_readme: true, label: 'Core', url: 'https://example.com/core' },
            { id: 'adapter', kind: 'package', show_in_readme: true, label: 'Adapter',
                url: 'https://example.com/adapter' },
            { id: 'extra', kind: 'package', show_in_readme: true, label: 'Extra', url: 'https://example.com/extra' },
        ],
        edges: ['core', 'adapter', 'extra'].map(to => ({
            from: 'family', to, kind: 'publishes', show_in_readme: true,
        })),
    };
}

test('compact link contract includes primary and published adapters but never planned badges', () => {
    const state = fixture('compact');

    const links = expectedPackageLinks(state);

    assert.deepEqual(links, ['https://example.com/core', 'https://example.com/adapter']);
});

for (const layout of ['detailed', 'legacy', undefined]) {
    test(`${layout ?? 'omitted'} layout retains every published package link`, () => {
        const state = fixture(layout);

        const links = expectedPackageLinks(state);

        assert.deepEqual(links, [
            'https://example.com/core', 'https://example.com/adapter', 'https://example.com/extra',
        ]);
    });
}
