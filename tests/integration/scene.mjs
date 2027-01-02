import assert from 'node:assert/strict';
import { join } from 'node:path';
import { readState, watchContext } from './artwork.mjs';
import { settledCenter } from './interactions.mjs';
import { withoutWebGL } from './sections.mjs';

const FORMS = ['field', 'systems', 'capabilities'];

/** Count the draw calls of both renderers, so idle frames are observable from outside. */
function countDraws() {
    globalThis.draws = 0;
    for (const [prototype, name] of [[WebGL2RenderingContext.prototype, 'clear'],
        [CanvasRenderingContext2D.prototype, 'fillRect']]) {
        const draw = prototype[name];
        prototype[name] = function(...options) {
            globalThis.draws++;

            return draw.apply(this, options);
        };
    }
}

/** Open the page and wait until its controls work. */
async function openField(context, base) {
    const page = await context.newPage();
    await page.goto(base);
    await page.waitForSelector('.dock:not([inert])');

    return page;
}

/** Return the number of draw calls while nothing happens. */
async function idleDraws(page) {
    return page.evaluate(async () => {
        const wait = milliseconds => new Promise(resolve => setTimeout(resolve, milliseconds));
        // Without a graphics card one frame can take longer than one of these steps.
        for (let attempt = 0, quiet = 0; attempt < 80 && quiet < 4; attempt++) {
            const before = globalThis.draws;
            await wait(150);
            quiet = globalThis.draws === before ? quiet + 1 : 0;
        }

        const settled = globalThis.draws;
        await wait(250);

        return globalThis.draws - settled;
    });
}

/** Count the pixels in a clear color that the canvas shows without the entries above it. */
async function coloredPixels(page) {
    await page.evaluate(() => document.querySelector('#nodes').style.setProperty('visibility', 'hidden'));
    const image = (await page.locator('#stage').screenshot()).toString('base64');

    return page.evaluate(async image => {
        document.querySelector('#nodes').style.removeProperty('visibility');
        const bytes = Uint8Array.from(atob(image), character => character.charCodeAt(0));
        const bitmap = await createImageBitmap(new Blob([bytes], { type: 'image/png' }));
        const canvas = new OffscreenCanvas(bitmap.width, bitmap.height);
        const context = canvas.getContext('2d');
        context.drawImage(bitmap, 0, 0);
        // The middle is free of controls in every formation.
        const { data } = context.getImageData(0, bitmap.height * .3, bitmap.width, bitmap.height * .4);
        let count = 0;
        for (let index = 0; index < data.length; index += 4) {
            const channels = [data[index], data[index + 1], data[index + 2]];
            // Backgrounds are nearly gray in both themes. Lines and glows are not.
            if (Math.max(...channels) - Math.min(...channels) > 45) count++;
        }

        return count;
    }, image);
}

/** Read visible entries with the area of their artwork. */
async function entries(page) {
    return page.evaluate(() => {
        const stage = document.querySelector('#nodes').getBoundingClientRect();

        return [...document.querySelectorAll('.node:not([hidden])[aria-hidden="false"]')]
            .filter(node => !node.classList.contains('node-heading')).map(node => {
                const box = node.querySelector('.orb').getBoundingClientRect();

                return { id: node.dataset.id, x: box.x + box.width / 2 - stage.x, y: box.y + box.height / 2 - stage.y,
                    size: box.width, inside: box.left >= stage.left - 1 && box.right <= stage.right + 1 &&
                        box.top >= stage.top - 1 && box.bottom <= stage.bottom + 1 };
            });
    });
}

/** Names in the Systems formation that reach under the artwork of another entry. */
async function coveredNames(page) {
    return page.evaluate(() => {
        const nodes = [...document.querySelectorAll('.node:not([hidden])[aria-hidden="false"]')];
        const box = (node, selector) => node.querySelector(selector).getBoundingClientRect();

        return nodes.filter(node => node.dataset.mode === 'right').flatMap(node => {
            const name = box(node, '.tag b');

            return nodes.filter(other => {
                if (other === node || other.classList.contains('node-heading')) return false;
                const art = box(other, '.orb');

                return name.left < art.right && name.right > art.left &&
                    name.top + 4 < art.bottom && name.bottom - 4 > art.top;
            }).map(other => `${node.dataset.id} / ${other.dataset.id}`);
        });
    });
}

/** A heading names few registries and counts many, so it never squeezes the whole formation. */
async function checkHeadings(page) {
    const widths = await page.locator('.node-heading .tag b').evaluateAll(names => names.map(name => name.offsetWidth));
    assert.ok(widths.every(width => width < 360), `heading of ${Math.max(...widths)} pixels`);
}

/** Show all formations and require that every owner is inside the stage and apart from the others. */
async function checkFormations(page, state, output, name) {
    const owners = state.nodes.filter(node => ['project', 'domain'].includes(node.kind)).map(node => node.id);
    const result = {};

    for (const form of FORMS) {
        await page.locator(`button[data-form="${form}"]`).click();
        await page.mouse.move(2, 2);
        await settledCenter(page, `#nodes [data-id="${owners.at(-1)}"] .orb`);
        const shown = await entries(page);
        const byId = new Map(shown.map(entry => [entry.id, entry]));
        const expected = form === 'field' ? owners : owners.filter(id => id.startsWith('project:'));

        assert.equal(await page.locator(`button[data-form="${form}"]`).getAttribute('aria-pressed'), 'true');
        for (const id of expected) assert.ok(byId.get(id)?.inside, `${name}/${form}: ${id} is outside the stage`);

        for (const [index, id] of expected.entries()) {
            for (const other of expected.slice(index + 1)) {
                const [left, right] = [byId.get(id), byId.get(other)];
                const distance = Math.hypot(left.x - right.x, left.y - right.y);
                assert.ok(distance > (left.size + right.size) * .4, `${name}/${form}: ${id} covers ${other}`);
            }
        }

        if (form === 'systems') {
            assert.deepEqual(await coveredNames(page), [], `${name}: names under other artwork`);
            await checkHeadings(page);
        }

        if (form === 'capabilities') {
            const technologies = state.nodes.filter(node => node.kind === 'technology');
            assert.ok(technologies.every(node => byId.has(node.id)));
        }

        await page.screenshot({ path: join(output, `scene-${name}-${form}.png`) });
        const colored = await coloredPixels(page);
        // Few thin lines are enough for a small profile, but an empty canvas has no such pixel.
        // Rows show their packages without lines.
        const rows = await page.locator('#stage.rows').count();
        assert.ok(rows || colored > 25, `${name}/${form}: the canvas shows only ${colored} colored pixels`);
        result[form] = { entries: shown.length, colored };
    }

    await page.locator('button[data-form="field"]').click();

    return result;
}

/** Drag, zoom, focus, owner filter, immersive mode and roles on the WebGL2 renderer. */
async function checkControls(page, state) {
    const project = state.nodes.find(node => node.kind === 'project');
    const selector = `#nodes [data-id="${project.id}"]`;
    const zoom = page.locator('#reset-button');

    // A paused field rests, so the pointer cannot miss a moving target.
    await page.locator('#motion-button').click();
    const point = await settledCenter(page, `${selector} .orb`);
    await page.mouse.move(point.x, point.y);
    await page.mouse.down();
    await page.mouse.move(point.x + 60, point.y + 20, { steps: 4 });
    await page.mouse.up();
    assert.equal(await page.locator('#detail-panel').getAttribute('aria-hidden'), 'true', 'a drag must not select');

    await page.mouse.wheel(0, 40);
    assert.equal(await zoom.textContent(), '100%', 'the wheel scrolls the page');
    await page.evaluate(() => window.scrollTo(0, 0));
    await page.locator('#zoom-in').click();
    assert.equal(await zoom.textContent(), '125%');
    await zoom.click();
    assert.equal(await zoom.textContent(), '100%');

    await page.locator(selector).press('Enter');
    assert.equal(await page.locator('#detail-title').textContent(), project.label);
    const focus = await settledCenter(page, `${selector} .orb`);
    const panel = await page.locator('#detail-panel').boundingBox();
    assert.ok(focus.x < panel.x, 'the selected project stays beside its details');
    await page.keyboard.press('Escape');
    assert.equal(await page.locator(selector).evaluate(element => document.activeElement === element), true);

    const owners = page.locator('#owners button');
    const domains = state.nodes.filter(node => node.kind === 'domain');
    if (domains.length > 1) {
        assert.equal(await owners.count(), domains.length);
        await owners.first().click();
        const id = await owners.first().getAttribute('data-owner');
        const hidden = state.nodes.filter(node => node.kind === 'project' && node.domain !== id).map(node => node.id);
        assert.ok((await entries(page)).every(entry => !hidden.includes(entry.id)));
        await owners.first().click();
        assert.equal(await page.locator('#owners [aria-pressed="true"]').count(), 0);
    } else {
        assert.equal(await page.locator('#owners').isVisible(), false);
    }

    assert.equal(await page.locator('#roles').isVisible(), false);
    await page.locator('button[data-form="capabilities"]').click();
    await page.locator('[data-role="built"]').click();
    assert.equal(await page.locator('[data-role="built"]').getAttribute('aria-pressed'), 'true');
    await page.locator('button[data-form="field"]').click();

    await page.locator('#immersive-button').click();
    const full = await page.locator('#stage').boundingBox();
    const viewport = page.viewportSize();
    assert.deepEqual([full.width, full.height], [viewport.width, viewport.height]);
    const { x, y } = { x: viewport.width / 2, y: viewport.height / 2 };
    await page.mouse.move(x, y);
    await page.mouse.wheel(0, -200);
    await page.waitForFunction(() => document.querySelector('#reset-button').textContent !== '100%');
    await page.keyboard.press('Escape');
    assert.equal(await page.locator('#immersive-button').getAttribute('aria-pressed'), 'false');

    return { owners: domains.length };
}

/** An open hub keeps the field as large as before, with the hub and its projects inside. */
async function checkHubs(page, state) {
    const stage = page.locator('#stage');
    const closed = await stage.boundingBox();

    for (const hub of state.nodes.filter(node => node.kind === 'domain')) {
        const selector = `#nodes [data-id="${hub.id}"]`;
        await page.locator(selector).press('Enter');
        assert.equal(await page.locator('#detail-title').textContent(), hub.label);
        await settledCenter(page, `${selector} .orb`);

        const open = await stage.boundingBox();
        assert.deepEqual([open.width, open.height], [closed.width, closed.height], `${hub.id} resizes the field`);
        const shown = new Map((await entries(page)).map(entry => [entry.id, entry]));
        assert.ok(shown.get(hub.id)?.inside, `${hub.id} is outside the field`);

        await page.keyboard.press('Escape');
        await settledCenter(page, `${selector} .orb`);
    }
}

/** The WebGL2 field: formations, controls, idle frames and a lost graphics context. */
async function checkWebGL(browser, base, output) {
    const context = await browser.newContext({ viewport: { width: 1440, height: 900 }, colorScheme: 'dark' });

    try {
        const errors = await watchContext(context);
        await context.addInitScript(countDraws);
        const state = await readState(context, base);
        const page = await openField(context, base);
        assert.equal(await page.locator('#engine-label').textContent(), 'WebGL2');
        await page.locator('#motion-button').click();
        const formations = await checkFormations(page, state, output, 'webgl');
        assert.equal(await idleDraws(page), 0, 'a paused field must not draw');
        await page.locator('#motion-button').click();
        const controls = await checkControls(page, state);
        await checkHubs(page, state);

        await page.evaluate(async () => {
            const loss = document.querySelector('#stage canvas').getContext('webgl2').getExtension('WEBGL_lose_context');
            const event = name => new Promise(resolve =>
                document.querySelector('#stage canvas').addEventListener(name, resolve, { once: true }));
            const lost = event('webglcontextlost');
            loss.loseContext();
            await lost;
            const restored = event('webglcontextrestored');
            setTimeout(() => loss.restoreContext(), 50);
            await restored;
        });
        await idleDraws(page);
        assert.ok(await coloredPixels(page) > 100, 'the field returns after a lost graphics context');
        assert.deepEqual(errors, []);

        return { formations, controls, contextRestored: true };
    } finally {
        await context.close();
    }
}

/** Browsers without WebGL2 keep every formation, without the supernova. */
async function checkFallback(browser, base, output) {
    const context = await browser.newContext({
        viewport: { width: 1200, height: 800 }, colorScheme: 'light', reducedMotion: 'reduce',
    });

    try {
        const errors = await watchContext(context);
        await context.addInitScript(withoutWebGL);
        await context.addInitScript(countDraws);
        const state = await readState(context, base);
        const page = await openField(context, base);
        assert.equal(await page.locator('#engine-label').textContent(), 'Canvas 2D');
        await page.locator('#burst-button').waitFor({ state: 'hidden' });
        const formations = await checkFormations(page, state, output, 'canvas');

        await page.emulateMedia({ reducedMotion: 'no-preference' });
        await page.waitForFunction(() => !document.querySelector('#motion-button').disabled);
        const before = await page.evaluate(() => globalThis.draws);
        await page.waitForFunction(count => globalThis.draws > count + 5, before);
        await page.locator('#motion-button').click();
        assert.equal(await idleDraws(page), 0, 'a paused field must not draw');
        assert.deepEqual(errors, []);

        return { ...formations, motion: true };
    } finally {
        await context.close();
    }
}

/** Add two repositories and a few counted ones to the published state, whatever profile is tested. */
async function addRepositories(context) {
    await context.route('**/profile-state.json', async route => {
        const response = await route.fetch();
        const state = await response.json();
        const { domain, x, y } = state.nodes.find(node => node.kind === 'domain');
        const project = state.nodes.find(node => node.kind === 'project');
        const icon = state.nodes.find(node => node.icon)?.icon;

        for (const [name, options] of [['lint', { icon, image: { name: 'ghcr.io/sample/lint', version: '1.4.0' } }],
            ['spec', {}]]) {
            const id = `repository:${name}`;
            state.nodes.push({ id, kind: 'repository', domain, label: name, summary: `Checks ${name}`, x, y, radius: 12,
                visibility: 'public', url: `https://github.com/sample/${name}`, ...options });
            state.edges.push({ from: project.id, to: id, kind: 'uses', weight: .1 });
        }

        Object.assign(state.stats, { personal_public_repositories: 20, organization_public_repositories: 20 });
        await route.fulfill({ response, json: state });
    });
}

/** Press one depth button and wait until the flight ends. */
async function changeDepth(page, button, level) {
    await page.locator(button).click();
    await page.waitForFunction(level => {
        const { classList } = document.querySelector('#stage');

        return level === Number(classList.contains('far')) + Number(classList.contains('wide'));
    }, level);
    assert.equal(await idleDraws(page), 0, 'a paused field must not draw');
}

/** Names that two entries would show at the same place. */
async function crossedNames(page) {
    return page.evaluate(() => {
        const names = [...document.querySelectorAll('.node:not([hidden], .mute)')]
            .map(node => ({ id: node.dataset.id, box: node.querySelector('.tag b').getBoundingClientRect() }))
            .filter(({ box }) => box.width);

        return names.flatMap(({ id, box }, index) => names.slice(index + 1)
            .filter(({ box: other }) => box.left < other.right - 2 && box.right > other.left + 2 &&
                box.top < other.bottom - 2 && box.bottom > other.top + 2).map(other => `${id} / ${other.id}`));
    });
}

/** Zoom out to galaxies and nebulae, through the other formations and back to the same picture. */
async function checkDepth(browser, base, output, { name, webgl = true, ...options }) {
    const context = await browser.newContext({ colorScheme: 'dark', ...options });

    try {
        const errors = await watchContext(context);
        await addRepositories(context);
        if (!webgl) await context.addInitScript(withoutWebGL);
        await context.addInitScript(countDraws);
        const page = await openField(context, base);
        const shown = async id => page.locator(`.node[data-id="${id}"][aria-hidden="false"]`).count();
        const pressed = button => page.locator(button).evaluate(element => element === document.activeElement);
        const inside = async () => {
            for (const entry of await entries(page)) assert.ok(entry.inside, `${name}: ${entry.id} is outside the stage`);
        };
        const technologies = await page.locator('.node-technology').count();

        if (options.reducedMotion !== 'reduce') await page.locator('#motion-button').click();
        await idleDraws(page);
        const before = await entries(page);
        const { nodes } = await readState(context, base);
        const repositories = nodes.filter(node => node.kind === 'repository').length;
        const organizations = nodes.filter(node => node.kind === 'domain' && node.scope === 'organization').length;
        // The number of public repositories covers all organizations together, so several of them show none.
        const counted = organizations === 1 || nodes.some(node => node.kind === 'domain' && node.scope !== 'organization');
        assert.equal(await shown('repository:lint'), 0, 'the normal field has no further repositories');

        await changeDepth(page, '#farther-button', 1);
        assert.deepEqual([await shown('repository:lint'), await shown('repository:spec')], [1, 1]);
        assert.equal(await page.locator('.node-unnamed:not([hidden])').count() > 0, counted);
        assert.deepEqual(await crossedNames(page), []);
        await inside();
        await page.screenshot({ path: join(output, `scene-${name}-galaxies.png`) });

        await changeDepth(page, '#farther-button', 2);
        assert.equal(await page.locator('.node-technology[aria-hidden="false"]').count(), technologies);
        assert.deepEqual(await crossedNames(page), []);
        assert.ok(await pressed('#nearer-button'), 'the keyboard continues on the button that is left');
        await inside();
        await page.screenshot({ path: join(output, `scene-${name}-universe.png`) });

        await page.locator('button[data-form="systems"]').click();
        assert.equal(await page.locator('#depth').isVisible(), false);
        await idleDraws(page);
        assert.deepEqual([await shown('repository:lint'), await shown('repository:spec')], [1, 1]);
        await inside();

        await page.locator('button[data-form="capabilities"]').click();
        await idleDraws(page);
        assert.equal(await shown('repository:lint'), 0, 'Capabilities shows projects only');
        assert.deepEqual(await crossedNames(page), []);
        await inside();
        await page.screenshot({ path: join(output, `scene-${name}-nebulae.png`) });

        await page.locator('button[data-form="field"]').click();
        await idleDraws(page);
        assert.equal(await page.locator('#stage.wide').count(), 1, 'the field returns to the chosen depth');
        await changeDepth(page, '#nearer-button', 1);

        await page.locator('.node[data-id="repository:lint"]').press('Enter');
        assert.equal(await page.locator('#detail-title').textContent(), 'lint');
        assert.match(await page.locator('#detail-content').textContent(), /docker pull ghcr\.io\/sample\/lint:1\.4\.0/);
        assert.equal(await page.locator('#stage.far').count(), 0, 'details use the normal picture');
        await page.keyboard.press('Escape');
        await idleDraws(page);
        assert.equal(await page.locator('#stage.far').count(), 1);

        await changeDepth(page, '#nearer-button', 0);
        assert.ok(await pressed('#farther-button'));
        const after = new Map((await entries(page)).map(entry => [entry.id, entry]));
        for (const entry of before) {
            const other = after.get(entry.id);
            assert.ok(Math.hypot(other.x - entry.x, other.y - entry.y) < 3, `${name}: ${entry.id} moved`);
        }

        assert.equal(await page.locator('#more-cards .small-card').count(), repositories + 2);
        assert.deepEqual(errors, []);

        return { technologies, entries: before.length };
    } finally {
        await context.close();
    }
}

/** A phone has no Escape key. The controls must remain reachable without scrolling the document. */
async function checkMobileControls(page) {
    const controls = page.locator('#roles button:visible, .dock button:visible');
    const bounds = await controls.evaluateAll(buttons => buttons.map(button => {
        const { top, bottom, left, right } = button.getBoundingClientRect();

        return { label: button.ariaLabel || button.textContent, top, bottom, left, right };
    }));

    assert.ok(bounds.some(button => button.label === 'Immersive mode'));
    const { width, height } = page.viewportSize();

    for (const { label, top, bottom, left, right } of bounds) {
        assert.ok(top >= 0 && bottom <= height && left >= 0 && right <= width, label + ' outside viewport');
    }
}

/** Choose one owner and turn the field. Its hub stays in the middle of the width, also in immersive mode. */
async function checkCenter(page, state) {
    const owners = page.locator('#owners button');
    const single = !await page.locator('#owners').isVisible();
    const id = single ? state.nodes.find(node => node.kind === 'domain').domain :
        await owners.first().getAttribute('data-owner');
    const hub = `#nodes [data-id="${state.nodes.find(node => node.kind === 'domain' && node.domain === id).id}"] .orb`;
    const { width, height } = page.viewportSize();

    if (!single) await owners.first().click();

    for (const immersive of [false, true]) {
        if (immersive) await page.locator('#immersive-button').click();
        const start = await settledCenter(page, hub);
        assert.ok(Math.abs(start.x - width / 2) < 2, `the hub stands at ${start.x} of ${width}`);

        await page.mouse.move(width * .2, height * .45);
        await page.mouse.down();
        await page.mouse.move(width * .8, height * .45, { steps: 4 });
        await page.mouse.up();
        const end = await settledCenter(page, hub);
        assert.ok(Math.hypot(end.x - start.x, end.y - start.y) < 2, `the hub moves from ${start.x} to ${end.x}`);
    }

    await page.locator('#immersive-button').click();
    if (!single) await owners.first().click();
}

/** With reduced motion nothing moves by itself, and a change of formation has no transition. */
async function checkReducedMotion(browser, base) {
    const context = await browser.newContext({ viewport: { width: 390, height: 844 }, reducedMotion: 'reduce' });

    try {
        const errors = await watchContext(context);
        await context.addInitScript(countDraws);
        const page = await openField(context, base);

        assert.equal(await page.locator('#motion-button').isDisabled(), true);
        assert.equal(await page.locator('#burst-button').isVisible(), false);
        assert.equal(await page.evaluate(() => document.getAnimations()
            .filter(animation => animation.playState === 'running').length), 0);
        assert.equal(await idleDraws(page), 0);
        await page.locator('button[data-form="systems"]').click();
        assert.equal(await idleDraws(page), 0);

        const state = await readState(context, base);
        await page.locator('button[data-form="field"]').click();
        assert.equal(await idleDraws(page), 0);
        await checkHubs(page, state);
        await checkCenter(page, state);

        const technologies = state.nodes.filter(node => node.kind === 'technology');
        await page.locator('button[data-form="capabilities"]').click();
        assert.equal(await idleDraws(page), 0);
        await checkMobileControls(page);
        const shown = new Map((await entries(page)).map(node => [node.id, node]));
        assert.equal(await page.locator('[data-role="all"]').getAttribute('aria-pressed'), 'true');
        for (const { id } of technologies) assert.ok(shown.get(id)?.inside, `mobile All must include ${id}`);

        if (technologies.length) {
            await page.locator('.node-technology').first().press('Enter');
            assert.equal(await page.locator('#detail-panel').getAttribute('aria-hidden'), 'false');
            await page.keyboard.press('Escape');
        }

        await page.locator('#immersive-button').click();
        assert.equal((await page.locator('main').boundingBox()).height, page.viewportSize().height);
        const overlap = await page.locator('.node-technology[aria-hidden="false"] .tag b').evaluateAll(labels => {
            const boxes = labels.map(label => label.getBoundingClientRect()).sort((a, b) => a.top - b.top);

            return boxes.some((box, index) => index > 0 && boxes[index - 1].bottom > box.top);
        });

        assert.equal(overlap, false, 'immersive All must keep each technology readable');
        await checkMobileControls(page);
        await page.setViewportSize({ width: 320, height: 640 });
        await idleDraws(page);
        await checkMobileControls(page);
        const reachable = await page.locator('.field-scroll').evaluate(field => {
            field.scrollTop = field.scrollHeight;
            const bottom = field.getBoundingClientRect().bottom;
            const labels = field.querySelectorAll('.node-technology[aria-hidden="false"] .tag b');

            return [...labels].every(label => label.getBoundingClientRect().bottom <= bottom + 1);
        });

        assert.ok(reachable, 'the last technology must scroll clear of the controls');
        await checkMobileControls(page);
        await page.locator('#immersive-button').click();
        assert.equal(await page.locator('#immersive-button').getAttribute('aria-pressed'), 'false');
        assert.deepEqual(errors, []);

        return { idle: true };
    } finally {
        await context.close();
    }
}

/** Swipe the technologies on a phone. The next tap must count, and closed details return to the same place. */
async function checkTouchList(browser, base) {
    const context = await browser.newContext({
        viewport: { width: 320, height: 480 }, hasTouch: true, isMobile: true, reducedMotion: 'reduce',
    });

    try {
        const errors = await watchContext(context);
        const page = await openField(context, base);
        const session = await context.newCDPSession(page);
        const list = page.locator('.field-scroll');
        const immersive = pressed => page.waitForSelector(`#immersive-button[aria-pressed="${pressed}"]`);

        await page.locator('button[data-form="capabilities"]').tap();
        await page.waitForSelector('.stage[data-form="capabilities"]');
        // Profiles without technologies have no list to swipe.
        if (!await page.locator('.node-technology[aria-hidden="false"]').count()) return { place: null };

        // The field is taller than this screen, so the first tap may have moved the page.
        await page.evaluate(() => window.scrollTo({ top: 0, behavior: 'instant' }));
        // Chromium on Linux does not scroll for its own synthetic gesture, but it does for single touch events.
        const touch = (type, ...touchPoints) => session.send('Input.dispatchTouchEvent', { type, touchPoints });

        await touch('touchStart', { x: 160, y: 150 });
        for (let y = 140; y >= 50; y -= 10) await touch('touchMove', { x: 160, y });
        // A finger that rests before it lifts leaves no momentum. A moving list would take the next tap as a stop.
        await page.waitForTimeout(150);
        await touch('touchMove', { x: 160, y: 50 });
        await touch('touchEnd');
        await page.waitForFunction(() => document.querySelector('.field-scroll').scrollTop > 0);
        await page.locator('#immersive-button').tap();
        await immersive(true);
        await page.locator('#immersive-button').tap();
        await immersive(false);

        // At the end of the list, a field that regains its height too late would lose the place.
        const place = await list.evaluate(async field => {
            await new Promise(done => requestAnimationFrame(() => requestAnimationFrame(done)));
            field.scrollTop = field.scrollHeight;

            return field.scrollTop;
        });

        assert.ok(place > 0);
        await list.evaluate(field => {
            const { top, bottom } = field.getBoundingClientRect();
            const shown = [...field.querySelectorAll('.node[aria-hidden="false"]')].findLast(node => {
                const box = node.querySelector('.tag b')?.getBoundingClientRect();

                return box?.height && box.top > top && box.bottom < bottom;
            });

            shown.click();
        });
        await page.waitForSelector('.detail-panel.is-open');
        await page.locator('#detail-close').tap();
        await page.waitForSelector('.detail-panel:not(.is-open)', { state: 'attached' });
        await page.evaluate(() => new Promise(done => requestAnimationFrame(() => requestAnimationFrame(done))));
        assert.equal(await list.evaluate(field => field.scrollTop), place, 'closed details return to the same place');
        assert.deepEqual(errors, []);

        return { place };
    } finally {
        await context.close();
    }
}

/** One full supernova: the button reports it, nothing starts twice, and the field returns. */
async function checkSupernova(browser, base, output) {
    const context = await browser.newContext({ viewport: { width: 1000, height: 700 }, colorScheme: 'dark' });

    try {
        const errors = await watchContext(context);
        const page = await openField(context, base);
        const button = page.locator('#burst-button');
        await button.click();

        assert.equal(await button.isDisabled(), true);
        assert.ok(await button.evaluate(element => element.classList.contains('busy')));
        await page.waitForTimeout(3600);
        await page.screenshot({ path: join(output, 'scene-supernova.png') });
        await page.waitForFunction(() => !document.querySelector('#burst-button').disabled, null, { timeout: 60000 });
        assert.equal(await button.evaluate(element => element.classList.contains('busy')), false);
        assert.deepEqual(errors, []);

        return { completed: true };
    } finally {
        await context.close();
    }
}

/**
 * Verify the interactive field with both renderers, reduced motion and its supernova.
 * @param {{browser: import('playwright').Browser, base: string, output: string}} options Runtime and artifact location.
 * @returns {Promise<object>} Evidence for every rendering mode.
 */
export async function runSceneChecks({ browser, base, output }) {
    const [webgl, canvas, reduced, touch] = await Promise.all([
        checkWebGL(browser, base, output), checkFallback(browser, base, output),
        checkReducedMotion(browser, base), checkTouchList(browser, base),
    ]);
    // The flight between two depths has many frames, so only the cheap renderer shows it.
    const depth = await Promise.all([
        { name: 'depth', viewport: { width: 1440, height: 900 }, reducedMotion: 'reduce' },
        { name: 'depth-phone', viewport: { width: 390, height: 844 }, reducedMotion: 'reduce' },
        { name: 'depth-canvas', viewport: { width: 1200, height: 800 }, webgl: false },
    ].map(options => checkDepth(browser, base, output, options)));
    // A supernova needs hundreds of frames. Without a graphics card, other pages would leave it too few.
    const supernova = await checkSupernova(browser, base, output);

    return { webgl, canvas, reduced, depth, supernova, touch };
}
