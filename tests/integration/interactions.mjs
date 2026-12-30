import assert from 'node:assert/strict';
import { join } from 'node:path';
import { readFile } from 'node:fs/promises';
import { expectedPackageLinks } from './publications.mjs';

/**
 * Exercise keyboard, touch, WASM, responsive layout, and failure recovery in Chromium.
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
        const errors = [];
        const page = await context.newPage();
        page.on('pageerror', error => errors.push(error.message));
        page.on('console', message => {
            if (message.type() === 'error') {
                errors.push(message.text());
            }
        });

        await checkMobileStartup(context, base);
        await page.goto(base);
        await page.waitForSelector('.topbar:not([inert])');
        await page.waitForFunction(() => document.querySelector('#engine-label').textContent.includes('RUST/WASM'));
        await page.waitForSelector('#profile-view svg');

        assert.ok(await page.locator('#profile-view [data-node-id]').count() > 0);
        results.push({
            check: 'native WASM and canonical SVG',
            engine: await page.locator('#engine-label').textContent(),
        });
        await page.screenshot({ path: join(output, 'browser-desktop.png'), fullPage: true });

        const normalMotion = await page.evaluate(() => document.querySelector('#profile-view svg')
            .getAnimations({ subtree: true }).filter(animation => animation.playState === 'running').length);

        assert.ok(normalMotion > 0);
        await page.locator('#motion-button').click();

        assert.equal(await page.evaluate(() => document.querySelector('#profile-view svg')
            .getAnimations({ subtree: true }).every(animation => animation.playState !== 'running')), true);
        await page.emulateMedia({ reducedMotion: 'reduce' });
        await page.waitForFunction(() => document.querySelector('#motion-button').disabled);

        assert.equal(await page.locator('#motion-button').isDisabled(), true);
        await page.emulateMedia({ reducedMotion: 'no-preference' });
        await page.waitForFunction(() => !document.querySelector('#motion-button').disabled);

        assert.equal(await page.locator('#motion-button').getAttribute('aria-pressed'), 'true');
        results.push({ check: 'pause and live reduced-motion preserve user pause', animations: normalMotion });

        const chrome = await page.evaluate(async () => {
            const state = await (await fetch('./profile-state.json')).json();
            const style = getComputedStyle(document.documentElement);
            return {
                variant: state.profile.variant,
                applied: document.documentElement.dataset.profileVariant,
                primary: style.getPropertyValue('--personal').trim(),
                secondary: style.getPropertyValue('--personal-2').trim(),
            };
        });

        assert.equal(chrome.applied, chrome.variant);
        assert.equal(chrome.primary, chrome.variant === 'organization' ? '#ffb86b' : '#8b7cff');
        assert.equal(chrome.secondary, chrome.variant === 'organization' ? '#5ec8ff' : '#4de7c2');
        await page.emulateMedia({ colorScheme: 'light' });
        await page.waitForFunction(() => getComputedStyle(document.documentElement)
            .getPropertyValue('--personal').trim() ===
            (document.documentElement.dataset.profileVariant === 'organization' ? '#c66b16' : '#6657e8'));

        const lightSecondary = await page.evaluate(() => getComputedStyle(document.documentElement)
            .getPropertyValue('--personal-2').trim());

        assert.equal(lightSecondary, chrome.variant === 'organization' ? '#1d7fbc' : '#008e79');
        await page.emulateMedia({ colorScheme: 'dark' });
        await page.waitForFunction(() => getComputedStyle(document.documentElement)
            .getPropertyValue('--personal').trim() ===
            (document.documentElement.dataset.profileVariant === 'organization' ? '#ffb86b' : '#8b7cff'));
        results.push({ check: 'variant-owned personal and organization chrome in dark and light', ...chrome });

        const projectButton = page.locator('#node-list button').first();
        await checkKeyboardDetails(page, false);
        await checkKeyboardDismissal(page);
        await checkKeyboardDetails(page, true);
        await checkKeyboardDismissal(page);

        const packageState = await (await context.request.get(new URL('profile-state.json', base).href)).json();
        await checkConnections(page, packageState, results);
        const expected = expectedPackageLinks(packageState);
        const memberLinks = (packageState.sections ?? []).flatMap(section => section.rows.map(row => row.url));
        const origins = [...new Set(expected.map(url => new URL(url).origin))];
        const publications = page.locator('#profile-view a[href]');
        const packageLinks = await publications.evaluateAll((links, origins) => links.filter(link =>
            link.closest('[data-module="distribution"]') || origins.includes(new URL(link.getAttribute('href')).origin))
            .map(link => link.getAttribute('href')), origins);

        assert.deepEqual([...packageLinks].sort(), [...expected, ...memberLinks.filter(Boolean)].sort());

        if (packageLinks.length) {
            const first = page.locator(`#profile-view a[href="${packageLinks[0]}"]`).first();
            await first.focus();
            assert.equal(await first.evaluate(element => document.activeElement === element), true);
        }

        results.push({
            check: 'keyboard details and focus return with closed/open navigation, package links',
            packageLinks,
        });

        // A previous keyboard check leaves the disclosure open. Exercise the transition from closed.
        await page.locator('.semantic-profile details').evaluate(element => { element.open = false; });
        await page.setViewportSize({ width: 390, height: 600 });
        await page.evaluate(async () => {
            window.scrollTo(0, 0);
            await new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve)));
        });
        await page.screenshot({ path: join(output, 'browser-mobile-viewport.png') });
        await page.screenshot({ path: join(output, 'browser-mobile.png'), fullPage: true });

        assert.equal(await page.locator('.semantic-profile details').getAttribute('open'), '');
        assert.equal(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth), true);
        await page.locator('.footer').scrollIntoViewIfNeeded();

        assert.equal(await page.locator('.footer').isVisible(), true);
        assert.equal(await page.locator('[data-layer="capabilities"]').isVisible(), true);
        results.push({ check: 'mobile semantic reflow, no horizontal overflow, footer and all layers accessible' });

        // Focus first because a locator click would scroll the header out of the overlap regression.
        await projectButton.focus();
        await page.evaluate(async () => {
            window.scrollTo(0, 0);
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
        await page.locator('[data-layer="systems"]').click();

        const touch = await page.evaluate(async () => {
            const state = await (await fetch('./profile-state.json')).json();
            const rect = document.querySelector('#stage').getBoundingClientRect();
            const node = state.nodes.find(candidate => candidate.kind === 'project');
            const fit = Math.min(rect.width / state.canvas.width, rect.height / state.canvas.height) * 1.08;
            const x = (node.x - state.canvas.width / 2) * fit + rect.width / 2;
            const y = (node.y - state.canvas.height / 2) * fit + rect.height / 2;
            return { x: rect.left + x, y: rect.top + y, name: node.label };
        });

        await page.touchscreen.tap(touch.x, touch.y);

        assert.equal(await page.locator('#detail-title').textContent(), touch.name);
        await page.locator('#detail-close').click();
        results.push({ check: 'touch tap without pointermove activates graph node', node: touch.name });

        const hoverChecks = await checkPausedHoverExit(page, touch);
        results.push({ check: 'paused and reduced-motion hover exit repaint once without simulation', hoverChecks });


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
        await page.screenshot({ path: join(output, 'browser-systems.png'), fullPage: true });

        const wasmProbe = await page.evaluate(async () => {
            const module = await import('./pkg/sourcefield_wasm.js');
            await module.default();
            let rejected = false;

            try {
                new module.Simulator([10, 10], [10, 10], [], [], 1, -1, 1680);
            } catch {
                rejected = true;
            }

            const simulator = new module.Simulator([2200, 1900], [2200, 1900], [], [], 1, 2200, 1900);
            let bounded = true;

            try {
                for (let index = 0; index < 1000; index++) {
                    const positions = simulator.tick(0.05);
                    bounded &&= positions[0] >= 0 && positions[0] <= 2200
                        && positions[1] >= 0 && positions[1] <= 1900;
                }
            } finally {
                simulator.free();
            }

            return { rejected, bounded };
        });

        assert.deepEqual(wasmProbe, { rejected: true, bounded: true });
        results.push({ check: 'actual WASM negative input and custom bounds', ...wasmProbe });

        const reduced = await context.newPage();
        await reduced.emulateMedia({ reducedMotion: 'reduce' });
        await reduced.setViewportSize({ width: 1200, height: 900 });
        await reduced.goto(base);
        await reduced.waitForSelector('#profile-view svg');

        assert.equal(await reduced.locator('#motion-button').isDisabled(), true);
        assert.equal(await reduced.evaluate(() => document.querySelector('#profile-view svg')
            .getAnimations({ subtree: true }).filter(animation => animation.playState === 'running').length), 0);
        results.push({ check: 'initial reduced-motion preference' });
        await reduced.close();

        const fallback = await context.newPage();
        await fallback.route('**/pkg/sourcefield_wasm.js', route => route.abort());
        await fallback.addInitScript(() => {
            const getContext = HTMLCanvasElement.prototype.getContext;
            HTMLCanvasElement.prototype.getContext = function(type, ...args) {
                return type === 'webgl2' ? null : getContext.call(this, type, ...args);
            };
        });

        await fallback.goto(base);
        await fallback.waitForFunction(() => document.querySelector('#engine-label').textContent
            .includes('JAVASCRIPT FALLBACK / CANVAS2D'));

        await fallback.waitForSelector('#profile-view svg');

        assert.equal(await fallback.locator('#profile-view svg').count(), 1);
        results.push({
            check: 'intentional missing WASM and unavailable WebGL fallback',
            engine: await fallback.locator('#engine-label').textContent(),
        });
        await fallback.close();

        const history = await context.newPage();
        const response = await context.request.get(new URL('profile-state.json', base).href);
        assert.ok(response.ok(), 'The current profile state must be available for the history fixture.');

        const current = await response.json();
        const archived = structuredClone(current);

        for (const node of archived.nodes) {
            if (node.kind === 'project') node.label = 'Archived project';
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
        await history.waitForFunction(() => document.querySelector('#history-select').options.length === 2);
        const namespace = history.locator('#domain-button');

        if (await namespace.isVisible()) {
            await namespace.click();
            assert.ok(await history.locator('#profile-view .is-filtered').count() > 0);
        }

        await history.locator('#history-select').selectOption(hash.toLowerCase());
        await history.waitForFunction(() => document.querySelector('#state-label').textContent.toLowerCase().includes('abcd'));

        assert.equal(await history.locator('[data-layer="overview"]').isDisabled(), true);
        await history.emulateMedia({ colorScheme: 'light' });
        await history.waitForFunction(() => matchMedia('(prefers-color-scheme: light)').matches);
        await history.locator('#history-select').selectOption('');
        await history.waitForFunction(() => !document.querySelector('[data-layer="overview"]').disabled);
        assert.equal(await history.locator('#profile-view .is-filtered').count(), 0);
        await history.click('[data-layer="overview"]');
        await history.waitForSelector('#profile-view svg');
        const project = history.locator('#profile-view [data-node-kind="project"][role="button"]').first();

        if (await project.count()) {
            const id = await project.getAttribute('data-node-id');
            const live = current.nodes.find(node => node.id === id);

            await project.press('Enter');

            assert.equal(await project.getAttribute('aria-label'), `Details: ${live.label}`);
            assert.equal(await history.locator('#detail-title').textContent(), live.label);
            await history.click('#detail-close');
        }

        results.push({ check: 'theme change in history restores current SVG labels and details' });

        await history.unroute(`**/history/${filename}`);
        await history.route(`**/history/${filename}`, route => route.fulfill({
            json: { ...current, canvas: { width: -1, height: 1680 } },
        }));

        const countBeforeCorruptHistory = await history.locator('#node-list button').count();
        await history.locator('#history-select').selectOption(hash.toLowerCase());
        await history.waitForFunction(() => document.querySelector('#state-label').textContent
            === 'SNAPSHOT UNAVAILABLE');

        assert.equal(await history.locator('#node-list button').count(), countBeforeCorruptHistory);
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
            await generated.waitForFunction(() => document.querySelector('#history-select').options.length > 1);
            await generated.locator('#history-select').selectOption(day);
            await generated.waitForFunction(date => document.querySelector('#state-label').textContent
                .startsWith(date), day);

            assert.equal(await generated.locator('[data-layer="overview"]').isDisabled(), true);
            assert.equal(await generated.locator('#node-list button').count(), JSON.parse(archiveBytes).nodes.filter(node => node.kind !== 'domain').length);
            await generated.close();
            results.push({ check: 'real Rust producer history archive selected', hash: entry.hash });
        }

        assert.deepEqual(errors, []);
        results.push({ check: 'normal load has no browser errors or CSP violations', errors });
        assert.equal(results.length, producerDirectory ? 17 : 16);

        return { results };
    } finally {
        await context.close();
    }
}

/**
 * Open a cold mobile page while optional history is pending, then operate the visible controls.
 * @param {import('playwright').BrowserContext} context Isolated browser context.
 * @param {string} base Root of the generated site.
 */
async function checkMobileStartup(context, base) {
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
        await page.waitForSelector('#profile-view svg', { state: 'attached' });
        const motion = page.locator('#motion-button');
        await motion.click();

        // Assert
        assert.equal(await motion.getAttribute('aria-pressed'), 'true');
        assert.equal(await page.locator('.semantic-profile details').evaluate(element => element.open), true);

        if (await page.locator('#domain-button').isVisible()) {
            await checkMobileNamespace(page);
        }
    } finally {
        history.resolve();
        await page.close();
    }
}

/** Check that a narrow viewport exposes the selected namespace in text and to assistive technology. */
async function checkMobileNamespace(page) {
    // Arrange
    const button = page.locator('#domain-button');
    const label = page.locator('#domain-label');
    const before = await label.textContent();

    // Act
    await button.click();

    // Assert
    const current = await label.textContent();
    assert.notEqual(current, before);
    assert.equal(await label.isVisible(), true);
    assert.ok((await button.getAttribute('aria-label')).includes(current));
    assert.equal(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth), true);
}

/**
 * Open details by keyboard without assuming the navigation's initial disclosure state.
 * @param {import('playwright').Page} page Loaded interactive profile.
 * @param {boolean} initiallyOpen Disclosure state for this independent regression case.
 * @returns {Promise<void>} Resolves after keyboard activation and focus checks pass.
 */
async function checkKeyboardDetails(page, initiallyOpen) {
    // Arrange
    const navigation = page.locator('.semantic-profile details');
    const projectButton = page.locator('#node-list button').first();
    await navigation.evaluate((element, open) => { element.open = open; }, initiallyOpen);

    // A blind toggle closes an expanded list, leaving keyboard focus on its summary.
    if (!await navigation.evaluate(element => element.open)) {
        await page.locator('.semantic-profile summary').click();
    }

    await projectButton.focus();

    // Act
    await page.keyboard.press('Enter');

    // Assert
    assert.equal(await page.locator('#detail-panel').getAttribute('aria-hidden'), 'false',
        `Keyboard activation must open details with initially ${initiallyOpen ? 'open' : 'closed'} navigation.`);
    assert.equal(await page.locator('#detail-close').evaluate(element => document.activeElement === element), true);
}

/** Leading projects come first, and their technologies explain themselves in the inspector. */
async function checkConnections(page, state, results) {
    // Arrange
    const featured = state.presentation?.featured ?? [];
    const edge = state.edges.find(candidate => candidate.purpose);
    await page.locator('.semantic-profile details').evaluate(element => { element.open = true; });

    // Act
    const first = await page.locator('#node-list button').evaluateAll((buttons, count) =>
        buttons.slice(0, count).map(button => button.dataset.nodeId), featured.length);

    // Assert
    assert.deepEqual(first, featured);
    if (edge) {
        await page.locator(`#node-list button[data-node-id="${edge.to}"]`).press('Enter');
        const technology = state.nodes.find(node => node.id === edge.from).label;
        const details = await page.locator('#detail-list li').allTextContents();
        assert.ok(details.includes(`Integrates ${technology}: ${edge.purpose}`), details.join(' / '));
        await page.keyboard.press('Escape');
    }

    results.push({ check: 'leading projects and technology purposes', featured: featured.length, purpose: Boolean(edge) });
}

/** Verify Escape closes the inspector and restores focus to its initiating project button. */
async function checkKeyboardDismissal(page) {
    // Arrange
    const projectButton = page.locator('#node-list button').first();

    // Act
    await page.keyboard.press('Escape');

    // Assert
    assert.equal(await page.locator('#detail-panel').getAttribute('aria-hidden'), 'true');
    assert.equal(await projectButton.evaluate(element => document.activeElement === element), true);
}

/**
 * Verify Chromium canvas invalidation without exposing production runtime internals.
 * @param {import('playwright').Page} page Browser with a paused Systems layer.
 * @param {{x: number, y: number}} point Visible project coordinates in the current viewport.
 * @returns {Promise<object[]>} Observed repaint and simulation counts for each motion preference.
 */
async function checkPausedHoverExit(page, point) {
    await page.evaluate(async () => {
        const module = await import('./pkg/sourcefield_wasm.js');
        const clear = CanvasRenderingContext2D.prototype.clearRect;
        const advance = module.Simulator.prototype.advance;
        window.hoverProbe = { paints: 0, advances: 0 };
        CanvasRenderingContext2D.prototype.clearRect = function(...args) {
            if (this.canvas.id === 'label-canvas') window.hoverProbe.paints++;

            return clear.apply(this, args);
        };
        module.Simulator.prototype.advance = function(...args) {
            window.hoverProbe.advances++;

            return advance.apply(this, args);
        };
        window.restoreHoverProbe = () => {
            CanvasRenderingContext2D.prototype.clearRect = clear;
            module.Simulator.prototype.advance = advance;
            delete window.hoverProbe;
            delete window.restoreHoverProbe;
        };
    });

    const checks = [];
    const settle = () => page.evaluate(() => new Promise(resolve =>
        requestAnimationFrame(() => requestAnimationFrame(() => requestAnimationFrame(resolve)))));

    try {
        for (const reducedMotion of ['no-preference', 'reduce']) {
            // Arrange
            await page.emulateMedia({ reducedMotion });
            await page.mouse.move(1, 1);
            await settle();
            await page.mouse.move(point.x, point.y);
            await settle();
            const before = await page.evaluate(() => ({ ...window.hoverProbe }));

            // Act
            await page.mouse.move(1, 1);
            await settle();
            const after = await page.evaluate(() => ({ ...window.hoverProbe }));

            // Assert
            assert.equal(after.paints - before.paints, 1, `${reducedMotion}: hover exit needs one repaint`);
            assert.equal(after.advances - before.advances, 0, `${reducedMotion}: simulation must stay paused`);
            assert.equal(await page.locator('#motion-button').getAttribute('aria-pressed'), 'true');
            checks.push({
                reducedMotion,
                paints: after.paints - before.paints,
                advances: after.advances - before.advances,
            });
        }
    } finally {
        await page.evaluate(() => window.restoreHoverProbe());
        await page.emulateMedia({ reducedMotion: 'no-preference' });
    }

    return checks;
}
