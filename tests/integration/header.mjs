import assert from 'node:assert/strict';
import { join } from 'node:path';
import { readState, watchContext } from './artwork.mjs';

const theme = page => page.evaluate(() => document.documentElement.dataset.theme);

/** Every control has to stay inside the bar, however narrow the window is. */
async function checkWidths(page) {
    for (const width of [1440, 960, 860, 720, 390, 320]) {
        await page.setViewportSize({ width, height: 800 });
        const outside = await page.locator('.topbar').evaluate(bar => {
            const outer = bar.getBoundingClientRect();

            return [...bar.querySelectorAll('button, .identity, .round')]
                .filter(item => {
                    const box = item.getBoundingClientRect();

                    return box.width === 0 || box.left < outer.left || box.right > outer.right + .5;
                }).map(item => item.id || item.className);
        });
        assert.deepEqual(outside, [], `controls outside the header at ${width} pixels`);

        // Narrow windows show the sections at their lower edge, everywhere else they are part of the bar.
        const hidden = await page.locator('#sections a:not([hidden])').evaluateAll(links => links.filter(link => {
            const box = link.getBoundingClientRect();

            return !box.width || box.left < 0 || box.right > innerWidth || box.top < 0 || box.bottom > innerHeight;
        }).map(link => link.textContent));
        assert.deepEqual(hidden, [], `sections outside the window at ${width} pixels`);
    }

    await page.setViewportSize({ width: 1440, height: 900 });
}

/** The choice wins over the system, survives a reload and reaches the artwork. */
async function checkTheme(page) {
    const button = page.locator('#theme-button');
    assert.equal(await theme(page), 'dark');
    assert.equal(await button.getAttribute('aria-label'), 'Switch to light mode');

    await button.click();
    assert.equal(await theme(page), 'light');
    assert.equal(await button.getAttribute('aria-label'), 'Switch to dark mode');
    assert.equal(await page.evaluate(() => getComputedStyle(document.body).backgroundColor), 'rgb(243, 246, 252)');

    await page.reload();
    await page.waitForSelector('.dock:not([inert])');
    assert.equal(await theme(page), 'light');

    await button.click();
    assert.equal(await theme(page), 'dark');
    await page.emulateMedia({ colorScheme: 'light' });
    assert.equal(await theme(page), 'dark', 'a choice wins over the system');

    await page.evaluate(() => localStorage.clear());
    await page.reload();
    await page.waitForSelector('.dock:not([inert])');
    assert.equal(await theme(page), 'light');
    await page.emulateMedia({ colorScheme: 'dark' });
    await page.waitForFunction(() => document.documentElement.dataset.theme === 'dark');
}

/** Search opens by key, moves by arrows and opens the entry in the field. */
async function checkSearch(page, state) {
    const project = state.nodes.find(node => node.kind === 'project');
    const dialog = page.locator('#search');

    await page.locator('body').press('/');
    assert.equal(await dialog.evaluate(element => element.open), true);
    assert.equal(await page.evaluate(() => document.activeElement.getAttribute('role')), 'combobox');

    await page.keyboard.press('ArrowDown');
    assert.equal(await page.locator('#search-hits [aria-selected="true"]').getAttribute('id'), 'hit-1');

    await page.keyboard.type('zzzz-no-such-entry');
    assert.equal(await page.locator('.no-hits').isVisible(), true);

    await page.locator('#search input').fill(project.label);
    await page.keyboard.press('Enter');
    assert.equal(await dialog.evaluate(element => element.open), false);
    await page.waitForSelector('.detail-panel.is-open');
    assert.equal(await page.locator('#detail-title').textContent(), project.label);
    await page.keyboard.press('Escape');

    await searchFor(page, state.nodes.findLast(node => node.kind === 'technology'), 'capabilities');
    await searchFor(page, state.nodes.findLast(node => node.kind === 'package'), 'capabilities');
    await searchFor(page, state.nodes.find(node => node.kind === 'domain'), 'capabilities');
    const [row] = state.sections?.at(-1)?.rows ?? [];
    await searchFor(page, row && { kind: 'package', label: row.name }, 'capabilities');

    await page.keyboard.press('Control+k');
    await page.locator('#search input').fill('Systems formation');
    await page.keyboard.press('Enter');
    assert.equal(await page.locator('button[data-form="systems"]').getAttribute('aria-pressed'), 'true');
}

/** Find one entry of any kind by its full name. Its details open, and a technology changes the formation. */
async function searchFor(page, node, form) {
    if (!node) return;

    await page.keyboard.press('Control+k');
    await page.locator('#search input').fill(node.label);
    await page.locator('#search-hits [role="option"]').filter({ hasText: node.label }).first().click();
    await page.waitForSelector('.detail-panel.is-open');
    // Packages open with their full name, everything else with the short one.
    const name = node.kind === 'package' ? node.label : node.surface_label ?? node.label;
    assert.ok((await page.locator('#detail-title').textContent()).includes(name));
    if (node.kind === 'technology') {
        assert.equal(await page.locator(`button[data-form="${form}"]`).getAttribute('aria-pressed'), 'true');
    }

    await page.keyboard.press('Escape');
}

/** The dialog reports the published state and what the last check found. */
async function checkStatus(page, state) {
    const button = page.locator('#status-button');
    const label = text => page.waitForFunction(expected =>
        document.querySelector('#status-text').textContent === expected, text);
    const answer = text => page.locator('#status-result[role="status"]', { hasText: text }).waitFor();

    await button.click();
    assert.match(await page.locator('#status-list').textContent(), new RegExp(state.semantic_hash.slice(0, 4)));

    await page.route('**/profile-state.json', route => route.fulfill({ status: 200, body: '{}' }));
    await page.locator('#status-check').click();
    await label('Offline');
    await answer('The profile page is not reachable.');
    await page.unroute('**/profile-state.json');
    await page.locator('#status-check').click();
    await label(state.mode === 'live' ? 'Live' : 'Snapshot');
    await answer('This is the newest state.');
    assert.equal(await page.locator('#status-check').evaluate(element => element === document.activeElement), true);

    await page.locator('#status-close').click();
    assert.equal(await button.evaluate(element => element === document.activeElement), true);
}

/** The policy blocks inline code and foreign addresses, and the watcher reports each of them. */
async function checkPolicy(page, errors) {
    const reported = directive => errors.some(text =>
        text.includes('Content Security Policy directive') && text.includes(`${directive} 'self'`));

    const applied = await page.evaluate(async () => {
        const script = document.createElement('script');
        script.textContent = 'window.injected = true';
        const style = document.createElement('style');
        style.textContent = 'body { outline: 7px solid red }';
        document.head.append(script, style);
        const answer = await fetch('https://example.invalid/').then(() => 'loaded', () => 'blocked');

        return { script: window.injected === true, outline: getComputedStyle(document.body).outlineWidth, answer };
    });

    assert.equal(applied.script, false);
    assert.notEqual(applied.outline, '7px');
    assert.equal(applied.answer, 'blocked');
    for (const directive of ['script-src', 'style-src', 'connect-src']) assert.ok(reported(directive), directive);
}

/**
 * Check theme, search and data status in the header.
 * @param {{browser: import('playwright').Browser, base: string, output: string}} options
 * Browser, site and output directory.
 * @returns {Promise<{theme: boolean, search: boolean, status: boolean, policy: boolean}>} Completed groups.
 */
export async function runHeaderChecks({ browser, base, output }) {
    // The scene checks cover motion. Here a moving field would only slow down a browser without a graphics card.
    const context = await browser.newContext({
        viewport: { width: 1440, height: 900 }, colorScheme: 'dark', reducedMotion: 'reduce',
    });

    try {
        const errors = await watchContext(context);
        const page = await context.newPage();
        const state = await readState(context, base);
        await page.goto(base);
        await page.waitForSelector('.dock:not([inert])');

        await checkWidths(page);
        await checkTheme(page);
        await checkSearch(page, state);
        await checkStatus(page, state);
        await page.locator('#search-button').click();
        await page.screenshot({ path: join(output, 'header-search.png') });
        assert.deepEqual(errors, []);
        await checkPolicy(page, errors);

        return { theme: true, search: true, status: true, policy: true };
    } finally {
        await context.close();
    }
}
