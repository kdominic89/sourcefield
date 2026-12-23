import assert from 'node:assert/strict';

/** Exercise canonical publication layouts and their native keyboard links without navigating away. */
export async function runPublicationChecks({ browser, base }) {
    const page = await browser.newPage({ viewport: { width: 1500, height: 1100 } });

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

        return { present: true, layout: layout ?? 'legacy', families, packages: packages.length,
            planned: planned.length, keyboardLinks: count };
    } finally {
        await page.close();
    }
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
