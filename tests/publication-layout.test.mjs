import assert from 'node:assert/strict';
import test from 'node:test';
import { expectedPackageLinks, measurePublicationText } from './integration/publications.mjs';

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

/** Keep SVG coordinates distinct from the scaled click targets returned by Chromium. */
function publicationPanel({
    summaryWidth = 390, nextY = '20', targetLeft = 130, end = 418, iconKind = 'layered', textLeft = 150,
} = {}) {
    const summary = { dataset: { summaryWidth: '418' }, getBBox: () => ({ width: summaryWidth }) };
    const target = { getBoundingClientRect: () => ({ left: targetLeft }) };
    const artwork = {
        matches: () => iconKind !== 'preceding-link',
        querySelector(selector) {
            if (selector === ':scope > circle[pointer-events="all"]') {
                return iconKind === 'layered' ? target : null;
            }

            return selector === '[data-icon]' ? target : null;
        },
    };

    const badges = ['20', nextY].map((y, index) => ({
        dataset: { badgeEnd: String(end) },
        getAttribute: () => y,
        getBBox: () => ({ x: index * 260, width: index ? 100 : 240 }),
        getBoundingClientRect: () => ({ left: index * textLeft, right: index ? 200 : 120 }),
        previousElementSibling: index ? artwork : null,
    }));
    const family = { dataset: { nodeId: 'family' }, querySelectorAll: () => badges };

    return {
        ownerDocument: { fonts: { ready: Promise.resolve() } },
        querySelectorAll: selector => selector === 'text[data-summary-width]' ? [summary] : [family],
    };
}

test('the browser gate records a measured summary and an adjacent badge pair', async () => {
    const panel = publicationPanel();

    const result = await measurePublicationText(panel);

    assert.deepEqual(result, { summaries: 1, badgePairs: 1 });
});

test('badges on separate rows do not count as a measured pair', async () => {
    const panel = publicationPanel({ nextY: '54', targetLeft: 0 });

    const result = await measurePublicationText(panel);

    assert.equal(result.badgePairs, 0);
});

test('a badge cannot enter the transparent click area of its neighbor', async () => {
    const panel = publicationPanel({ targetLeft: 119 });

    await assert.rejects(measurePublicationText(panel), /overlaps the next target/);
});

test('an inset icon can overlap the previous badge even when its label is clear', async () => {
    const panel = publicationPanel({ iconKind: 'inset', targetLeft: 114 });

    await assert.rejects(measurePublicationText(panel), /overlaps the next target/);
});

test('a separated inset icon leaves the badge pair measurable', async () => {
    const panel = publicationPanel({ iconKind: 'inset', targetLeft: 126 });

    const result = await measurePublicationText(panel);

    assert.equal(result.badgePairs, 1);
});

test('a text-only badge ignores artwork inside the preceding link', async () => {
    const panel = publicationPanel({ iconKind: 'preceding-link', targetLeft: 10 });

    const result = await measurePublicationText(panel);

    assert.equal(result.badgePairs, 1);
});

test('a text-only badge must still clear the preceding label', async () => {
    const panel = publicationPanel({ iconKind: 'preceding-link', textLeft: 119 });

    await assert.rejects(measurePublicationText(panel), /overlaps the next target/);
});

test('the last badge must fit even without a following target', async () => {
    const panel = publicationPanel({ end: 350 });

    await assert.rejects(measurePublicationText(panel), /Badge exceeds the column/);
});

test('a wider fallback font cannot silently push a summary across the column', async () => {
    const panel = publicationPanel({ summaryWidth: 430 });

    await assert.rejects(measurePublicationText(panel), /summary width/);
});
