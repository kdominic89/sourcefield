import assert from 'node:assert/strict';
import { openArtwork, readState, watchContext } from './artwork.mjs';
import { checkDistributionSections } from './sections.mjs';

/** Exercise canonical publication layouts and their native keyboard links without navigating away. */
export async function runPublicationChecks({ browser, base }) {
    const context = await browser.newContext({ viewport: { width: 1500, height: 1100 }, reducedMotion: 'reduce' });

    try {
        const errors = await watchContext(context);
        const state = await readState(context, base);
        const page = await openArtwork(context, base, 'dark');
        const panel = page.locator('#artwork [data-module="publications"]');
        await checkPackageLinks(page, state);
        await checkFamilySelection(context, base, state);
        const distributions = await checkDistributionSections(browser, context, base, state.sections);
        assert.deepEqual(errors, []);

        if (await panel.count() === 0) return { present: Boolean(state.sections?.length), distributions };

        const layout = await panel.getAttribute('data-layout');
        const expected = state.presentation?.publication_layout ?? 'compact';

        // Older generated SVGs predate the layout marker and retain their original presentation.
        if (layout != null) assert.equal(layout, expected);

        const families = await panel.locator('[data-node-kind="publication"]').count();
        const packages = await panel.locator('[data-node-kind="package"]').evaluateAll(elements =>
            elements.map(element => element.dataset.nodeId));
        const planned = await panel.locator('[data-planned="true"]').evaluateAll(elements =>
            elements.map(element => ({ id: element.dataset.nodeId, links: element.querySelectorAll('a').length })));

        if (layout === 'compact') assert.equal(packages.length, 0);

        if (layout === 'detailed') {
            const published = state.nodes.filter(node => node.kind === 'package' && node.show_in_readme);
            const plannedCount = state.nodes.filter(node => node.kind === 'publication' && node.show_in_readme)
                .reduce((count, node) => count + (node.family_info?.planned?.length ?? 0), 0);
            assert.deepEqual([...packages].sort(), published.map(node => node.id).sort());
            assert.equal(planned.length, plannedCount);
        }

        for (const id of packages) {
            assert.ok(state.nodes.some(node => node.kind === 'package' && node.id === id));
        }

        for (const item of planned) {
            assert.equal(item.id, undefined);
            assert.equal(item.links, 0);
        }

        const links = panel.locator('a[href]');
        const count = await links.count();

        for (let index = 0; index < count; index++) {
            const link = links.nth(index);
            const url = new URL(await link.getAttribute('href'));
            assert.equal(url.protocol, 'https:');
            assert.equal(url.username, '');
            assert.equal(url.password, '');
            await link.focus();
            assert.equal(await link.evaluate(element => document.activeElement === element), true);
        }

        const text = await panel.evaluate(measurePublicationText);
        const bounds = await panel.evaluate(measureReleaseBounds);
        const releaseLines = ['compact', 'detailed'].includes(layout) ? await checkReleaseLines(panel, state) : {};

        return { present: true, layout: layout ?? 'legacy', families, packages: packages.length,
            planned: planned.length, keyboardLinks: count, releaseLines, distributions, ...text, ...bounds };
    } finally {
        await context.close();
    }
}

/** Every published member and nothing else is a link of the artwork. */
async function checkPackageLinks(page, state) {
    const expected = expectedPackageLinks(state);
    const members = (state.sections ?? []).flatMap(section => section.rows.map(row => row.url)).filter(Boolean);
    const origins = [...new Set(expected.map(url => new URL(url).origin))];
    const links = await page.locator('#artwork a[href]').evaluateAll((links, origins) => links.filter(link =>
        link.closest('[data-module="distribution"]') || origins.includes(new URL(link.getAttribute('href')).origin))
        .map(link => link.getAttribute('href')), origins);

    assert.deepEqual([...links].sort(), [...expected, ...members].sort());
}

/** Check actual font metrics in SVG coordinates and neighboring targets in viewport coordinates. */
export async function measurePublicationText(panel) {
    await panel.ownerDocument.fonts.ready;

    const summaries = panel.querySelectorAll('text[data-summary-width]');
    let badgePairs = 0;

    for (const line of summaries) {
        const bounds = line.getBBox();
        const width = Number(line.dataset.summaryWidth);

        // SVG textLength and getBBox can differ by a subpixel after glyph positioning.
        if (!(bounds.width > 0 && bounds.width <= width + 0.5)) {
            throw new Error(`Publication summary width ${bounds.width} exceeds its ${width} unit column`);
        }
    }

    for (const family of panel.querySelectorAll('[data-node-kind="publication"]')) {
        let previous;

        for (const label of family.querySelectorAll('text[data-badge-end]')) {
            const box = label.getBBox();
            const end = Number(label.dataset.badgeEnd);

            if (!(box.width > 0 && box.x + box.width <= end + 0.5)) {
                throw new Error(`Badge exceeds the column in ${family.dataset.nodeId}`);
            }

            const current = label.getBoundingClientRect();

            if (previous && previous.y === label.getAttribute('y')) {
                // Only an adjacent artwork group belongs to this label. A text-only badge
                // can follow a link containing the preceding badge's icon.
                const group = label.previousElementSibling;
                const target = group?.matches('g[aria-hidden="true"]')
                    ? group.querySelector(':scope > circle[pointer-events="all"]') ?? group.querySelector('[data-icon]')
                    : null;

                // Layered icons have a dedicated hit circle. Inset icons use their painted bounds.
                const left = target ? Math.min(current.left, target.getBoundingClientRect().left) : current.left;

                if (previous.right >= left) {
                    throw new Error(`Badge overlaps the next target in ${family.dataset.nodeId}`);
                }

                badgePairs++;
            }

            previous = { y: label.getAttribute('y'), right: current.right };
        }
    }

    return { summaries: summaries.length, badgePairs };
}

/** Open a package family in Systems, then a member that is not its first package. */
async function checkFamilySelection(context, base, state) {
    const family = state.nodes.find(node =>
        node.kind === 'publication' && node.show_in_readme && node.details?.length > 1);

    if (!family) return;

    const page = await context.newPage();
    const member = state.nodes.find(node => node.kind === 'package' && node.label === family.details[1]);
    await page.goto(base);
    await page.waitForSelector('.dock:not([inert])');
    await page.click('button[data-form="systems"]');
    await page.locator(`#nodes [data-id="${member.id}"] .orb`).click();

    assert.equal(await page.locator('#detail-title').textContent(), member.label);
    assert.equal(await page.locator('#detail-link').getAttribute('href'), member.url);
    await page.keyboard.press('Escape');

    // The release lines list the same packages in the same order.
    const release = page.locator(`#board [data-family="${family.id}"]`);
    await release.locator('summary').click();
    const published = state.edges.filter(edge => edge.kind === 'publishes' && edge.from === family.id);
    assert.deepEqual(await release.locator('.package').evaluateAll((items, count) =>
        items.slice(0, count).map(item => item.dataset.open), published.length), published.map(edge => edge.to));
    await release.locator(`[data-open="${member.id}"]`).press('Enter');
    await page.waitForSelector('.detail-panel.is-open');
    assert.equal(await page.locator('#detail-title').textContent(), member.label);

    await page.close();
}

/** Derive the link contract from published membership, excluding planned-only badge targets. */
export function expectedPackageLinks(state) {
    const packages = state.nodes.filter(node => node.kind === 'package' && node.show_in_readme);

    const layout = state.presentation?.publication_layout;

    if (!['compact', 'detailed'].includes(layout)) return packages.map(node => node.url);

    const result = layout === 'detailed' ? packages.map(node => node.url) : [];
    const byId = new Map(packages.map(node => [node.id, node]));

    for (const family of state.nodes.filter(node => node.kind === 'publication' && node.show_in_readme)) {
        const members = state.edges.filter(edge => edge.kind === 'publishes' && edge.show_in_readme &&
            edge.from === family.id && byId.has(edge.to)).map(edge => byId.get(edge.to));
        const primary = members.find(node => node.label.toLowerCase() === family.label.toLowerCase()) ?? members[0];

        if (layout === 'detailed') {
            for (const member of members) {
                for (const line of familyReleaseLines(state, family)) {
                    const version = line.versions?.[member.label.toLowerCase()];

                    if (member.url && version) result.push(`${member.url.replace(/\/$/, '')}/${version}/`);
                }
            }

            continue;
        }

        if (primary?.url) result.push(primary.url);

        for (const line of familyReleaseLines(state, family)) {
            const versions = members.map(node => line.versions?.[node.label.toLowerCase()]);
            const unique = [...new Set(versions)];

            if (primary?.url && unique.length === 1 && unique[0]) {
                result.push(`${primary.url.replace(/\/$/, '')}/${unique[0]}/`);
            }
        }

        for (const badge of family.family_info?.badges ?? []) {
            const member = members.find(node => node.label === badge.package);

            if (member?.url) result.push(member.url);
        }
    }

    return result;
}

/** Resolve only the declared policy on the public family repository, preserving ordinary consumers. */
function familyReleaseLines(state, family) {
    if (!family.family_info?.release_policy || !family.url) return [];

    const repository = new URL(family.url).pathname.replace(/^\/|\/$/g, '').toLowerCase();

    return Object.entries(state.release_lines ?? {}).find(([key]) => key.toLowerCase() === repository)?.[1] ?? [];
}

/** Assert observed text, version targets, and visible non-overlapping release typography. */
export function assertReleaseLineRows(rows, lines, primaryUrl, members, planned = false) {
    assert.equal(rows.length, lines.length, 'Every observed release line must render exactly once');

    for (const [index, line] of lines.entries()) {
        const row = rows[index];
        const ids = members ?? Object.keys(line.versions ?? {});
        const versions = ids.map(id => line.versions?.[id.toLowerCase()]).filter(Boolean);
        const unique = [...new Set(versions)];
        const common = versions.length === ids.length && unique.length === 1 ? unique[0] : null;
        const status = versions.length === 0 ? 'missing' : versions.length < ids.length ? 'partial' : 'mixed';
        const version = planned ? (lines.length === 1 ? 'Planned' : `${line.major}.x planned`)
            : common ?? `${line.major}.x ${status}`;
        const expectedUrl = !planned && common && primaryUrl ? `${primaryUrl.replace(/\/$/, '')}/${common}/` : null;

        assert.equal(row.version, version);
        assert.equal(row.framework, `.NET ${line.frameworks.join(' / ')}`);
        assert.equal(row.href, expectedUrl);
        assert.ok(row.width > 0 && row.frameworkWidth > 0, 'Release labels must have visible bounds');
        assert.equal(row.overlap, false, 'Release version and framework must not overlap');
    }
}

/** Require measured multi-release and multi-target evidence without imposing fixtures on normal profiles. */
async function checkReleaseLines(panel, state) {
    const result = { multiRelease: 0, multiTarget: 0, badges: 0, rows: 0, plannedRows: 0 };
    const families = state.nodes.filter(node => node.kind === 'publication' && node.show_in_readme);

    for (const family of families) {
        const lines = familyReleaseLines(state, family);

        if (!lines.length) continue;

        const members = state.edges.filter(edge => edge.kind === 'publishes' && edge.from === family.id)
            .map(edge => state.nodes.find(node => node.id === edge.to && node.show_in_readme)).filter(Boolean);
        const primary = members.find(node => node.label.toLowerCase() === family.label.toLowerCase()) ?? members[0];
        const familyGroup = panel.locator(`[data-node-id="${family.id}"]`);

        assert.equal(await familyGroup.count(), 1, `Release family ${family.id} must render exactly once`);
        const detailed = state.presentation?.publication_layout === 'detailed';
        const groups = detailed ? familyGroup.locator('[data-package-row]') : familyGroup;
        const count = await groups.count();
        const groupIds = await groups.evaluateAll(elements => elements.map(element => element.dataset.nodeId));

        for (let index = 0; index < count; index++) {
            const group = groups.nth(index);
            const member = detailed ? members.find(node => node.id === groupIds[index]) : primary;
            const planned = detailed ? await group.getAttribute('data-planned') === 'true'
                : members.length === 0 && (family.family_info?.planned?.length ?? 0) > 0;
            const rows = await readReleaseRows(group);
            const labels = detailed ? (member ? [member.label] : []) : members.map(node => node.label);

            assertReleaseLineRows(rows, lines, member?.url, labels, planned);
            result.rows += rows.length;
            result.plannedRows += planned ? rows.length : 0;
        }

        result.multiRelease += Number(lines.length > 1);
        result.multiTarget += Number(lines.length === 1 && lines[0].frameworks.length > 1);
        result.badges += await familyGroup.locator('text[data-badge-end]').count();
    }

    return result;
}

/** Read actual rendered row geometry for compact cards and individual detailed package rows. */
async function readReleaseRows(group) {
    return group.locator('[data-section="release-lines"] [data-part="version"]')
        .evaluateAll(elements => elements.map(version => {
            const framework = version.parentElement.querySelector('[data-part="framework"]');
            const left = version.getBoundingClientRect();
            const right = framework.getBoundingClientRect();

            return { version: version.textContent, framework: framework.textContent,
                href: version.closest('a')?.getAttribute('href') ?? null,
                width: left.width, frameworkWidth: right.width,
                overlap: left.right > right.left && left.left < right.right &&
                    left.bottom > right.top && left.top < right.bottom };
        }));
}

/** Measure every release label against its allocated SVG column before interaction replaces the SVG. */
export async function measureReleaseBounds(panel) {
    await panel.ownerDocument.fonts.ready;
    let releaseFrameworks = 0;
    let releaseHeaders = 0;

    for (const family of panel.querySelectorAll('[data-node-kind="publication"]')) {
        if (!family.querySelectorAll('[data-section="release-lines"]').length) continue;

        const versions = family.querySelectorAll('[data-part="version"]');
        const frameworks = family.querySelectorAll('[data-part="framework"]');

        if (!versions.length || frameworks.length !== versions.length) {
            throw new Error('Every release version requires a measured framework label');
        }

        for (const framework of frameworks) {
            const box = framework.getBBox();
            const end = Number(framework.dataset.frameworkEnd);

            if (!(Number.isFinite(end) && box.width > 0 && box.x + box.width <= end + 0.5)) {
                throw new Error('Release framework exceeds its right column edge or has no visible width');
            }

            releaseFrameworks++;
        }

        if (panel.dataset.layout !== 'compact') continue;

        const title = family.querySelector('[data-part="release-title"]');
        const count = family.querySelector('[data-part="count"]');

        if (!title || !count) throw new Error('Compact release card requires measured title and count');

        const titleBox = title.getBBox();
        const countBox = count.getBBox();
        const titleEnd = Number(title.dataset.titleEnd);
        const countStart = Number(count.dataset.countStart);

        // The allocated columns and the painted glyphs must both leave an actual visible gutter.
        if (!(Number.isFinite(titleEnd) && Number.isFinite(countStart) && titleBox.width > 0 &&
            countBox.width > 0 && titleBox.x + titleBox.width <= titleEnd + 0.5 &&
            countBox.x >= countStart - 0.5 && countStart - titleEnd >= 1 &&
            title.getBoundingClientRect().right < count.getBoundingClientRect().left)) {
            throw new Error('Release title and count exceed their columns or lose their visible gutter');
        }

        releaseHeaders++;
    }

    return { releaseFrameworks, releaseHeaders };
}
