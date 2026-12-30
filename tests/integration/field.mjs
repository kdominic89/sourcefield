import assert from 'node:assert/strict';
import { join } from 'node:path';
import { openArtwork, readState, watchContext } from './artwork.mjs';

/** Read actual SVG transforms and pulse opacity at deterministic animation times. */
async function checkMotion(page, state) {
    return page.evaluate(state => {
        const svg = document.querySelector('#artwork svg');
        const animations = svg.getAnimations({ subtree: true });
        const rings = [...svg.querySelectorAll(
            '[data-ring], [data-project-ring], .rotate[data-package-row], [data-package-row] .rotate',
        )];
        const originalTimes = animations.map(animation => animation.currentTime);

        /** Map the approved ring identity to clockwise (1) or counterclockwise (-1). */
        function expectedDirection(element) {
            if (element.dataset.ring) {
                return {
                    'personal-outer': 1,
                    'personal-inner': -1,
                    'organization-outer': -1,
                    'organization-inner': 1,
                }[element.dataset.ring];
            }

            if (element.dataset.projectRing) {
                return element.dataset.projectRing === 'middle' ? -1 : 1;
            }

            return Number(element.closest('[data-package-row]').dataset.packageRow) % 2 === 1 ? -1 : 1;
        }

        /** Include ancestor transforms, so nested rotation cancellation is observable. */
        function angle(element) {
            const matrix = element.getCTM();
            return Math.atan2(matrix.b, matrix.a);
        }

        try {
            for (const animation of animations) {
                animation.currentTime = 1000;
            }

            const angles = rings.map(angle);
            for (const animation of animations) {
                animation.currentTime = 2000;
            }

            const directions = rings.map((element, index) => {
                const difference = angle(element) - angles[index];
                const direction = Math.sign(Math.atan2(Math.sin(difference), Math.cos(difference)));

                if (direction !== expectedDirection(element)) {
                    throw new Error(`Wrong direction: ${JSON.stringify(element.dataset)}`);
                }

                return { marker: { ...element.dataset }, direction };
            });
            const signals = animations.filter(animation => animation.animationName === 'signal');

            const visible = state.nodes.filter(node => node.show_in_readme);
            const packages = visible.filter(node => node.kind === 'package');
            const full = node => Boolean(node.icon && state.icons?.[node.icon]?.layers);
            const domains = visible.filter(node => node.kind === 'domain' && !full(node));
            const projects = visible.filter(node => node.kind === 'project' && !full(node));
            const layout = state.presentation?.publication_layout ?? 'legacy';
            const publicationRows = [...svg.querySelectorAll('[data-package-row]')];
            const fallbackRows = publicationRows.filter(row => !row.querySelector('[data-icon]')).length;
            const legacyPackages = layout === 'legacy' ? packages.length : 0;
            const expectedRings = domains.length * 2 + projects.length * 2 +
                (layout === 'detailed' ? fallbackRows : legacyPackages);
            // Satellites belong to each classic hub, independently of the layout below it
            // and of the artwork used by the projects in its domain.
            const expectedSignals = domains.reduce((count, domain) => {
                const kind = domain.scope === 'organization' ? 'package' : 'project';

                return count + visible.filter(node => node.kind === kind && node.domain === domain.domain).length;
            }, 0);

            if (directions.length !== expectedRings || signals.length !== expectedSignals) {
                throw new Error(`Missing animation markers: ${directions.length} rings, ${signals.length} signals`);
            }

            const timing = signals.map(animation => {
                const effectTiming = animation.effect.getTiming();
                const declared = Number(animation.effect.target.dataset.signalDelay) * 1000;

                if (effectTiming.duration !== 3600 || Math.abs(effectTiming.delay - declared) > 0.001) {
                    throw new Error(`Lost signal timing: ${JSON.stringify({ timing: effectTiming, declared })}`);
                }

                // Negative stagger delays can exceed a cycle as packages accumulate.
                // Choose a later cycle so both probes have nonnegative timeline times.
                const cycle = Math.max(1, Math.ceil(-effectTiming.delay / 3600) + 1);
                const sampleStart = effectTiming.delay + cycle * 3600;
                animation.currentTime = sampleStart;
                const lo = Number(getComputedStyle(animation.effect.target).opacity);
                animation.currentTime = sampleStart + 1620;
                const hi = Number(getComputedStyle(animation.effect.target).opacity);

                if (hi - lo < 0.7) {
                    throw new Error(`No signal pulse: ${JSON.stringify({ lo, hi, delay: effectTiming.delay })}`);
                }

                return { delay: effectTiming.delay, duration: effectTiming.duration, lo, hi };
            });
            const scans = animations.filter(animation => animation.effect.target.classList.contains('scan'));
            const expectedScans = projects.filter(project => project.visual === 'trace' && !project.icon).length;
            const scanDurations = scans.map(animation => animation.effect.getTiming().duration);

            if (scans.length !== expectedScans || scanDurations.some(duration => duration !== 24000)) {
                throw new Error(`Wrong scan count or duration: expected ${expectedScans}, got ${scanDurations}`);
            }

            return {
                directions,
                timing,
                scanDuration: scanDurations[0] ?? null,
                scanDurations,
                inlineStyles: svg.querySelectorAll('[style]').length,
            };
        } finally {
            animations.forEach((animation, index) => { animation.currentTime = originalTimes[index]; });
        }
    }, state);
}

/** Measure rendered orbital headings against actual project and hub bounds, including their labels. */
async function checkHeadingClearance(page, state) {
    if (state.profile.variant !== 'personal' || !state.nodes.some(node => node.kind === 'domain' && node.icon)) {
        return { applicable: false };
    }

    const result = await page.evaluate(state => {
        const svg = document.querySelector('#artwork svg');
        const labels = state.nodes.filter(node => node.kind === 'domain').map(node =>
            node.scope === 'organization' ? node.label.toUpperCase() : 'PERSONAL PROJECTS');
        const headings = [...svg.querySelectorAll('text')].filter(element =>
            !element.closest('[data-node-id]') && labels.includes(element.textContent));
        const nodes = [...svg.querySelectorAll('[data-node-kind="project"], [data-node-kind="domain"]')]
            .map(element => element.getBoundingClientRect()).filter(box => box.width > 0 && box.height > 0);
        const boxes = headings.map(element => element.getBoundingClientRect())
            .filter(box => box.width > 0 && box.height > 0);
        const overlaps = boxes.flatMap((heading, index) => nodes.filter(node =>
            heading.left < node.right && heading.right > node.left &&
            heading.top < node.bottom && heading.bottom > node.top).map(() => index));

        return { authored: headings.length, rendered: boxes.length, measuredNodes: nodes.length,
            overlaps, boxes: boxes.map(box => ({ x: box.x, y: box.y, width: box.width, height: box.height })) };
    }, state);

    assert.ok(result.rendered > 0 && result.measuredNodes > 0);
    assert.deepEqual(result.overlaps, [], 'Orbital divider headings must remain clear of visible nodes');

    return result;
}

/** The last sorted port closes at the first port one turn later, even for a single project. */
export function measurePortGaps(angles, authored = 0) {
    const gaps = angles.map((angle, index) => (angles[index + 1] ?? angles[0] + 360) - angle);

    if (authored === 0 && gaps.some(gap => Math.abs(gap - 360 / angles.length) > 0.001)) {
        throw new Error('Uneven private connection spacing');
    }

    return gaps;
}

/** Check browser path geometry, radial tangency, evenly spaced ports, and package trunks. */
async function checkConnections(page, state) {
    const results = await page.evaluate(state => {
        const svg = document.querySelector('#artwork svg');

        /** Measure SVG coordinates without depending on the viewport scale. */
        function distance(left, right) {
            return Math.hypot(left.x - right.x, left.y - right.y);
        }

        /** Read the visible outer ring as the attachment boundary. */
        function node(id) {
            const element = svg.querySelector(`[data-node-id="${id}"]`);
            return {
                x: Number(element.dataset.x),
                y: Number(element.dataset.y),
                r: element.querySelector('[data-full-icon="true"]')
                    ? state.nodes.find(node => node.id === id).radius / (state.canvas.width / 1800)
                    : Math.max(...[...element.querySelectorAll('[data-node-decoration] circle')]
                        .map(circle => Number(circle.getAttribute('r')))),
            };
        }

        let maxEndpointError = 0;
        let minAlignment = 1;
        const seen = new Set();
        const personalAngles = [];
        let authoredPersonalPorts = 0;
        let authoredCurves = 0;

        for (const path of svg.querySelectorAll('[data-edge-id] path, [data-connection="domain-bridge"] path')) {
            const parent = path.parentElement;
            const id = parent.dataset.edgeId || `${parent.dataset.connection}:${parent.dataset.from}:${parent.dataset.to}`;

            if (seen.has(id)) {
                continue;
            }

            seen.add(id);
            const source = node(parent.dataset.from);
            const target = node(parent.dataset.to);
            const authored = state.presentation?.curves?.[parent.dataset.to];

            if (authored) {
                const numbers = path.getAttribute('d').match(/[-+]?(?:\d*\.)?\d+(?:[eE][-+]?\d+)?/g).map(Number);
                const actual = numbers.slice(2, -2);
                const expected = authored.flat();
                const commands = path.getAttribute('d').match(/[MCS]/g).join('');

                if (commands !== (authored.length === 2 ? 'MC' : 'MCS') || actual.length !== expected.length ||
                    actual.some((value, index) => Math.abs(value - expected[index]) > .00001)) {
                    throw new Error('Connection does not preserve authored Bezier controls');
                }

                authoredCurves++;
            }

            const length = path.getTotalLength();
            const start = path.getPointAtLength(0);
            const end = path.getPointAtLength(length);

            if (state.nodes.some(node => node.id === parent.dataset.from && node.kind === 'domain' && node.scope !== 'organization')) {
                personalAngles.push(Math.atan2(start.y - source.y, start.x - source.x) * 180 / Math.PI);
                if (authored) authoredPersonalPorts++;
            }

            maxEndpointError = Math.max(
                maxEndpointError,
                Math.abs(distance(start, source) - source.r),
                Math.abs(distance(end, target) - target.r),
            );

            for (const [tip, near, center] of [
                [start, path.getPointAtLength(0.1), source],
                [end, path.getPointAtLength(length - 0.1), target],
            ]) {
                const tx = near.x - tip.x;
                const ty = near.y - tip.y;
                const rx = tip.x - center.x;
                const ry = tip.y - center.y;
                minAlignment = Math.min(minAlignment, (tx * rx + ty * ry) / (Math.hypot(tx, ty) * Math.hypot(rx, ry)));
            }

            for (let index = 0; index <= 500; index++) {
                const point = path.getPointAtLength(length * index / 500);

                if (distance(point, source) < source.r - 0.005 || distance(point, target) < target.r - 0.005) {
                    throw new Error(`Curve inside circle: ${id}`);
                }
            }
        }

        personalAngles.sort((left, right) => left - right);

        const columns = [];
        const publicationLayout = state.presentation?.publication_layout ?? 'legacy';

        const groups = state.nodes.filter(node => node.kind === 'publication' && node.show_in_readme)
            .sort((left, right) => left.x - right.x);
        const scale = state.canvas.width / 1800;

        for (const group of groups) {
            if (publicationLayout === 'compact') {
                columns.push(null);
                continue;
            }

            if (publicationLayout === 'detailed') {
                const family = svg.querySelector(`[data-node-id="${CSS.escape(group.id)}"]`);
                const rows = [...family.querySelectorAll('[data-package-row]')];
                const memberIds = state.edges.filter(edge => edge.from === group.id &&
                    edge.kind === 'publishes' && edge.show_in_readme).map(edge => edge.to);
                const publishedCount = state.nodes.filter(node => node.kind === 'package' &&
                    node.show_in_readme && memberIds.includes(node.id)).length;
                const plannedCount = group.family_info?.planned?.length ?? 0;

                if (rows.length !== publishedCount + plannedCount) throw new Error('Missing detailed package row');

                const centers = rows.map(row => row.querySelector('g[transform]').transform.baseVal.getItem(0).matrix);
                const paths = [...family.querySelectorAll('.package-connector')];

                if (paths.length !== Math.max(0, rows.length - 1)) {
                    throw new Error('Missing detailed package connector');
                }

                for (let index = 0; index < paths.length; index++) {
                    const path = paths[index];
                    const start = path.getPointAtLength(0);
                    const end = path.getPointAtLength(path.getTotalLength());
                    const first = centers[index];
                    const second = centers[index + 1];

                    if (Math.abs(start.x - first.e) > .005 || Math.abs(end.x - second.e) > .005 ||
                        Math.abs(start.y - first.f - 30) > .005 || Math.abs(second.f - end.y - 30) > .005) {
                        throw new Error('Detailed package connector does not meet its two icon boundaries');
                    }
                }

                columns.push(centers[0]?.e ?? null);
                continue;
            }

            const childIds = state.edges.filter(edge => edge.from === group.id && edge.kind === 'publishes')
                .map(edge => edge.to);
            const children = state.nodes.filter(node => node.kind === 'package' && node.show_in_readme && childIds.includes(node.id))
                .sort((left, right) => left.y - right.y);
            const count = children.length;
            if (count === 0) {
                columns.push(null);
                continue;
            }

            const x = children[0].x / scale;
            const glyphs = children.map(child => svg.querySelector(
                `[data-node-id="${CSS.escape(child.id)}"] g[transform]`,
            ));
            const candidates = [...svg.querySelectorAll('.package-connector')];
            // Distinct package rows can reuse the same column; identify each actual endpoint.
            const paths = glyphs.map(glyph => candidates.find(path => {
                const values = path.getAttribute('d').match(/-?\d+(?:\.\d+)?/g).map(Number);
                const cy = glyph.transform.baseVal.getItem(0).matrix.f;
                const radius = Number(glyph.querySelector('circle').getAttribute('r'));

                return values[0] === x && values[2] === cy - radius;
            }));

            if (glyphs.length !== count || paths.length !== count || paths.some(path => !path)) {
                throw new Error(`Missing package column: ${x}`);
            }

            for (let index = 0; index < count; index++) {
                const values = paths[index].getAttribute('d').match(/-?\d+(?:\.\d+)?/g).map(Number);
                const cy = glyphs[index].transform.baseVal.getItem(0).matrix.f;
                const radius = Number(glyphs[index].querySelector('circle').getAttribute('r'));

                if (values[0] !== x || values[2] !== cy - radius) {
                    throw new Error(`Wrong package segment end: ${x}/${index}`);
                }

                if (index > 0 && values[1] !== glyphs[index - 1].transform.baseVal.getItem(0).matrix.f + radius) {
                    throw new Error(`Wrong package segment start: ${x}/${index}`);
                }
            }

            columns.push(x);
        }

        return {
            curveCount: seen.size,
            authoredCurves,
            personalPortAngles: personalAngles,
            authoredPersonalPorts,
            maxEndpointError,
            minRadialAlignment: minAlignment,
            packageColumnCenters: columns,
            allCurvesOutsideCircles: true,
        };
    }, state);

    results.personalPortGaps = measurePortGaps(results.personalPortAngles, results.authoredPersonalPorts);
    const visibleProjects = state.nodes.filter(node => node.kind === 'project' && node.show_in_readme);
    const connections = state.edges.filter(edge => edge.kind === 'contains' && edge.show_in_readme
        && visibleProjects.some(node => node.id === edge.to));

    assert.equal(results.curveCount, connections.length + Math.max(0, state.nodes.filter(node => node.kind === 'domain' && node.show_in_readme).length - 1));
    assert.equal(results.packageColumnCenters.length, state.nodes.filter(node => node.kind === 'publication' && node.show_in_readme).length);
    assert.ok(results.maxEndpointError <= 0.005, JSON.stringify(results));
    assert.ok(results.minRadialAlignment >= 0.999, JSON.stringify(results));
    return results;
}

/**
 * Verify the geometry and motion of the generated README artwork in both themes.
 * @param {{browser: import('playwright').Browser, base: string, output: string}} options Runtime and artifact location.
 * @returns {Promise<object>} Motion, geometry, and browser error evidence.
 */
export async function runFieldChecks({ browser, base, output }) {
    const context = await browser.newContext({ viewport: { width: 1500, height: 1100 } });

    try {
        const errors = await watchContext(context);
        const state = await readState(context, base);
        const result = {};

        for (const flavor of ['dark', 'light']) {
            const page = await openArtwork(context, base, flavor);
            result[flavor] = await checkMotion(page, state);
            result.connections = await checkConnections(page, state);
            result.headingClearance = await checkHeadingClearance(page, state);
            await page.screenshot({ path: join(output, `artwork-${flavor}.png`), fullPage: true });
            await page.emulateMedia({ reducedMotion: 'reduce' });

            assert.equal(await page.evaluate(() => document.getAnimations()
                .filter(animation => animation.playState === 'running').length), 0);
            await page.close();
        }

        assert.deepEqual(errors, []);

        return { ...result, reducedMotion: true, errors };
    } finally {
        await context.close();
    }
}
