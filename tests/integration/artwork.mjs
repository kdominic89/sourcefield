import assert from 'node:assert/strict';

/** Collect browser errors and policy violations of every page that this context opens. */
export async function watchContext(context) {
    const errors = [];

    await context.addInitScript(() => document.addEventListener('securitypolicyviolation', event =>
        console.error(`Policy violation: ${event.violatedDirective} ${event.sourceFile}:${event.lineNumber}`)));
    context.on('page', page => {
        page.on('pageerror', error => errors.push(error.message));
        page.on('console', message => {
            if (message.type() === 'error') errors.push(message.text());
        });
    });

    return errors;
}

/** Read the published snapshot that the checks compare with. */
export async function readState(context, base) {
    const response = await context.request.get(new URL('profile-state.json', base).href);
    assert.equal(response.ok(), true);

    return response.json();
}

/** Move the history slider like a pointer does. The first position is the earliest state. */
export async function moveHistory(page, position) {
    await page.locator('#history-range').evaluate((range, value) => {
        range.value = value;
        range.dispatchEvent(new Event('input', { bubbles: true }));
    }, position);
}

/** Open an entry of the shown state by its address, without looking for a control. */
export async function openEntry(page, id) {
    await page.evaluate(async address => {
        if (location.hash === address) return;

        const changed = new Promise(resolve => window.addEventListener('hashchange', resolve, { once: true }));
        location.hash = address;
        await changed;
    }, `#/${encodeURIComponent(id)}`);
    await page.waitForSelector('.detail-panel.is-open');
}

/**
 * Show generated README artwork untouched in its own document, where its own style sheet animates it.
 * @param {import('playwright').BrowserContext} context Context with the wanted viewport and motion preference.
 * @param {string} base Root of the generated site.
 * @param {'dark'|'light'|'static'} flavor File to show.
 * @returns {Promise<import('playwright').Page>} Page whose `#artwork` contains the SVG.
 */
export async function openArtwork(context, base, flavor) {
    const response = await context.request.get(new URL(`sourcefield.${flavor}.svg`, base).href);
    assert.equal(response.ok(), true, `Missing ${flavor} artwork`);

    const page = await context.newPage();
    const url = new URL(`artwork-${flavor}.html`, base).href;
    const body = '<!doctype html><html lang="en"><head><meta charset="utf-8"><title>Artwork</title>'
        + `<link rel="icon" href="data:,"></head><body><main id="artwork">${await response.text()}</main></body></html>`;
    await page.route(url, route => route.fulfill({ contentType: 'text/html', body }));
    await page.goto(url);
    await page.waitForSelector('#artwork svg');

    return page;
}
