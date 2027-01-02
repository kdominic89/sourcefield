import assert from 'node:assert/strict';
import { join } from 'node:path';
import { historyText } from '../support/history.mjs';
import { moveHistory, openEntry, readState, watchContext } from './artwork.mjs';

const DAYS = ['2026-09-01', '2026-09-02', '2026-09-04', '2026-09-05'];

const pressed = (page, selector) => page.locator(`${selector}[aria-pressed="true"]`);
const opened = page => page.waitForSelector('.detail-panel.is-open');
const closed = page => page.waitForSelector('.detail-panel:not(.is-open)', { state: 'attached' });

/** Four recorded days with one known gain, one release and one new project, and two full states. */
function sampleHistory(state) {
    const project = state.nodes.find(node => node.kind === 'project');
    const hashes = ['1111111111111111', '2222222222222222'];
    const add = (date, kind, change) => ({ date, kind, ...change });
    const name = { provider: 'nuget', id: 'Sample.Package' };

    return {
        states: hashes.map((hash, index) =>
            ({ ...state, semantic_hash: hash, generated_at: `${DAYS[index * 3]}T08:00:00Z` })),
        timeline: {
            schema_version: 1, dates: DAYS,
            series: [{ ...name, kind: 'downloads', period: 'lifetime', values: [100, 140, 220, 1300] }],
            changes: [
                add(DAYS[0], 'package-added', name),
                add(DAYS[0], 'baseline', { ...name, channel: 'latest', to: '1.0.0' }),
                add(DAYS[2], 'version', { ...name, channel: 'latest', from: '1.0.0', to: '1.1.0' }),
                add(DAYS[3], 'project-added', { id: project.id.replace('project:', ''), label: project.label }),
            ],
        },
    };
}

/** Publish a year of contributions and the sample history in front of the generated site. */
async function openSample(context, base, state) {
    const page = await context.newPage();
    const { timeline, states } = sampleHistory(state);
    const activity = Array.from({ length: 365 }, (_, day) => {
        const count = day % 5 * 3;

        return { date: new Date(Date.UTC(2025, 8, 6 + day)).toISOString().slice(0, 10), count,
            level: Math.min(4, day % 5) };
    });
    const answer = (path, json) => page.route(`**/${path}`, route => route.fulfill({ json }));
    await answer('profile-state.json', { ...state, activity, generated_at: '2026-09-07T08:00:00Z' });
    await page.route('**/history/history.jsonl', route => route.fulfill({ body: historyText(states, timeline) }));

    await page.goto(base);
    await page.waitForSelector('.dock:not([inert])');
    await page.waitForSelector('#time:not([hidden])');

    return page;
}

/** Whatever the README drawing links, connects or names as a version is on the page as well. */
async function checkReadme(page, state) {
    const drawing = await page.evaluate(async () => {
        const text = await (await fetch('./sourcefield.static.svg')).text();
        const svg = new DOMParser().parseFromString(text, 'image/svg+xml');

        return {
            links: [...new Set([...svg.querySelectorAll('a')].map(link => link.getAttribute('href')))],
            edges: [...svg.querySelectorAll('[data-from][data-to]')].map(edge => [edge.dataset.from, edge.dataset.to]),
        };
    });
    const kinds = ['domain', 'project', 'package', 'publication'];
    const links = new Set(await page.locator('a[href]').evaluateAll(items => items.map(link => link.href)));
    const listed = new Map();
    const commands = [];

    // Section packages have board entries but no standalone nodes in the exported graph.
    const board = await page.locator('#board [data-open]').evaluateAll(items => items.map(item => item.dataset.open));
    const graph = state.nodes.filter(node => kinds.includes(node.kind)).map(node => node.id);
    const nodes = page.locator('#nodes [data-id]');
    const drawn = new Set(await nodes.evaluateAll(items => items.map(item => item.dataset.id)));

    for (const id of new Set([...graph.filter(key => drawn.has(key)), ...board])) {
        await openEntry(page, id);
        const shown = await page.locator('#detail-panel').evaluate(panel => ({
            links: [...panel.querySelectorAll('a[href]')].map(link => link.href),
            entries: [...panel.querySelectorAll('[data-open]')].map(button => button.dataset.open),
            commands: [...panel.querySelectorAll('[data-copy]')].map(button => button.dataset.copy),
        }));

        shown.links.forEach(link => links.add(link));
        listed.set(id, shown.entries);
        commands.push(...shown.commands);
    }

    assert.ok(drawing.links.length && drawing.edges.length);
    assert.deepEqual(drawing.links.filter(link => !links.has(link)), [], 'the page misses links of the README');
    assert.deepEqual(drawing.edges.filter(([from, to]) => to.startsWith('project:') &&
        !listed.get(from)?.includes(to)), [], 'the page misses relationships of the README');

    for (const command of commands) {
        const [, name, version] = command.match(/^dotnet add package (\S+) --version (\S+)$/m) ?? [];
        if (!name) continue;

        const prefix = `https://www.nuget.org/packages/${name}/`;
        const versions = drawing.links.filter(link => link.startsWith(prefix) && link !== prefix);
        if (versions.length) assert.ok(versions.some(url => url.replace(/\/$/, '') === `${prefix}${version}`), command);
    }

    await page.keyboard.press('Escape');
    await closed(page);
}

/** Assistive technology gets one name per control and the headings in reading order. */
async function checkStructure(page, state) {
    const { headings, nested, unnamed } = await page.evaluate(() => {
        const shown = element => element.checkVisibility() && !element.closest('[inert], dialog:not([open])');
        const controls = [...document.querySelectorAll('button, a[href], input, select')].filter(shown);

        return {
            headings: [...document.querySelectorAll('h1, h2, h3')].filter(shown).map(item => item.localName),
            nested: document.querySelectorAll('button :is(h1, h2, h3, h4, [role="heading"])').length,
            unnamed: controls.filter(item => !item.innerText?.trim() && !item.getAttribute('aria-label') &&
                !item.labels?.length).map(item => item.outerHTML.slice(0, 120)),
        };
    });

    assert.deepEqual(headings.slice(0, 2), ['h1', 'h2']);
    assert.equal(headings.filter(name => name === 'h1').length, 1);
    assert.equal(await page.evaluate(() => Boolean(document.querySelector('h1').compareDocumentPosition(
        document.querySelector('#nodes')) & Node.DOCUMENT_POSITION_FOLLOWING)), true, 'the title comes first');
    assert.equal(nested, 0, 'a heading inside a button is lost');
    assert.deepEqual(unnamed, []);
    assert.equal(await page.locator('.card h3').count(),
        state.nodes.filter(node => node.kind === 'project').length);
}

/** Entries appear at their place. Nothing jumps while the page loads, on a phone either. */
async function checkStability(context, base) {
    for (const viewport of [{ width: 1440, height: 900 }, { width: 390, height: 844 }]) {
        const page = await context.newPage();
        await page.setViewportSize(viewport);
        await page.addInitScript(() => {
            window.shifts = [];
            new PerformanceObserver(list => window.shifts.push(...list.getEntries().map(entry => entry.value)))
                .observe({ type: 'layout-shift', buffered: true });
        });
        await page.goto(base);
        await page.waitForSelector('.dock:not([inert])');
        await page.waitForFunction(() => [...document.querySelectorAll('.node')]
            .some(node => getComputedStyle(node).visibility === 'visible'));
        await page.waitForTimeout(600);

        const total = await page.evaluate(() => window.shifts.reduce((sum, value) => sum + value, 0));
        assert.ok(total < .05, `layout shift ${total.toFixed(3)} at ${viewport.width}`);
        await page.close();
    }
}

/** Links lead only to sections that have content, and the bar marks the one in view. */
async function checkNavigation(page) {
    const links = await page.locator('#sections a').evaluateAll(items => items.map(link => ({
        href: link.getAttribute('href'), shown: !link.hidden, target: !document.querySelector(link.hash).hidden,
    })));

    for (const { href, shown, target } of links) assert.equal(shown, target, href);

    const visible = links.filter(link => link.shown).map(link => link.href);
    assert.ok(visible.length >= 2);

    for (const href of visible) {
        await page.locator(`#sections a[href="${href}"]`).click();
        await page.waitForFunction(selector =>
            document.querySelector('#sections [aria-current]')?.getAttribute('href') === selector, href);
    }

    await page.locator('.identity').click();
    await page.waitForFunction(() => window.scrollY === 0);

    return visible;
}

/** Cards follow the text filter, the order and the owner, and offer a way out of an empty result. */
async function checkProjects(page, state) {
    const names = () => page.locator('.card .card-name').allTextContents();
    const all = await names();
    assert.equal(all.length, state.nodes.filter(node => node.kind === 'project').length);

    await page.locator('#project-order').selectOption('name');
    const sorted = await names();
    assert.deepEqual(sorted, [...sorted].sort((left, right) => left.localeCompare(right, 'en')));

    await page.locator('#project-query').fill('zzzz-no-such-project');
    assert.deepEqual(await names(), []);
    await page.locator('#cards .link').click();
    assert.deepEqual(await names(), sorted);
    await page.locator('#project-order').selectOption('curated');
    assert.deepEqual(await names(), all);

    const owners = page.locator('#project-owners button');
    if (await owners.count() < 2) return;

    await owners.last().click();
    assert.ok((await names()).length < all.length);
    assert.equal(await pressed(page, '#owners button').count(), 1, 'both legends show the filter');
    await owners.last().click();
    assert.deepEqual(await names(), all);
}

/** Every library offers a command for its target, and the copied text is the shown one. */
async function checkBuilder(page) {
    const libraries = page.locator('#builder .libraries label');
    const count = await libraries.count();
    if (!count) return 0;

    for (let index = 0; index < count; index++) {
        await libraries.nth(index).click();
        assert.equal(await page.locator('#builder .libraries input').nth(index).isChecked(), true);
        assert.ok((await page.locator('#builder pre').textContent()).trim());
    }

    const copy = page.locator('#builder [data-copy]:not([disabled])');

    if (await copy.count()) {
        await copy.click();
        const text = await copy.getAttribute('data-copy');
        assert.equal(await page.evaluate(() => globalThis.copied), text);
        const shown = (await page.locator('#builder pre').textContent()).replaceAll('\u200b', '');
        for (const line of text.split('\n')) assert.ok(shown.includes(line), line);
        assert.match(await page.locator('#toast').textContent(), /copied/i);
    }

    return count;
}

/** Release lines unfold by keyboard, and a package opens its details. */
async function checkReleaseLines(page) {
    const release = page.locator('#board .release').first();
    if (!await release.count()) return;

    await release.locator('summary').press('Enter');
    assert.equal(await release.evaluate(element => element.open), true);
    const entry = release.locator('[data-open]').first();
    const id = await entry.getAttribute('data-open');
    await entry.press('Enter');
    await opened(page);
    assert.equal(await page.evaluate(() => decodeURIComponent(location.hash)), `#/${id}`);

    await page.keyboard.press('Escape');
    await closed(page);
    assert.equal(await entry.evaluate(element => element === document.activeElement), true);
}

/** Contributions, daily downloads and the list of changes come from the published history. */
async function checkActivity(page, state) {
    const project = state.nodes.find(node => node.kind === 'project');
    const personal = state.profile.variant === 'personal';
    const reader = page.getByRole('slider', { name: 'Daily contributions' });
    assert.equal(await reader.isVisible(), personal);

    if (personal) {
        await reader.press('Home');
        assert.equal(await reader.getAttribute('aria-valuetext'), '6 Sept 2025, 0 contributions');
        await reader.press('ArrowRight');
        assert.equal(await reader.getAttribute('aria-valuetext'), '7 Sept 2025, 3 contributions');
        await reader.press('End');
        assert.equal(await reader.getAttribute('aria-valuetext'), '5 Sept 2026, 12 contributions');
        const reading = await page.locator('#contribution-value').textContent();
        assert.equal(reading, await reader.getAttribute('aria-valuetext'));
        // Chromium can expose the numeric position instead of the native slider's aria-valuetext.
        assert.equal(await reader.getAttribute('aria-describedby'), 'contribution-value');
        assert.equal(await page.locator('#contribution-value').getAttribute('role'), 'status');
    }

    const title = personal ? '2,190 contributions' : 'Activity';
    assert.equal(await page.locator('#activity-title').textContent(), title);
    assert.equal(await page.locator('.skyline').isVisible(), personal, 'contributions belong to a person');
    assert.equal(await page.locator('#rhythm').isVisible(), personal);
    assert.equal(await page.locator('#skyline').evaluate(canvas => {
        const { data } = canvas.getContext('2d').getImageData(0, 0, canvas.width, canvas.height);

        return data.some(value => value);
    }), personal);

    const feed = page.locator('#feed li');
    assert.equal(await feed.count(), 2, 'the first recorded day is no change');
    assert.match(await feed.first().textContent(), /5 Sept?/);
    assert.match(await feed.nth(1).textContent(), /Sample\.Package.*1\.0\.0.*1\.1\.0/);
    await feed.first().locator('button').press('Enter');
    await opened(page);
    assert.equal(await page.locator('#detail-title').textContent(), project.label);
    await page.keyboard.press('Escape');
    await closed(page);
}

/** Every machine shows its own symbol, or a chip if it names none. */
async function checkSetup(page, state) {
    const { hardware = [] } = state.presentation ?? {};
    const symbols = await page.locator('#gear .machine use').evaluateAll(items =>
        items.map(item => item.getAttribute('href')));

    assert.deepEqual(symbols, hardware.map(({ icon = 'chip' }) => `#i-${icon}`));
}

/** The slider reaches every recorded day, and the replay ends at the published state. */
async function checkHistory(page) {
    const range = page.locator('#history-range');
    const label = page.locator('#archive-label');
    assert.equal(await range.getAttribute('max'), String(DAYS.length));
    assert.equal(await page.locator('#history-curve polyline').count(), 1);

    const publishedChange = await page.locator('#feed li').first().elementHandle();

    await moveHistory(page, 1);
    await page.waitForSelector('#archive:not([hidden])');
    assert.equal(await publishedChange.evaluate(row => row.isConnected), true, 'replay keeps the published feed');
    await publishedChange.dispose();
    assert.equal(await label.textContent(), 'Viewing 2 Sept 2026, field from 1 Sept');
    assert.match(await range.getAttribute('aria-valuetext'), /^2026-09-02 .*140 downloads/);

    await page.locator('#archive-close').click();
    await page.waitForSelector('#archive[hidden]', { state: 'attached' });
    assert.equal(await range.inputValue(), String(DAYS.length));

    await page.locator('#replay-button').click();
    await page.waitForSelector('#replay-card:not([hidden])');
    assert.equal(await page.locator('#replay-button').getAttribute('aria-label'), 'Stop replay');
    await page.waitForFunction(() => document.querySelector('#replay-button').title === 'Replay history');
    assert.equal(await range.inputValue(), String(DAYS.length));
    assert.equal(await page.locator('#archive').isVisible(), false);
    assert.equal(await page.locator('#replay-card').isVisible(), false);
}

/** Three states of a profile that gains a version, and then a project and a package. */
function growingProfile() {
    const point = { x: 50, y: 50 };
    const project = (id, label) => ({ ...point, id: `project:${id}`, kind: 'project', domain: 'owner', label });
    const family = { ...project('tool', 'Tool'), id: 'publication:tool', kind: 'publication' };
    const member = id => ({ ...point, id: `package:${id}`, kind: 'package', domain: 'owner', label: id });
    const facts = (id, version) => ({ id, owner: 'owner', total_downloads: 10, version, url: null });
    const profile = { variant: 'personal', username: 'owner', display_name: 'Owner' };
    const state = {
        schema_version: 3, profile, stats: {}, mode: 'live', canvas: { width: 100, height: 100 },
        nodes: [{ ...point, id: 'domain:owner', kind: 'domain', domain: 'owner', scope: 'personal', label: 'owner' },
            project('tool', 'Tool'), family, member('Sample.Tool')],
        edges: [{ from: 'domain:owner', to: 'project:tool', kind: 'contains', weight: 1 },
            { from: 'publication:tool', to: 'package:Sample.Tool', kind: 'publishes', weight: 1 }],
        packages: [facts('Sample.Tool', '1.0.0')],
    };
    const grown = {
        ...state, nodes: [...state.nodes, project('kit', 'Kit'), member('Sample.Kit')],
        edges: [...state.edges, { from: 'domain:owner', to: 'project:kit', kind: 'contains', weight: 1 },
            { from: 'publication:tool', to: 'package:Sample.Kit', kind: 'publishes', weight: 1 }],
        packages: [facts('Sample.Tool', '1.1.0'), facts('Sample.Kit', '1.0.0')],
    };
    const nuget = { provider: 'nuget', id: 'Sample.Tool' };

    return {
        states: [state, { ...state, packages: [facts('Sample.Tool', '1.1.0')] }, grown].map((item, index) => ({
            ...item, semantic_hash: String(index + 1).repeat(16), generated_at: `${DAYS[[0, 2, 3][index]]}T08:00:00Z`,
        })),
        timeline: {
            schema_version: 1, dates: DAYS,
            series: [{ ...nuget, kind: 'downloads', period: 'lifetime', values: [100, 140, 220, 1300] }],
            changes: [
                { date: DAYS[0], kind: 'project-added', id: 'tool', label: 'Tool' },
                { ...nuget, date: DAYS[0], kind: 'package-added' },
                { ...nuget, date: DAYS[0], kind: 'baseline', channel: 'latest', to: '1.0.0' },
                { ...nuget, date: DAYS[2], kind: 'version', channel: 'latest', from: '1.0.0', to: '1.1.0' },
                { date: DAYS[3], kind: 'project-added', id: 'kit', label: 'Kit' },
                { ...nuget, date: DAYS[3], kind: 'package-added', id: 'Sample.Kit' },
            ],
        },
    };
}

/** A replay names every event. With motion, a new project also flies in. */
async function checkReplay(browser, base, reducedMotion) {
    const context = await browser.newContext({ viewport: { width: 1440, height: 900 }, reducedMotion });

    try {
        const errors = await watchContext(context);
        const page = await context.newPage();
        const { states, timeline } = growingProfile();
        await page.route('**/profile-state.json', route => route.fulfill({
            json: { ...states.at(-1), generated_at: '2026-09-07T08:00:00Z' },
        }));
        await page.route('**/history/history.jsonl', route => route.fulfill({ body: historyText(states, timeline) }));
        await page.goto(base);
        await page.waitForSelector('#time:not([hidden])');
        await page.evaluate(() => {
            const replay = { days: new Map(), news: new Set(), flight: [] };
            globalThis.replay = replay;
            new MutationObserver(() => {
                const lines = [...document.querySelectorAll('#replay-card li')].map(line => line.textContent);
                if (lines.length) replay.days.set(document.querySelector('.replay-day').textContent, lines);
            }).observe(document.querySelector('#replay-card'), { childList: true, subtree: true });
            const follow = () => {
                const kit = document.querySelector('#nodes [data-id="project:kit"]');
                const day = document.querySelector('.replay-day').textContent;
                if (kit && !kit.hidden && day === '5 Sept 2026') {
                    const [place, center] = [kit, document.querySelector('#nodes [data-id="domain:owner"]')]
                        .map(node => node.getBoundingClientRect());
                    replay.flight.push(Math.hypot(place.x - center.x, place.y - center.y));
                }

                for (const note of document.querySelectorAll('#nodes .news')) {
                    const { dataset, hidden } = note.closest('.node');
                    if (!hidden) replay.news.add(`${dataset.id} ${note.textContent}`);
                }

                requestAnimationFrame(follow);
            };
            follow();
        });
        await page.locator('#replay-button').click();
        await page.waitForFunction(() => document.querySelector('#replay-button').title === 'Stop replay');
        await page.waitForFunction(() => document.querySelector('#replay-button').title === 'Replay history');

        const { days, news, flight } = await page.evaluate(() => {
            const { days, news, flight } = globalThis.replay;

            return { days: [...days], news: [...news], flight };
        });
        assert.deepEqual(days, [
            ['1 Sept 2026', ['1 project Tool']],
            ['4 Sept 2026', ['Tool 1.1.0']],
            ['5 Sept 2026', ['New project Kit', 'New package Sample.Kit']],
        ]);
        assert.deepEqual(news, ['project:tool 1.1.0']);
        // Without a flight, a new entry starts at about twice the distance of its place.
        const [farthest, end] = [Math.max(...flight), flight.at(-1)];
        assert.equal(farthest > end * 3, reducedMotion === 'no-preference',
            `a new project comes from ${farthest.toFixed()} to ${end.toFixed()} pixels with ${reducedMotion}`);
        assert.equal(await page.locator('#nodes [data-id="project:kit"]').getAttribute('hidden'), null);
        await page.waitForFunction(() => !document.querySelector('#nodes .news'));
        assert.deepEqual(errors, []);
    } finally {
        await context.close();
    }
}

/** An address opens its entry. The way back leads through the entries opened since then. */
async function checkAddress(context, base, state) {
    const page = await context.newPage();
    const [first, second = first] = state.nodes.filter(node => node.kind === 'project');
    const title = page.locator('#detail-title');
    await page.goto(new URL(`#/${encodeURIComponent(first.id)}`, base).href);
    await opened(page);
    assert.equal(await title.textContent(), first.label);
    assert.equal(await page.locator('#detail-back').isVisible(), false);

    if (second !== first) {
        await page.evaluate(id => { location.hash = `#/${encodeURIComponent(id)}`; }, second.id);
        await page.waitForSelector('#detail-back:not([hidden])');
        assert.equal(await title.textContent(), second.label);
        await page.locator('#detail-back').click();
        assert.equal(await title.textContent(), first.label);
    }

    await page.locator('#detail-close').click();
    assert.equal(await page.evaluate(() => location.hash), '');
    await page.close();
}

/** The artwork follows the theme until a version is picked. */
async function checkArtwork(page) {
    const image = page.locator('#artwork-image');
    const shown = () => pressed(page, '[data-artwork]').getAttribute('data-artwork');
    assert.equal(await shown(), 'dark');
    await page.locator('#theme-button').click();
    assert.equal(await shown(), 'light');

    await page.locator('[data-artwork="static"]').click();
    await page.locator('#theme-button').click();
    assert.equal(await shown(), 'static');
    assert.equal(await page.locator('#artwork-link').getAttribute('href'), './sourcefield.static.svg');
    await page.waitForFunction(() => {
        const picture = document.querySelector('#artwork-image');

        return picture.complete && picture.naturalWidth > 0 && picture.currentSrc.endsWith('.static.svg');
    });
    assert.ok(await image.isVisible());
}

/** Texts of project cards that reach into the outer ring of their artwork. */
async function coveredCards(page) {
    return page.locator('#cards .card').evaluateAll(cards => cards.flatMap(card => {
        const art = card.querySelector('.art').getBoundingClientRect();
        const [x, y] = [art.x + art.width / 2, art.y + art.height / 2];
        const texts = [...card.querySelectorAll('.owner, .card-name button, .card-text, .stack, .facts')];

        return texts.filter(text => {
            const range = document.createRange();
            range.selectNodeContents(text);

            // The outermost ring of complete artwork has four fifths of its width.
            return [...range.getClientRects()].some(box => box.width && Math.hypot(
                Math.max(box.left - x, 0, x - box.right), Math.max(box.top - y, 0, y - box.bottom)) < art.width * .4);
        }).map(text => text.textContent);
    }));
}

/** No section may be wider than the window, and controls stay above the lowest edge of the page. */
async function checkWidths(page, state, output) {
    for (const width of [1440, 1024, 720, 390, 320]) {
        await page.setViewportSize({ width, height: 800 });
        await page.waitForTimeout(150);
        assert.ok(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth),
            `overflow at ${width}`);
        assert.deepEqual(await coveredCards(page), [], `card text under artwork at ${width}`);
        if (width !== 390) continue;

        await checkStructure(page, state);
        await page.screenshot({ path: join(output, 'page-mobile.png'), fullPage: true });
    }
}

/** A profile without packages, activity and setup shows neither their sections nor their links. */
async function checkEmptySections(context, base, state) {
    const page = await context.newPage();
    const kept = state.nodes.filter(node => ['domain', 'project'].includes(node.kind));
    const ids = new Set(kept.map(node => node.id));
    const { sections, interests, learning, activity, ...rest } = state;
    await page.route('**/profile-state.json', route => route.fulfill({ json: {
        ...rest, schema_version: 3, stats: {}, nodes: kept, packages: [], release_lines: {},
        presentation: { publication_layout: state.presentation?.publication_layout },
        edges: state.edges.filter(edge => ids.has(edge.from) && ids.has(edge.to)),
    } }));
    // Changes of recorded days would fill the activity section.
    await page.route('**/history.jsonl', route => route.fulfill({ body: '' }));
    await page.goto(base);
    await page.waitForSelector('.dock:not([inert])');

    assert.deepEqual(await page.locator('#sections a:not([hidden])').evaluateAll(links =>
        links.map(link => link.getAttribute('href'))), ['#stage', '#projects']);
    for (const id of ['packages', 'activity', 'setup']) assert.equal(await page.locator(`#${id}`).isVisible(), false);
    await page.close();
}

/**
 * Check the sections below the field, the history replay and addresses of entries.
 * @param {{browser: import('playwright').Browser, base: string, output: string}} options
 * Browser, site and output directory.
 * @returns {Promise<{sections: string[], libraries: number, history: boolean}>} What the page offered.
 */
export async function runPageChecks({ browser, base, output }) {
    const context = await browser.newContext({
        viewport: { width: 1440, height: 900 }, colorScheme: 'dark', reducedMotion: 'reduce',
    });

    try {
        const errors = await watchContext(context);
        // The system clipboard is shared, so another program could replace the text before it is compared.
        await context.addInitScript(() => Object.defineProperty(navigator, 'clipboard', {
            value: { writeText: async text => { globalThis.copied = text; } },
        }));
        const state = await readState(context, base);
        const page = await openSample(context, base, state);

        const sections = await checkNavigation(page);
        await checkStructure(page, state);
        await checkStability(context, base);
        await checkReadme(page, state);
        await checkProjects(page, state);
        const libraries = await checkBuilder(page);
        await checkReleaseLines(page);
        await checkActivity(page, state);
        await checkSetup(page, state);
        await checkHistory(page);
        await Promise.all(['no-preference', 'reduce'].map(motion => checkReplay(browser, base, motion)));
        await checkArtwork(page);
        await checkAddress(context, base, state);
        await checkEmptySections(context, base, state);
        await checkWidths(page, state, output);
        assert.deepEqual(errors, []);

        return { sections, libraries, history: true };
    } finally {
        await context.close();
    }
}
