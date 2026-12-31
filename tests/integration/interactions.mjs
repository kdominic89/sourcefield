import assert from 'node:assert/strict';
import { join } from 'node:path';
import { readFile } from 'node:fs/promises';
import { moveHistory, openEntry, readState, watchContext } from './artwork.mjs';

/**
 * Exercise keyboard, touch, responsive layout, history, and failure recovery in Chromium.
 * @param {{browser: import('playwright').Browser, base: string, output: string, results?: object[]}} options
 * Browser, site, output directory and optional progress collector.
 * @returns {Promise<{results: object[]}>} Results for all interaction groups.
 */
export async function runInteractionChecks({ browser, base, output, results = [] }) {
    const context = await browser.newContext({
        viewport: { width: 1500, height: 1100 },
        colorScheme: 'dark',
        hasTouch: true,
    });

    try {
        const errors = await watchContext(context);
        const page = await context.newPage();
        const state = await readState(context, base);

        await checkMobileStartup(context, base, state);
        await page.goto(base);
        await page.waitForSelector('.dock:not([inert])');

        assert.equal(await page.locator('#engine-label').textContent(), 'WebGL2');
        assert.equal(await page.evaluate(() => document.documentElement.dataset.profileVariant), state.profile.variant);
        results.push({ check: 'interactive field with the published variant', variant: state.profile.variant });
        await page.screenshot({ path: join(output, 'browser-desktop.png'), fullPage: true });

        await page.locator('#motion-button').click();
        await page.emulateMedia({ reducedMotion: 'reduce' });
        await page.waitForFunction(() => document.querySelector('#motion-button').disabled);
        await page.emulateMedia({ reducedMotion: 'no-preference' });
        await page.waitForFunction(() => !document.querySelector('#motion-button').disabled);

        assert.equal(await page.locator('#motion-button').getAttribute('aria-pressed'), 'true');
        results.push({ check: 'pause survives a change of the reduced-motion preference' });

        const projectButton = page.locator('.card button').first();
        await checkKeyboardDetails(page);
        await checkKeyboardDismissal(page);
        await checkConnections(page, state, results);
        // This opens every entry, so the camera must not travel to each of them.
        await page.emulateMedia({ reducedMotion: 'reduce' });
        await page.waitForFunction(() => document.querySelector('#motion-button').disabled);
        await checkLinks(page, state);
        await page.emulateMedia({ reducedMotion: 'no-preference' });
        await page.waitForFunction(() => !document.querySelector('#motion-button').disabled);
        results.push({ check: 'keyboard details, public links and focus return' });

        await page.setViewportSize({ width: 390, height: 600 });
        await page.evaluate(async () => {
            window.scrollTo({ top: 0, behavior: 'instant' });
            await new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve)));
        });
        await page.screenshot({ path: join(output, 'browser-mobile-viewport.png') });
        await page.screenshot({ path: join(output, 'browser-mobile.png'), fullPage: true });

        assert.equal(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth), true);
        await page.locator('.footer').scrollIntoViewIfNeeded();

        assert.equal(await page.locator('.footer').isVisible(), true);
        assert.equal(await page.locator('button[data-form="capabilities"]').isVisible(), true);
        results.push({ check: 'mobile semantic reflow, no horizontal overflow, footer and all formations accessible' });

        // Focus first because a locator click would scroll the header out of the overlap regression.
        await projectButton.focus();
        await page.evaluate(async () => {
            window.scrollTo({ top: 0, behavior: 'instant' });
            await new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve)));
        });

        await page.keyboard.press('Enter');
        assert.equal(await page.evaluate(() => window.scrollY), 0);
        assert.equal(await page.locator('#detail-panel').getAttribute('aria-hidden'), 'false');
        const inspectorClose = page.locator('#detail-close');
        await page.waitForFunction(() => document.querySelector('#detail-panel').getAnimations()
            .every(animation => animation.playState !== 'running'));
        await page.screenshot({ path: join(output, 'browser-mobile-inspector.png') });

        const closeIsUnobscured = await inspectorClose.evaluate(element => {
            const bounds = element.getBoundingClientRect();
            const hit = document.elementFromPoint(bounds.x + bounds.width / 2, bounds.y + bounds.height / 2);

            return hit?.closest('button') === element;
        });

        assert.equal(closeIsUnobscured, true);
        await inspectorClose.click();
        assert.equal(await page.locator('#detail-panel').getAttribute('aria-hidden'), 'true');
        results.push({ check: 'mobile inspector close stays above header chrome and accepts pointer input' });

        await page.setViewportSize({ width: 1500, height: 1100 });
        await page.evaluate(() => window.scrollTo({ top: 0, behavior: 'instant' }));
        const project = state.nodes.find(node => node.kind === 'project');
        const touch = await settledCenter(page, `#nodes [data-id="${project.id}"] .orb`);
        await page.touchscreen.tap(touch.x, touch.y);

        assert.equal(await page.locator('#detail-title').textContent(), project.label);
        await page.locator('#detail-close').click();
        await settledCenter(page, `#nodes [data-id="${project.id}"] .orb`);
        results.push({ check: 'touch opens the details of a project' });

        // CDP emits a real cancellation; a DOM event would bypass Chromium's pointer synthesis.
        const cdp = await context.newCDPSession(page);
        await cdp.send('Input.dispatchTouchEvent', {
            type: 'touchStart',
            touchPoints: [{ x: touch.x, y: touch.y }],
        });
        await cdp.send('Input.dispatchTouchEvent', { type: 'touchCancel', touchPoints: [] });
        await cdp.detach();

        assert.equal(await page.locator('#detail-panel').getAttribute('aria-hidden'), 'true');
        results.push({ check: 'actual touch cancellation does not select a node' });
        // Both history pages rest, because a moving field slows down a browser without a graphics card.
        const history = await context.newPage();
        await history.emulateMedia({ reducedMotion: 'reduce' });
        const current = state;
        const archived = structuredClone(current);

        for (const node of archived.nodes) {
            if (node.kind === 'project') Object.assign(node, { label: 'Archived project', surface_label: null });
        }

        const hash = 'ABCDEF0123456789';
        const filename = `${hash.toLowerCase()}.json`;
        const generatedAt = '2026-09-01T00:00:00Z';
        await history.route('**/history/index.json', route => route.fulfill({
            json: { schema_version: 4, states: [
                { hash, generated_at: generatedAt, file: filename, state_schema: archived.schema_version },
            ] },
        }));
        await history.route(`**/history/${filename}`, route => route.fulfill({
            json: { ...archived, semantic_hash: hash, generated_at: generatedAt },
        }));

        await history.goto(base);
        await history.waitForFunction(() => document.querySelector('#history-range').max === '1');
        const owners = history.locator('#owners button');
        const filtered = await owners.count() > 1;
        if (filtered) await owners.first().click();

        await moveHistory(history, 0);
        await history.waitForSelector('#archive:not([hidden])');

        assert.equal(await history.locator('#archive-label').textContent(), 'Viewing 1 Sept 2026');
        // An owner that both states have stays the filter.
        assert.equal(await history.locator('#owners [aria-pressed="true"]').count(), Number(filtered));
        if (filtered) await owners.first().click();
        assert.ok((await history.locator('.node-project .tag b').allTextContents()).includes('Archived project'));
        await history.emulateMedia({ colorScheme: 'light' });
        await history.waitForFunction(() => matchMedia('(prefers-color-scheme: light)').matches);
        await history.locator('#archive-close').click();
        await history.waitForFunction(() => document.querySelector('#archive').hidden);
        assert.equal(await history.locator('#history-range').inputValue(), '1');
        await history.locator(`#nodes [data-id="${project.id}"]`).press('Enter');
        assert.equal(await history.locator('#detail-title').textContent(), project.label);
        await history.click('#detail-close');

        results.push({ check: 'theme change in history restores current labels and details', filtered });

        await history.unroute(`**/history/${filename}`);
        await history.route(`**/history/${filename}`, route => route.fulfill({
            json: { ...current, canvas: { width: -1, height: 1680 } },
        }));

        // The page keeps states that it has read, so only a new visit asks for the damaged file.
        await history.reload();
        await history.waitForFunction(() => document.querySelector('#history-range').max === '1');
        const cards = await history.locator('.card').allTextContents();
        await moveHistory(history, 0);
        await history.waitForFunction(() => document.querySelector('#toast').textContent
            === 'This earlier state could not be loaded');

        assert.equal(await history.locator('#history-range').inputValue(), '1');
        assert.equal(await history.locator('#archive').isVisible(), false);
        assert.deepEqual(await history.locator('.card').allTextContents(), cards);
        results.push({ check: 'corrupt historical canvas rejected without replacing active nodes' });
        await history.close();

        const producerDirectory = process.env.SOURCEFIELD_TEST_HISTORY_OUTPUT;

        if (producerDirectory) {
            // Consume bytes emitted by the Rust producer, rather than recreating its naming rules.
            const indexBytes = await readFile(join(producerDirectory, 'index.json'));
            const index = JSON.parse(indexBytes);
            const entry = index.states.find(item => /[A-F]/.test(item.hash));
            assert.ok(entry, 'The producer fixture must exercise uppercase alphabetic hash digits.');
            assert.equal(entry.file, `${entry.hash.toLowerCase()}.json`);
            const archiveBytes = await readFile(join(producerDirectory, entry.file));
            const timelineBytes = await readFile(join(producerDirectory, index.timeline));
            const day = entry.generated_at.slice(0, 10);
            const generated = await context.newPage();
            await generated.emulateMedia({ reducedMotion: 'reduce' });
            await generated.route('**/history/index.json', route => route.fulfill({
                body: indexBytes, contentType: 'application/json',
            }));
            await generated.route(`**/history/${index.timeline}`, route => route.fulfill({
                body: timelineBytes, contentType: 'application/json',
            }));
            await generated.route(`**/history/${entry.file}`, route => route.fulfill({
                body: archiveBytes, contentType: 'application/json',
            }));

            await generated.goto(base);
            await generated.waitForFunction(() => Number(document.querySelector('#history-range').max) > 0);
            await generated.evaluate(date => {
                const range = document.querySelector('#history-range');
                const choose = position => {
                    range.value = position;
                    range.dispatchEvent(new Event('input'));
                };
                let position = 0;
                choose(position);
                while (!range.getAttribute('aria-valuetext').startsWith(date) && position < Number(range.max)) {
                    choose(++position);
                }
            }, day);
            await generated.waitForSelector('#archive:not([hidden])');

            assert.ok((await generated.locator('#history-range').getAttribute('aria-valuetext')).startsWith(day));
            assert.equal(await generated.locator('.card').count(),
                JSON.parse(archiveBytes).nodes.filter(node => node.kind === 'project').length);
            await generated.close();
            results.push({ check: 'real Rust producer history archive selected', hash: entry.hash });
        }

        assert.deepEqual(errors, []);
        results.push({ check: 'normal load has no browser errors or CSP violations', errors });
        assert.equal(results.length, producerDirectory ? 12 : 11);

        return { results };
    } finally {
        await context.close();
    }
}

/**
 * Open a cold mobile page while optional history is pending, then operate the visible controls.
 * @param {import('playwright').BrowserContext} context Isolated browser context.
 * @param {string} base Root of the generated site.
 * @param {object} state Published snapshot.
 */
async function checkMobileStartup(context, base, state) {
    // Arrange
    const page = await context.newPage();
    const history = Promise.withResolvers();

    try {
        await page.setViewportSize({ width: 390, height: 600 });
        await page.route('**/history/index.json', async route => {
            await history.promise;
            await route.fulfill({ json: { schema_version: 3, states: [] } });
        });

        // Act
        await Promise.all([page.waitForRequest('**/history/index.json'), page.goto(base)]);
        await page.waitForSelector('.dock:not([inert])');
        const motion = page.locator('#motion-button');
        await motion.click();

        // Assert
        assert.equal(await motion.getAttribute('aria-pressed'), 'true');
        const listed = await page.locator('.card').count();
        assert.equal(listed, state.nodes.filter(node => node.kind === 'project').length);

        const owner = page.locator('#owners button').first();
        if (await owner.isVisible()) {
            await owner.click();
            assert.equal(await owner.getAttribute('aria-pressed'), 'true');
            assert.ok(await page.locator('.card').count() < listed);
        }

        assert.equal(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth), true);
    } finally {
        history.resolve();
        await page.close();
    }
}

/** Wait until an entry rests, then return the center of its artwork. */
export async function settledCenter(page, selector) {
    return page.locator(selector).evaluate(async element => {
        let previous = { x: NaN, y: NaN };

        for (let frame = 0; frame < 600; frame++) {
            const box = element.getBoundingClientRect();
            const point = { x: box.x + box.width / 2, y: box.y + box.height / 2 };
            if (box.width && Math.hypot(point.x - previous.x, point.y - previous.y) < .02) return point;

            previous = point;
            await new Promise(resolve => requestAnimationFrame(resolve));
        }

        throw new Error('The field does not come to rest');
    });
}

/** Open details by keyboard from a card, moving the focus into them. */
async function checkKeyboardDetails(page) {
    await page.locator('.card button').first().focus();

    await page.keyboard.press('Enter');
    await page.waitForSelector('.detail-panel.is-open');

    assert.equal(await page.locator('#detail-panel').getAttribute('aria-hidden'), 'false');
    assert.equal(await page.locator('#detail-title').evaluate(element => document.activeElement === element), true);
}

/** Every published node keeps its public destination in the details. A family opens its project. */
async function checkLinks(page, state) {
    const projects = new Map(state.edges.filter(edge => edge.kind === 'publishes' && edge.from.startsWith('project:'))
        .map(edge => [edge.to, state.nodes.find(node => node.id === edge.from)]));

    for (const node of state.nodes.filter(candidate => candidate.kind !== 'domain')) {
        const { label, url } = projects.get(node.id) ?? node;
        await openEntry(page, node.id);

        assert.ok((await page.locator('#detail-title').textContent()).length > 0, label);
        assert.equal(await page.locator('#detail-link').getAttribute('href'), url ?? null, node.id);
    }

    await page.keyboard.press('Escape');
}

/** Leading projects come first, and their technologies explain themselves in the inspector. */
async function checkConnections(page, state, results) {
    // Arrange
    const featured = state.presentation?.featured ?? [];
    const edge = state.edges.find(candidate => candidate.purpose);

    // Act
    const first = await page.locator('.card button').evaluateAll((cards, count) =>
        cards.slice(0, count).map(card => card.dataset.open), featured.length);

    // Assert
    assert.deepEqual(first, featured);
    if (edge) {
        await openEntry(page, edge.to);
        const technology = state.nodes.find(node => node.id === edge.from).label;
        const details = await page.locator('#detail-content li').allTextContents();
        assert.ok(details.some(text => text === `${technology}${edge.purpose}`), details.join(' / '));
        await page.keyboard.press('Escape');
    }

    results.push({ check: 'leading projects and technology purposes', featured: featured.length,
        purpose: Boolean(edge) });
}

/** Verify Escape closes the inspector and restores focus to its initiating project button. */
async function checkKeyboardDismissal(page) {
    // Arrange
    const projectButton = page.locator('.card button').first();

    // Act
    await page.keyboard.press('Escape');

    // Assert
    assert.equal(await page.locator('#detail-panel').getAttribute('aria-hidden'), 'true');
    assert.equal(await projectButton.evaluate(element => document.activeElement === element), true);
}
