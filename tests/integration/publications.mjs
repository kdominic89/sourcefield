import assert from 'node:assert/strict';

/** Exercise canonical publication layouts and their native keyboard links without navigating away. */
export async function runPublicationChecks({ browser, base }) {
    const page = await browser.newPage({ viewport: { width: 1500, height: 1100 }, reducedMotion: 'reduce' });

    try {
        await page.goto(base);
        await page.waitForSelector('#profile-view svg');
        const state = await (await page.request.get(new URL('profile-state.json', base).href)).json();
        const panel = page.locator('#profile-view [data-module="publications"]');

        if (await panel.count() === 0) return { present: false };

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

        // Measure the loaded SVG before Systems replaces it with the interactive canvas.
        const text = await panel.evaluate(measurePublicationText);

        if (layout === 'compact') await checkFamilySelection(page, state);

        if (layout === 'detailed' && packages.length && await page.locator('#domain-button').isVisible()) {
            await checkPackageOpacity(page, panel);
        }

        return { present: true, layout: layout ?? 'legacy', families, packages: packages.length,
            planned: planned.length, keyboardLinks: count, ...text };
    } finally {
        await page.close();
    }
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

/** Select a shared anchor, then open a non-primary package without following an external link. */
async function checkFamilySelection(page, state) {
    const family = state.nodes.find(node =>
        node.kind === 'publication' && node.show_in_readme && node.details.length > 1);

    if (!family) return;

    await page.click('[data-layer="systems"]');
    const stage = await page.locator('.stage').boundingBox();
    const { width, height } = state.canvas;
    const fit = Math.min(stage.width / width, stage.height / height) * 1.08;

    await page.mouse.click(stage.x + stage.width / 2 + (family.x - width / 2) * fit,
        stage.y + stage.height / 2 + (family.y - height / 2) * fit);

    assert.equal(await page.locator('#detail-title').textContent(), family.label);
    const buttons = page.locator('#detail-list button');

    assert.deepEqual(await buttons.allTextContents(), family.details);
    await buttons.nth(1).press('Enter');

    const member = state.nodes.find(node => node.kind === 'package' && node.label === family.details[1]);

    assert.equal(await page.locator('#detail-title').textContent(), member.label);
    assert.equal(await page.locator('#detail-link').getAttribute('href'), member.url);
}

/** Nested SVG groups multiply opacity, so inspect the complete path from a row to the root. */
async function checkPackageOpacity(page, panel) {
    const row = panel.locator('[data-node-kind="package"]').first();
    const button = page.locator('#domain-button');

    await button.click();

    if (!await row.evaluate(element => Boolean(element.closest('.is-filtered')))) {
        await button.click();
    }

    const opacity = await row.evaluate(element => {
        let opacity = 1;

        for (let group = element; group; group = group.parentElement) {
            opacity *= Number(getComputedStyle(group).opacity);
        }

        return opacity;
    });

    assert.equal(opacity, .12);
}

/** Derive the link contract from published membership, excluding planned-only badge targets. */
export function expectedPackageLinks(state) {
    const packages = state.nodes.filter(node => node.kind === 'package' && node.show_in_readme);

    if (state.presentation?.publication_layout !== 'compact') return packages.map(node => node.url);

    const result = [];
    const byId = new Map(packages.map(node => [node.id, node]));

    for (const family of state.nodes.filter(node => node.kind === 'publication' && node.show_in_readme)) {
        const members = state.edges.filter(edge => edge.kind === 'publishes' && edge.show_in_readme &&
            edge.from === family.id && byId.has(edge.to)).map(edge => byId.get(edge.to));
        const primary = members.find(node => node.label.toLowerCase() === family.label.toLowerCase()) ?? members[0];

        if (primary?.url) result.push(primary.url);

        for (const badge of family.family_info?.badges ?? []) {
            const member = members.find(node => node.label === badge.package);

            if (member?.url) result.push(member.url);
        }
    }

    return result;
}
