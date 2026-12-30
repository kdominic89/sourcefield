import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import { moveHistory, openArtwork, watchContext } from './artwork.mjs';

/** An independent expected caption also catches mismatches between inspector, SVG and public destination. */
function caption(provider, row) {
    return [provider, row.label !== row.name && row.label, row.name, row.selector, row.version,
        row.status, row.verified && 'verified', row.deprecated && 'deprecated'].filter(Boolean).join(' / ');
}

/** Check all native targets inside the loaded SVG, with the browser's real layout and font metrics. */
async function checkCards(page, sections) {
    const expected = sections.flatMap(section => section.rows.map(row => ({
        id: section.id, layout: section.layout, member: row.name, selector: row.selector,
        name: caption(section.provider, row), url: row.url,
    })));

    const cards = await page.locator('[data-module="distribution"] [data-member]').evaluateAll(async elements => {
        await document.fonts.ready;

        return elements.map(card => {
            const panel = card.closest('[data-section-id]');
            const anchor = card.querySelector('a');
            const target = anchor ?? card;
            const rect = card.querySelector('rect').getBoundingClientRect();
            const lines = [...target.querySelectorAll('text')].map(line => line.getBoundingClientRect());

            if (rect.width <= 0 || rect.height <= 0 || !lines.length || lines.some(line =>
                !line.width || line.left < rect.left - 1 || line.right > rect.right + 1 ||
                line.top < rect.top - 1 || line.bottom > rect.bottom + 1)) {
                throw new Error('Publication text exceeds its hit area');
            }

            target.focus({ preventScroll: true });
            if (document.activeElement !== target) throw new Error('Unreachable publication target');

            return {
                id: panel.dataset.sectionId, layout: panel.dataset.layout, member: card.dataset.member,
                selector: card.dataset.selector, name: target.getAttribute('aria-label'),
                url: target.getAttribute('href'),
            };
        });
    });

    assert.deepEqual(cards, expected);
}

/** The release lines list every package once, and its details keep each selector with its own link. */
async function checkMembers(page, sections) {
    assert.equal(await page.locator('#board .release').count(), sections.length);
    assert.equal(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth), true);

    for (const section of sections) {
        const release = page.locator(`#board [data-family="section:${section.id}"]`);
        const members = Map.groupBy(section.rows, row => row.name);
        await release.locator('summary').click();
        assert.deepEqual(await release.locator('.package').evaluateAll(items => items.map(item => item.dataset.open)),
            [...members.keys()].map(name => `package:${section.provider}:${name}`));

        for (const [name, rows] of members) {
            const button = release.locator(`[data-open="package:${section.provider}:${name}"]`);
            const published = rows.filter(row => row.url);
            await button.press('Enter');
            await page.waitForSelector('.detail-panel.is-open');

            assert.equal(await page.locator('#detail-title').textContent(), name);
            assert.equal(await page.locator('#detail-link').getAttribute('href'), published[0]?.url ?? null);
            assert.equal(await page.locator('#detail-link').isVisible(), published.length > 0);
            assert.deepEqual(await page.locator('#detail-content .channels a').evaluateAll(links =>
                links.map(link => [link.getAttribute('href'), link.querySelector('b').textContent,
                    link.querySelector('span').textContent])),
            published.map(row => [row.url, row.version, [row.selector, row.verified && 'verified',
                row.deprecated && 'deprecated', row.status === 'fallback' && 'cached'].filter(Boolean).join(', ')]));
            await page.keyboard.press('Escape');
            assert.equal(await button.evaluate(element => document.activeElement === element), true);
        }
    }
}

/** An authored name with markup stays text, and a planned package is found but offers no command. */
async function checkAuthoredMarkup(page) {
    await page.keyboard.press('Control+k');
    await page.locator('#search input').fill('@example/planned');
    await page.locator('#search-hits [role="option"]').first().click();
    await page.waitForSelector('.detail-panel.is-open');
    assert.equal(await page.locator('#detail-title').textContent(), '@example/planned');
    assert.match(await page.locator('#detail-content').textContent(), /latest: planned/);
    assert.equal(await page.locator('#detail-content [data-copy]').count(), 0);
    await page.keyboard.press('Escape');

    const builder = page.locator('#builder');
    await builder.locator('.libraries label', { hasText: 'npm' }).click();
    assert.equal(await builder.locator('label', { hasText: '<b>Plan</b>' }).count(), 1);
}

/** All registries can be exercised offline, even if the build under test displays only legacy families. */
async function archiveFixtures() {
    const vectors = JSON.parse(await readFile(new URL('../support/provider-links.json', import.meta.url), 'utf8'));
    const groups = Map.groupBy(vectors.filter(row => row.url), row => row.provider);
    const sections = [...groups].map(([provider, members], index) => ({
        id: provider, domain: 'one', label: provider, provider, layout: ['compact', 'grouped', 'detailed'][index % 3],
        count: members.length,
        rows: members.map(({ name, version, url, selector = 'latest' }) => ({
            name, label: name, version, url, status: 'live', group: 'Base', selector,
            verified: false, deprecated: false,
        })),
    }));
    assert.equal(sections.length, 18);
    const npm = sections.find(section => section.provider === 'npm');
    npm.rows.push({
        ...npm.rows[0], selector: 'next', version: '2.4.0-rc.2', status: 'fallback', deprecated: true,
        url: 'https://www.npmjs.com/package/demo/v/2.4.0-rc.2',
    });
    npm.rows.push({
        ...npm.rows[0], name: '@example/planned', label: '<b>Plan</b>', group: 'Next', version: '',
        status: 'planned', url: null,
    });

    const legacy = {
        schema_version: 3, profile: { variant: 'personal', username: 'owner' }, stats: {}, mode: 'preview',
        semantic_hash: '1111111111111111', canvas: { width: 1800, height: 1680 }, edges: [],
        nodes: [{ id: 'domain:one', domain: 'one', kind: 'domain', label: 'One', x: 10, y: 10 },
            { id: 'project:demo', domain: 'one', kind: 'project', label: 'Archive', x: 300, y: 250,
                url: 'https://github.com/example/demo' }],
    };
    const modern = {
        ...legacy, semantic_hash: '2222222222222222', schema_version: 4, sections,
        canvas: { width: 1800, height: 6000 }, stats: { package_count: 12 },
    };
    const broken = structuredClone(modern);
    broken.semantic_hash = '3333333333333333';
    broken.sections[1].rows[0].url = npm.rows[1].url;

    return [legacy, modern, broken];
}

/** Behave like a browser without WebGL2, which draws the field with the 2D canvas instead. */
export function withoutWebGL() {
    const getContext = HTMLCanvasElement.prototype.getContext;
    HTMLCanvasElement.prototype.getContext = function(type, ...options) {
        return type === 'webgl2' ? null : getContext.call(this, type, ...options);
    };
}

/** Assert that mixed history works in both directions and rejects a plausible same-host link swap. */
export async function checkMixedHistory(page, base, fallback) {
    const [legacy, modern, broken] = await archiveFixtures();
    const archives = [
        { state: legacy }, { state: modern }, { state: broken },
        { state: { ...legacy, semantic_hash: '4444444444444444', canvas: null } },
        { state: { ...modern, semantic_hash: '5555555555555555', schema_version: 5 }, schema: 4 },
        { state: modern, hash: '6666666666666666' },
    ];
    const entries = archives.map(({ state, schema = state.schema_version, hash = state.semantic_hash }) =>
        ({ state_schema: schema, hash, file: hash + '.json' }));

    if (fallback) await page.addInitScript(withoutWebGL);

    await page.route('**/history/index.json', route => route.fulfill({ json: { schema_version: 4, states: entries } }));

    for (const [index, entry] of entries.entries()) {
        await page.route(`**/history/${entry.file}`, route => route.fulfill({ json: archives[index].state }));
    }

    await page.goto(base);
    // The slider starts with the last entry of the index and ends at the published state.
    const show = entry => moveHistory(page, entries.length - 1 - entries.indexOf(entry));
    const positionOf = entry => String(entries.length - 1 - entries.indexOf(entry));
    const [legacyEntry, modernEntry, ...rejected] = entries;
    const packages = page.locator('#packages');
    await page.waitForFunction(count => document.querySelector('#history-range').max === String(count), entries.length);
    await show(modernEntry);
    await page.waitForSelector('#board [data-family="section:npm"]');
    assert.equal(await page.locator('#engine-label').textContent(), fallback ? 'Canvas 2D' : 'WebGL2');
    await checkMembers(page, modern.sections);
    assert.match(await page.locator('#figures').textContent(), /Packages12/);

    await checkAuthoredMarkup(page);

    const [section] = modern.sections;
    const button = page.locator(`#board [data-family="section:${section.id}"] .package`).first();
    await button.tap();
    await page.waitForSelector('.detail-panel.is-open');

    for (const entry of rejected) {
        await show(entry);
        await page.waitForFunction(position => document.querySelector('#history-range').value === position,
            positionOf(modernEntry));
        assert.equal(await page.locator('#toast').textContent(), 'This earlier state could not be loaded');
        assert.equal(await page.locator('#detail-panel').getAttribute('aria-hidden'), 'false');
        assert.equal(await page.locator('#detail-link').getAttribute('href'), section.rows[0].url);
    }

    await page.keyboard.press('Escape');
    assert.equal(await button.evaluate(element => document.activeElement === element), true);

    await show(legacyEntry);
    await packages.waitFor({ state: 'hidden' });
    assert.deepEqual(await page.locator('.card-name').allTextContents(), ['Archive']);
    await page.locator('.card button').press('Enter');
    await page.waitForSelector('.detail-panel.is-open');
    assert.equal(await page.locator('#detail-link').getAttribute('href'), legacy.nodes[1].url);
    await page.keyboard.press('Escape');
    await show(modernEntry);
    await page.waitForSelector('#board [data-family="section:npm"]');

    assert.equal(await page.locator('#board .release').count(), 18);
    assert.equal(await page.locator('#detail-panel').getAttribute('aria-hidden'), 'true');
    assert.equal(await page.locator('#detail-link').getAttribute('href'), null);
}

/** Run the same archive with both renderers and compare the actual static file without JavaScript. */
export async function checkDistributionSections(browser, context, base, sections = []) {
    await Promise.all([false, true].map(async fallback => {
        const isolated = await browser.newContext({
            viewport: { width: 360, height: 700 }, reducedMotion: 'reduce', hasTouch: true,
            colorScheme: fallback ? 'light' : 'dark',
        });

        try {
            const errors = await watchContext(isolated);
            await checkMixedHistory(await isolated.newPage(), base, fallback);
            assert.deepEqual(errors, []);
        } finally {
            await isolated.close();
        }
    }));

    if (!sections.length) return { mixedHistoryProviders: 18 };

    for (const flavor of ['dark', 'light']) {
        const page = await openArtwork(context, base, flavor);
        await checkCards(page, sections);
        await page.close();
    }

    const staticPage = await browser.newPage({ javaScriptEnabled: false });

    try {
        await staticPage.goto(base);
        await staticPage.locator('noscript a').click();
        await staticPage.waitForSelector('svg');
        await checkCards(staticPage, sections);
    } finally {
        await staticPage.close();
    }

    return { mixedHistoryProviders: 18, sections: sections.length };
}
