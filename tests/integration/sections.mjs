import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';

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

/** The mobile alternative must keep independent selectors accessible in authored order. */
async function checkMembers(page, sections) {
    const expected = sections.flatMap(section => section.rows.map(row => ({
        name: caption(section.provider, row), url: row.url, layout: section.layout,
    })));
    const actual = await page.locator('#publication-sections li').evaluateAll(items => items.map(item => ({
        name: item.querySelector('button').textContent, url: item.querySelector('a')?.getAttribute('href') ?? null,
        layout: item.closest('section').dataset.layout,
    })));

    assert.deepEqual(actual, expected);
    assert.equal(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth), true);

    const buttons = page.locator('#publication-sections button');

    for (const [index, item] of expected.entries()) {
        const button = buttons.nth(index);
        await button.press('Enter');

        assert.equal(await page.locator('#detail-summary').textContent(), item.name);
        assert.equal(await page.locator('#detail-link').getAttribute('href'), item.url);
        assert.equal(await page.locator('#detail-link').isVisible(), Boolean(item.url));
        await page.keyboard.press('Escape');
        assert.equal(await button.evaluate(element => document.activeElement === element), true);
    }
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

    if (fallback) await page.route('**/pkg/sourcefield_wasm.js', route => route.abort());

    await page.route('**/history/index.json', route => route.fulfill({ json: { schema_version: 4, states: entries } }));

    for (const [index, entry] of entries.entries()) {
        await page.route(`**/history/${entry.file}`, route => route.fulfill({ json: archives[index].state }));
    }

    await page.goto(base);
    const select = page.locator('#history-select');
    await page.waitForFunction(count => document.querySelector('#history-select').options.length === count,
        entries.length + 1);
    await select.selectOption(modern.semantic_hash);
    await page.waitForSelector('#publication-sections button');
    assert.ok((await page.locator('#engine-label').textContent()).includes(fallback ? 'JAVASCRIPT' : 'RUST/WASM'));
    await checkMembers(page, modern.sections);
    assert.match(await page.locator('#metrics').textContent(), /PACKAGES 12/);
    assert.equal(await page.locator('#publication-sections b').count(), 0);

    const button = page.locator('#publication-sections button').first();
    await button.tap();

    for (const entry of entries.slice(2)) {
        await select.selectOption(entry.hash);
        await page.waitForFunction(hash => document.querySelector('#history-select').value === hash,
            modern.semantic_hash);
        assert.equal(await page.locator('#state-label').textContent(), 'SNAPSHOT UNAVAILABLE');
        assert.equal(await page.locator('#detail-panel').getAttribute('aria-hidden'), 'false');
        assert.equal(await page.locator('#detail-link').getAttribute('href'), modern.sections[0].rows[0].url);
    }

    await page.keyboard.press('Escape');
    assert.equal(await button.evaluate(element => document.activeElement === element), true);

    await select.selectOption(legacy.semantic_hash);
    await page.waitForSelector('#publication-sections button', { state: 'detached' });
    assert.equal(await page.locator('#node-list button').textContent(), 'Archive');
    await page.locator('#node-list button').press('Enter');
    assert.equal(await page.locator('#detail-link').getAttribute('href'), legacy.nodes[1].url);
    await select.selectOption(modern.semantic_hash);
    await page.waitForSelector('#publication-sections button');

    assert.equal(await page.locator('#publication-sections section').count(), 18);
    assert.equal(await page.locator('#detail-panel').getAttribute('aria-hidden'), 'true');
    assert.equal(await page.locator('#detail-link').getAttribute('href'), null);
}

/** Run the same archive with and without WASM and compare the actual static file without JavaScript. */
export async function checkDistributionSections(browser, page, base, sections = []) {
    for (const fallback of [false, true]) {
        const history = await browser.newPage({
            viewport: { width: 360, height: 700 }, reducedMotion: 'reduce', hasTouch: true,
            colorScheme: fallback ? 'light' : 'dark',
        });

        try {
            await checkMixedHistory(history, base, fallback);
        } finally {
            await history.close();
        }
    }

    if (!sections.length) return { mixedHistoryProviders: 18 };

    await checkCards(page, sections);
    const current = await page.locator('#profile-view svg').elementHandle();
    await page.emulateMedia({ colorScheme: 'light' });
    await page.waitForFunction(element => !element.isConnected, current);
    await checkCards(page, sections);
    await current.dispose();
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
