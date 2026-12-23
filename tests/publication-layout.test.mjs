import assert from 'node:assert/strict';
import test from 'node:test';
import {
    expectedPackageLinks, measurePublicationText, assertReleaseLineRows, measureReleaseBounds,
} from './integration/publications.mjs';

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

/** Semantic observations are measured from the real SVG by the browser integration gate. */
function releaseRows() {
    return [
        { version: '10.4.4', framework: '.NET 10', href: 'https://example.com/core/10.4.4/',
            width: 70, frameworkWidth: 80, overlap: false },
        { version: '9.4.4', framework: '.NET 9', href: 'https://example.com/core/9.4.4/',
            width: 65, frameworkWidth: 70, overlap: false },
    ];
}

const releaseLines = [
    { major: 10, frameworks: [10], versions: { core: '10.4.4' } },
    { major: 9, frameworks: [9], versions: { core: '9.4.4' } },
];

test('release rows preserve each version and its target framework', () => {
    assertReleaseLineRows(releaseRows(), releaseLines, 'https://example.com/core');
});

for (const regression of ['missing', 'version', 'framework', 'link', 'overlap', 'invisible']) {
    test(`release rows reject ${regression} regression`, () => {
        const rows = releaseRows();

        if (regression === 'missing') rows.pop();
        if (regression === 'version') rows[0].version = '9.4.4';
        if (regression === 'framework') rows[0].framework = '.NET 9';
        if (regression === 'link') rows[0].href = 'https://example.com/core/9.4.4/';
        if (regression === 'overlap') rows[0].overlap = true;
        if (regression === 'invisible') rows[0].width = 0;

        assert.throws(() => assertReleaseLineRows(rows, releaseLines, 'https://example.com/core'));
    });
}

test('single multi-target release retains one row and all framework targets', () => {
    const rows = [releaseRows()[0]];
    rows[0].framework = '.NET 8 / 9 / 10';
    const lines = [{ ...releaseLines[0], frameworks: [8, 9, 10] }];

    assertReleaseLineRows(rows, lines, 'https://example.com/core');
});

test('compact release links include count, observed versions, and published badges', () => {
    const state = fixture('compact');
    state.nodes[0].url = 'https://github.com/Sample/Repository';
    state.nodes[0].family_info.release_policy = true;
    state.release_lines = { 'sample/repository': [{ major: 10, frameworks: [8, 9, 10],
        versions: { core: '10.4.4', adapter: '10.4.4', extra: '10.4.4' } }] };

    const links = expectedPackageLinks(state);

    assert.deepEqual(links, ['https://example.com/core', 'https://example.com/core/10.4.4/',
        'https://example.com/adapter']);
});

test('unrelated repository lines cannot create version links', () => {
    const state = fixture('compact');
    state.nodes[0].url = 'https://github.com/sample/repository';
    state.nodes[0].family_info.release_policy = true;
    state.release_lines = { 'other/repository': releaseLines };

    assert.deepEqual(expectedPackageLinks(state), ['https://example.com/core', 'https://example.com/adapter']);
});

for (const [status, versions] of [['missing', {}], ['partial', { core: '10.4.4' }],
    ['mixed', { core: '10.4.4', adapter: '10.4.5' }]]) {
    test(`${status} release evidence cannot link to a guessed version`, () => {
        const row = { ...releaseRows()[0], version: `10.x ${status}`, href: null };
        const lines = [{ major: 10, frameworks: [10], versions }];

        assertReleaseLineRows([row], lines, 'https://example.com/core', ['Core', 'Adapter']);
        row.href = 'https://example.com/core/10.4.4/';

        assert.throws(() => assertReleaseLineRows([row], lines, 'https://example.com/core', ['Core', 'Adapter']));
    });
}

test('planned-only lines allow omitted versions and never become package links', () => {
    const rows = [{ ...releaseRows()[0], version: 'Planned', href: null }];
    const lines = [{ major: 10, frameworks: [10] }];

    assertReleaseLineRows(rows, lines, undefined, [], true);
});

test('multiple planned lines retain their major labels with omitted versions', () => {
    const rows = releaseRows().map((row, index) => ({ ...row, version: `${10 - index}.x planned`, href: null }));
    const lines = releaseLines.map(({ versions, ...line }) => line);

    assertReleaseLineRows(rows, lines, undefined, [], true);
});

test('published missing lines tolerate an omitted versions map without guessing', () => {
    const row = { ...releaseRows()[0], version: '10.x missing', href: null };

    assertReleaseLineRows([row], [{ major: 10, frameworks: [10] }], 'https://example.com/core', ['Core']);
});

test('detailed links include each observed member version and omit missing versions', () => {
    const state = fixture('detailed');
    state.nodes[0].url = 'https://github.com/sample/repository';
    state.nodes[0].family_info.release_policy = true;
    state.release_lines = { 'sample/repository': [
        { major: 10, frameworks: [10], versions: { core: '10.4.4', adapter: '10.4.5' } },
        { major: 9, frameworks: [9] },
    ] };

    assert.deepEqual(expectedPackageLinks(state), [
        'https://example.com/core', 'https://example.com/adapter', 'https://example.com/extra',
        'https://example.com/core/10.4.4/', 'https://example.com/adapter/10.4.5/',
    ]);
});

/** Model SVG design bounds separately from viewport glyph bounds. */
function releaseBoundsPanel({ layout = 'compact', titleWidth = 100, countWidth = 70,
    titleEnd = '120', countStart = '140', frameworkEnd = '420', frameworkWidth = 200,
    countLeft = 140, missingTitle = false, missingFramework = false } = {}) {
    const text = (dataset, x, width) => ({ dataset, getBBox: () => ({ x, width }),
        getBoundingClientRect: () => ({ left: x, right: x + width, width }) });
    const title = text({ titleEnd }, 10, titleWidth);
    const count = text({ countStart }, countLeft, countWidth);
    const framework = text({ frameworkEnd }, 200, frameworkWidth);
    const family = {
        querySelectorAll: selector => selector === '[data-section="release-lines"]' ? [{}]
            : selector === '[data-part="version"]' ? [{}] : missingFramework ? [] : [framework],
        querySelector: selector => selector === '[data-part="release-title"]'
            ? missingTitle ? null : title : count,
    };

    return { dataset: { layout }, ownerDocument: { fonts: { ready: Promise.resolve() } },
        querySelectorAll: () => [family] };
}

for (const layout of ['compact', 'detailed']) {
    test(`${layout} release bounds measure every framework and compact title/count gutter`, async () => {
        const panel = releaseBoundsPanel({ layout });

        const result = await measureReleaseBounds(panel);

        assert.deepEqual(result, { releaseFrameworks: 1, releaseHeaders: Number(layout === 'compact') });
    });

    for (const regression of [{ frameworkWidth: 0 }, { frameworkWidth: 225 },
        { frameworkEnd: null }, { frameworkEnd: 'invalid' }, { frameworkEnd: 'Infinity' },
        { missingFramework: true }]) {
        test(`${layout} release bounds reject framework regression ${JSON.stringify(regression)}`, async () => {
            const panel = releaseBoundsPanel({ layout, ...regression });

            await assert.rejects(measureReleaseBounds(panel), /framework/);
        });
    }
}

for (const regression of [{ titleWidth: 0 }, { countWidth: 0 }, { titleWidth: 115 },
    { countLeft: 105 }, { titleEnd: 'invalid' }, { countStart: 'invalid' }, { missingTitle: true }]) {
    test(`compact release bounds reject title/count regression ${JSON.stringify(regression)}`, async () => {
        const panel = releaseBoundsPanel(regression);

        await assert.rejects(measureReleaseBounds(panel), /title and count/);
    });
}
