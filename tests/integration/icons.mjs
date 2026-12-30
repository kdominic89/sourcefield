import assert from 'node:assert/strict';
import { join } from 'node:path';
import { openArtwork, readState, watchContext } from './artwork.mjs';

/** Compare numeric SVG attributes without depending on floating-point text formatting. */
function near(actual, expected, message) {
    assert.ok(Math.abs(Number(actual) - expected) < 0.002, `${message}: ${actual} != ${expected}`);
}

/** Decode renderer-owned absolute path commands for coordinate-level artwork assertions. */
function pathTokens(path) {
    return path.match(/[MLHVQCAZ]|[-+]?(?:\d*\.?\d+)(?:[eE][-+]?\d+)?/g)
        .map(token => /^[MLHVQCAZ]$/.test(token) ? token : Number(token));
}

/** Compare each command and coordinate, retaining the distinction between arcs and lines. */
function assertPath(actual, expected) {
    const tokens = pathTokens(actual);
    assert.equal(tokens.length, expected.length);

    tokens.forEach((token, index) => {
        if (typeof expected[index] === 'number') {
            near(token, expected[index], `path coordinate ${index}`);
        } else {
            assert.equal(token, expected[index]);
        }
    });
}

/** Verify accepted geometry independently of the implementation's typed catalog. */
function assertApprovedArtwork(icons, theme) {
    const colors = theme === 'dark'
        ? { mint: '#4de7c2', blue: '#7acfff', purple: '#a898ff', recess: '#090f1c', surface: '#0d1425' }
        : { mint: '#006c59', blue: '#17628e', purple: '#6243b5', recess: '#e2e8f3', surface: '#ffffff' };

    for (const icon of icons) {
        const elements = icon.elements;

        if (icon.key === 'builtin:sourcefield') {
            const points = [[-2, 2, 4.1, 'mint'], [-18, -12, 3, 'blue'], [13, -18, 3.2, 'purple'],
                [20, 8, 3, 'blue'], [-12, 20, 2.8, 'mint']];
            const links = [[0, 1], [0, 2], [0, 3], [0, 4], [1, 2], [2, 3]];
            assert.equal(elements.length, 14);

            links.forEach(([from, to], index) => {
                const a = points[from];
                const b = points[to];
                const dx = b[0] - a[0];
                const dy = b[1] - a[1];
                const distance = Math.hypot(dx, dy);
                const rounded = value => Math.round(value * 1000) / 1000;
                assertPath(elements[index].attributes.d, ['M', rounded(a[0] + dx / distance * a[2]),
                    rounded(a[1] + dy / distance * a[2]), 'L', rounded(b[0] - dx / distance * b[2]),
                    rounded(b[1] - dy / distance * b[2])]);
                near(elements[index].attributes['stroke-width'], 1.25, 'network link width');
            });

            const circles = elements.slice(6);
            let cursor = 0;

            points.forEach(([x, y, radius, paint], index) => {
                const circle = circles[cursor++];
                assert.equal(circle.tag, 'circle');
                near(circle.attributes.cx, x, 'network node x');
                near(circle.attributes.cy, y, 'network node y');
                near(circle.attributes.r, radius, 'network node radius');
                assert.equal(circle.attributes.fill, colors.surface);
                assert.equal(circle.attributes.stroke, colors[paint]);

                if ([0, 2, 4].includes(index)) {
                    const dot = circles[cursor++];
                    near(dot.attributes.cx, x, 'network signal x');
                    near(dot.attributes.cy, y, 'network signal y');
                    near(dot.attributes.r, radius * 0.45, 'network signal radius');
                    assert.equal(dot.attributes.fill, colors[paint]);
                }
            });
        } else if (icon.key === 'builtin:database-safe') {
            assert.equal(elements.length, 13);
            const body = elements[0].attributes;
            near(body.x, -23, 'safe body x');
            near(body.y, -21, 'safe body y');
            near(body.width, 31, 'safe body width');
            near(body.height, 42, 'safe body height');
            near(body.rx, 3, 'safe body corner');
            assert.equal(body.fill, colors.recess);
            assertPath(elements[1].attributes.d,
                ['M', -17.7, -10, 'V', 8.9, 'A', 10.2, 4.2, 0, 0, 0, 2.7, 8.9, 'V', -10]);
            const lid = elements[2].attributes;
            assert.equal(elements[2].tag, 'ellipse');
            near(lid.cx, -7.5, 'cylinder lid x');
            near(lid.cy, -10, 'cylinder lid y');
            near(lid.rx, 10.2, 'cylinder lid width');
            near(lid.ry, 4.2, 'cylinder lid depth');

            [-3.95, 2.35, 8.65].forEach((y, index) => {
                const dot = elements[5 + index * 2].attributes;
                near(dot.cx, -14.9, 'cylinder dot x');
                near(dot.cy, y, 'cylinder dot y');
                near(dot.r, 0.53, 'cylinder dot radius');
            });

            assertPath(elements[11].attributes.d, ['M', 8, -18, 'L', 23, -22, 'V', 22, 'L', 8, 18, 'Z']);
            assertPath(elements[12].attributes.d, ['M', 18, -3, 'V', 4]);
            assert.equal(elements[11].attributes.fill, colors.surface);
        }
    }
}

/** Read the drawn geometry of every icon, with inherited stroke widths resolved. */
function readIconMarkup(selector) {
    const geometry = (element, inheritedWidth) => {
        const width = element.getAttribute('stroke-width') ?? inheritedWidth;
        const attributes = Object.fromEntries([...element.attributes]
            .filter(attribute => !['class', 'data-icon-seconds', 'data-icon-delay'].includes(attribute.name))
            .map(attribute => [attribute.name, attribute.value]));

        // Weight animation inherits its baseline from a group; static output writes the same
        // width directly on primitives. Compare resolved geometry, not equivalent attribute placement.
        if (element.localName === 'g') delete attributes['stroke-width'];
        else if (width != null) attributes['stroke-width'] = width;

        return { tag: element.localName, attributes,
            children: [...element.children].map(child => geometry(child, width)) };
    };
    const svg = document.querySelector(selector);
    const icons = [...svg.querySelectorAll('[data-icon]')].map(icon => {
        const clip = icon.parentElement.getAttribute('clip-path');
        const id = /^url\(#([\w-]+)\)$/.exec(clip)?.[1];
        const circle = id ? svg.querySelector(`#${CSS.escape(id)} circle`) : null;
        const transform = /^scale\(([^)]+)\)$/.exec(icon.getAttribute('transform'));

        return {
            key: icon.dataset.icon,
            full: icon.dataset.fullIcon === 'true',
            module: icon.closest('[data-module]')?.dataset.module ?? null,
            node: icon.closest('[data-node-id]').dataset.nodeId,
            scale: transform ? Number(transform[1]) : null,
            clip: id,
            clipRadius: circle ? Number(circle.getAttribute('r')) : null,
            elements: [...icon.children].map(element => geometry(element)),
        };
    });

    return {
        icons,
        signals: svg.querySelectorAll('.icon-signal').length,
        forbidden: svg.querySelectorAll('use, script, image, foreignObject, animate, set').length,
    };
}

/** Probe exact phase endpoints through the browser's real CSS Animation objects. */
async function signalTiming(page) {
    return page.evaluate(() => {
        const svg = document.querySelector('#artwork svg');
        const animations = svg.getAnimations({ subtree: true })
            .filter(animation => animation.animationName === 'icon-signal');

        return {
            markers: svg.querySelectorAll('.icon-signal').length,
            signals: animations.map(animation => {
                const original = animation.currentTime;
                const timing = animation.effect.getTiming();
                const target = animation.effect.target;
                const phase = [0, 1, 2].find(value => target.classList.contains(`icon-signal-phase-${value}`));
                const start = timing.delay + 10800;
                const opacities = [];

                try {
                    for (const offset of [0, 2430, 5400]) {
                        animation.currentTime = start + offset;
                        opacities.push(Number(getComputedStyle(target).opacity));
                    }
                } finally {
                    animation.currentTime = original;
                }

                return { phase, duration: timing.duration, delay: timing.delay,
                    opacities, playState: animation.playState };
            }),
        };
    });
}

/** Require every rendered signal to retain its fixed cycle, stagger, and full opacity range. */
function assertTiming(result, expectedCount, playState = 'running') {
    assert.equal(result.markers, expectedCount);
    assert.equal(result.signals.length, expectedCount);

    for (const signal of result.signals) {
        assert.ok([0, 1, 2].includes(signal.phase));
        assert.equal(signal.duration, 5400);
        assert.equal(signal.delay, signal.phase === 0 ? 0 : -1800 * signal.phase);
        assert.equal(signal.playState, playState);
        signal.opacities.forEach((opacity, index) => near(opacity, index === 1 ? 1 : 0.35, 'signal opacity'));
    }
}

// Built-ins are resolved by the renderer and never serialized into the consumer catalog.
const builtins = new Map([
    ['builtin:sourcefield', { radius: 31, signals: 3, elements: 14 }],
    ['builtin:database-safe', { radius: 35, signals: 0, elements: 13 }],
]);

/** Validate the definition used by a graph node or any repeated publication instance. */
function iconDefinition(state, key) {
    const definition = builtins.get(key) ?? state.icons?.[key];

    assert.ok(definition, 'icon must resolve to a built-in or a typed catalog definition');

    return definition;
}

/** Each instance contributes its own signal animations, including repeated family badges. */
function expectedSignalCount(state, key) {
    if (builtins.has(key)) return builtins.get(key).signals;

    const definition = iconDefinition(state, key);
    const elements = [...(definition.elements ?? []), ...(definition.layers ?? []).flatMap(layer => layer.elements)];

    return elements.filter(element => element.motion?.kind === 'signal').length;
}

/** Require catalog selectors, unique local clips, exact fitting, and approved artwork in each theme. */
function assertIcons(snapshot, state, theme) {
    const expected = state.nodes.filter(node =>
        ['project', 'domain'].includes(node.kind) && node.show_in_readme && node.icon);
    const graphIcons = snapshot.icons.filter(icon => icon.module !== 'publications');
    const publicationIcons = snapshot.icons.filter(icon => icon.module === 'publications');
    assert.equal(graphIcons.length, expected.length);
    assert.equal(new Set(snapshot.icons.map(icon => icon.clip)).size, snapshot.icons.length);

    for (const icon of publicationIcons) {
        const definition = iconDefinition(state, icon.key);

        assert.equal(icon.full, Boolean(definition.layers?.length));
        assert.ok(icon.scale > 0 && Number.isFinite(icon.scale));
        assert.match(icon.clip, /^icon-clip-[a-f\d]+$/i);

        const fit = icon.clipRadius / definition.radius;

        near(icon.scale, icon.full ? fit / 2 : Math.min(1, fit), 'publication icon fit');
    }

    assert.equal(snapshot.forbidden, 0);

    for (const node of expected) {
        const icon = graphIcons.find(candidate => candidate.node === node.id);
        assert.ok(icon, `missing icon for ${node.id}`);
        assert.equal(icon.key, node.icon);
        assert.match(icon.clip, /^icon-clip-[a-f\d]+$/i);
        const authoredRadius = iconDefinition(state, node.icon).radius;
        const radius = node.radius / (state.canvas.width / 1800);
        const innerRadius = Math.max(1, radius - 16);
        near(icon.clipRadius, icon.full ? radius * 2 : innerRadius, 'bounded circular icon clip');
        near(icon.scale, icon.full ? radius / authoredRadius : Math.min(1, innerRadius / authoredRadius),
            'full or inset icon fit');

        if (node.icon === 'browser-probe' || node.icon.endsWith('/browser-probe')) {
            assert.ok(icon.scale < 1, 'custom fixture must exercise downscaling');
            assert.deepEqual(icon.elements.map(element => element.tag), ['rect', 'circle', 'ellipse', 'path']);
            const rect = icon.elements[0].attributes;
            near(rect.x, -48, 'custom rectangle x');
            near(rect.width, 96, 'custom rectangle width');
            assert.ok(Math.hypot(48, 48) * icon.scale > icon.clipRadius, 'custom corners must exercise clipping');
            assert.equal(rect.fill, theme === 'dark' ? '#090f1c' : '#e2e8f3');
            assertPath(icon.elements[3].attributes.d, ['M', -20, 0, 'L', 20, 0]);
        }
    }

    assertApprovedArtwork(snapshot.icons, theme);
}

/** Exercise one animated artwork file: geometry, timing, pause, and the reduced-motion preference. */
async function checkArtwork(context, base, flavor, state) {
    const page = await openArtwork(context, base, flavor);
    const snapshot = await page.evaluate(readIconMarkup, '#artwork svg');
    const expected = snapshot.icons.reduce((count, icon) => count + expectedSignalCount(state, icon.key), 0);

    assertIcons(snapshot, state, flavor);
    assertTiming(await signalTiming(page), expected);
    const fullLayers = await inspectFullIconLayers(page);
    await page.emulateMedia({ reducedMotion: 'reduce' });
    assert.equal((await signalTiming(page)).signals.length, 0);
    await inspectFullIconLayers(page, 'reduced');
    await page.close();

    return { snapshot, fullLayers, signals: expected };
}

/** Show each file at README width, where its artwork must keep its size and motion. */
async function checkReadme(context, base, flavor, output) {
    const page = await openArtwork(context, base, flavor);
    await page.setViewportSize({ width: 900, height: 900 });
    const result = await page.evaluate(() => {
        const svg = document.querySelector('#artwork svg');
        const viewBox = svg.viewBox.baseVal;
        svg.setAttribute('width', '900');
        svg.setAttribute('height', String(900 * viewBox.height / viewBox.width));
        const animations = svg.getAnimations({ subtree: true });
        animations.forEach(animation => animation.pause());

        return { width: svg.getBoundingClientRect().width,
            signals: animations.filter(animation => animation.animationName === 'icon-signal').length };
    });
    const filename = `icons-readme-${flavor}.png`;
    await page.locator('#artwork svg').screenshot({ path: join(output, filename) });
    await page.close();

    return { flavor, filename, ...result };
}

/** Read the artwork that the page itself draws for the entries of its field. */
function readSceneIcons() {
    return [...document.querySelectorAll('.node-domain, .node-project')].map(node => {
        const svg = node.querySelector('.orb svg');
        const moving = svg.getAnimations({ subtree: true });

        return {
            id: node.dataset.id,
            tags: [...svg.children].filter(child => child.localName !== 'defs').map(child => child.localName),
            fills: [...svg.querySelectorAll('[fill]')].map(child => getComputedStyle(child).fill),
            marked: svg.querySelectorAll('.motion').length,
            references: [...svg.querySelectorAll('[fill^="url("]')]
                .filter(child => !svg.querySelector(child.getAttribute('fill').slice(4, -1))).length,
            motion: moving.map(animation => ({
                state: animation.playState, seconds: animation.effect.getTiming().duration / 1000,
                delay: animation.effect.getTiming().delay / 1000,
            })),
        };
    });
}

/** The page draws the same definitions with its own code, so it needs the same guarantees. */
async function checkScene(context, base, state) {
    const page = await context.newPage();
    await page.goto(base);
    await page.waitForSelector('.dock:not([inert])');
    const dark = await page.evaluate(readSceneIcons);
    const byId = new Map(dark.map(icon => [icon.id, icon]));
    const nodes = state.nodes.filter(node => ['project', 'domain'].includes(node.kind) && node.icon);

    for (const node of nodes) {
        const definition = iconDefinition(state, node.icon);
        const icon = byId.get(node.id);
        const layers = definition.layers ?? [];
        const timed = layers.filter(layer => layer.motion).map(layer => layer.motion);
        assert.ok(icon, `missing field artwork for ${node.id}`);
        assert.equal(icon.references, 0, `${node.id} refers to a missing gradient`);
        // Insets have two rings around their elements; layered artwork draws its own frame.
        const drawn = definition.elements?.length ?? definition.elements;
        assert.equal(icon.tags.length, layers.length || drawn + 2, node.id);
        assert.equal(icon.marked, timed.length + expectedSignalCount(state, node.icon), node.id);
        assert.ok(icon.motion.every(motion => motion.state === 'running'));
        for (const { seconds, delay = 0 } of timed) {
            assert.ok(icon.motion.some(motion => Math.abs(motion.seconds - seconds) < .001 &&
                Math.abs(motion.delay - delay) < .001), `${node.id} lost its timing`);
        }
    }

    await page.locator('#motion-button').click();
    const paused = await page.evaluate(readSceneIcons);
    assert.ok(paused.every(icon => icon.motion.every(motion => motion.state === 'paused')));
    await page.emulateMedia({ colorScheme: 'light' });
    await page.waitForFunction(() => matchMedia('(prefers-color-scheme: light)').matches);
    const light = await page.evaluate(readSceneIcons);
    const themed = nodes.filter(node => node.icon.startsWith('builtin:'));
    for (const node of themed) {
        assert.notDeepEqual(light.find(icon => icon.id === node.id).fills, byId.get(node.id).fills);
    }

    await page.emulateMedia({ reducedMotion: 'reduce' });
    await page.waitForFunction(() => document.querySelector('#motion-button').disabled);
    assert.ok((await page.evaluate(readSceneIcons)).every(icon => icon.motion.length === 0));
    await page.close();

    return { icons: nodes.length, themed: themed.length, motion: dark.reduce((sum, icon) => sum + icon.marked, 0) };
}

/**
 * Exercise icon artwork in the generated files, at README size, and in the interactive field.
 * @param {{browser: object, base: string, output: string, requireIcons?: boolean}} options Existing browser and site.
 * @returns {Promise<object>} Geometry, theme, motion, and image evidence.
 */
export async function runIconChecks({ browser, base, output, requireIcons = false }) {
    const context = await browser.newContext({ viewport: { width: 1500, height: 1100 }, colorScheme: 'dark' });

    try {
        const errors = await watchContext(context);
        const state = await readState(context, base);
        const selected = state.nodes.filter(node =>
            ['project', 'domain'].includes(node.kind) && node.show_in_readme && node.icon);

        if (requireIcons) {
            for (const key of ['builtin:sourcefield', 'builtin:database-safe', 'browser-probe']) {
                assert.ok(selected.some(node => node.icon === key || node.icon.endsWith(`/${key}`)),
                    `required browser icon fixture is missing ${key}`);
            }
        }

        const scene = await checkScene(context, base, state);
        if (selected.length === 0) return { legacy: true, requiredFixture: false, scene };

        const [dark, light, ...images] = await Promise.all([
            ...['dark', 'light'].map(flavor => checkArtwork(context, base, flavor, state)),
            ...['dark', 'light', 'static'].map(flavor => checkReadme(context, base, flavor, output)),
        ]);
        const page = await openArtwork(context, base, 'static');
        const still = await page.evaluate(readIconMarkup, '#artwork svg');

        assert.deepEqual(still.icons, dark.snapshot.icons);
        assert.equal(still.signals, 0);
        assert.deepEqual(images.map(image => image.signals), [dark.signals, light.signals, 0]);
        assert.ok(images.every(image => image.width === 900));
        assert.deepEqual(errors, []);

        return { requiredFixture: requireIcons, icons: dark.snapshot.icons, fullLayers: dark.fullLayers, scene,
            images, staticGeometryPreserved: true, errors };
    } finally {
        await context.close();
    }
}

/** Verify all emitted full-layer timing and absence of legacy ornament wrappers in the real browser. */
async function inspectFullIconLayers(page, playState = 'running') {
    const result = await page.evaluate(() => {
        const svg = document.querySelector('#artwork svg');
        const icons = [...svg.querySelectorAll('[data-full-icon="true"]')];
        const animations = svg.getAnimations({ subtree: true })
            .filter(animation => animation.effect.target.closest('[data-full-icon="true"]'));

        return {
            count: icons.length,
            legacyOrnaments: icons.map(icon => icon.closest('[data-node-id]')
                .querySelectorAll('.rotate, .pulse, .scan').length),
            animations: animations.map(animation => ({
                name: animation.animationName,
                duration: animation.effect.getTiming().duration,
                delay: animation.effect.getTiming().delay,
                expectedDuration: animation.animationName === 'icon-signal' ? 5400 :
                    Number(animation.effect.target.dataset.iconSeconds) * 1000,
                expectedDelay: animation.animationName === 'icon-signal' ?
                    (animation.effect.target.classList.contains('icon-signal-phase-2') ? -3600 :
                        animation.effect.target.classList.contains('icon-signal-phase-1') ? -1800 : 0) :
                    Number(animation.effect.target.dataset.iconDelay) * 1000,
                playState: animation.playState,
            })),
        };
    });

    assert.ok(result.legacyOrnaments.every(count => count === 0));

    if (playState === 'reduced') assert.equal(result.animations.length, 0);

    for (const animation of result.animations) {
        assert.ok([
            'icon-orbit', 'icon-signal-wave', 'icon-pulse', 'icon-spark', 'icon-weight', 'icon-drift', 'icon-signal',
        ].includes(animation.name));
        assert.equal(animation.duration, animation.expectedDuration);
        assert.equal(animation.delay, animation.expectedDelay);
        assert.equal(animation.playState, playState);
    }

    return result;
}
