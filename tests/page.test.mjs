import assert from 'node:assert/strict';
import test from 'node:test';
import { Scene } from '../runtime/scene.js';
import { browserHarness } from './support/page-harness.mjs';

const HASHES = ['1111111111111111', '2222222222222222'];

/** One personal and one organization project. The organization has a name that must not act as a command. */
function profileState(overrides = {}) {
    return {
        schema_version: 3, profile: { variant: 'personal', username: 'owner' }, stats: {}, mode: 'live',
        semantic_hash: 'aaaaaaaaaaaaaaaa', generated_at: '2026-01-03T00:00:00Z', edges: [],
        canvas: { width: 100, height: 100 },
        nodes: [
            { id: 'domain:owner', kind: 'domain', domain: 'owner', label: 'owner', x: 1, y: 1 },
            { id: 'domain:all', kind: 'domain', domain: 'all', scope: 'organization', label: 'all', x: 2, y: 1 },
            { id: 'project:tool', kind: 'project', domain: 'owner', label: 'Tool', x: 1, y: 2,
                visibility: 'public', url: 'https://github.com/owner/tool' },
            { id: 'project:kit', kind: 'project', domain: 'all', label: 'Kit', x: 2, y: 2, visibility: 'public' },
        ],
        ...overrides,
    };
}

const archived = (hash, overrides) => profileState({ semantic_hash: hash, generated_at: null, ...overrides });

/** A page with a published state and two earlier ones. Answers can be held back by their path. */
async function pageHarness({ states = HASHES.map(hash => archived(hash)), index, held = new Map() } = {}) {
    const harness = await browserHarness();
    const paths = [];
    const files = new Map(states.map((state, position) => [`./history/${HASHES[position]}.json`, state]));
    files.set('./history/index.json', index ?? {
        schema_version: 3,
        states: HASHES.map((hash, day) =>
            ({ hash, file: `${hash}.json`, generated_at: `2026-01-0${day + 1}T00:00:00Z` })).reverse(),
    });
    harness.context.fetch = async path => {
        paths.push(path);
        await held.get(path)?.promise;

        return { ok: files.has(path), status: 404, json: async () => files.get(path) };
    };
    harness.show(profileState());
    await harness.evaluate('loadHistory()');
    const range = harness.elements.get('#time #history-range');

    return {
        ...harness, files, paths, range, app: harness.evaluate('app'),
        toast: () => harness.elements.get('#toast').textContent,
        move(position) {
            range.value = position;

            return harness.handlers.get('#time #history-range:input')();
        },
    };
}

test('the slider lists earlier states first and ends at the published one', async () => {
    const { app, range } = await pageHarness();

    assert.deepEqual([...app.playback.choices].map(choice => choice.value), [...HASHES, '']);
    assert.equal(range.max, 2);
    assert.equal(range['aria-valuetext'], 'Latest, 2026-01-03');
});

test('without earlier states the history controls stay hidden', async () => {
    const { app, elements } = await pageHarness({ index: { schema_version: 3, states: [] } });

    assert.equal(app.playback.last, 0);
    assert.equal(elements.get('#time').hidden, true);
});

test('an earlier state replaces the field and the way back restores the published one', async () => {
    const { app, move, elements, handlers } = await pageHarness();

    await move(0);

    assert.equal(app.state.semantic_hash, HASHES[0]);
    assert.equal(app.published.semantic_hash, 'aaaaaaaaaaaaaaaa');
    assert.equal(elements.get('#archive').hidden, false);
    assert.equal(elements.get('#archive-label').textContent, 'Viewing 1 Jan 2026');
    assert.equal(app.scene.hold, true);

    await handlers.get('#archive-close:click')();

    assert.equal(app.state.semantic_hash, 'aaaaaaaaaaaaaaaa');
    assert.equal(elements.get('#archive').hidden, true);
    assert.equal(app.scene.hold, false);
});

test('an answer that arrives late cannot replace the newest choice', async () => {
    const held = new Map(HASHES.map(hash => [`./history/${hash}.json`, Promise.withResolvers()]));
    const { app, move } = await pageHarness({ held });

    const moves = [move(0), move(1)];
    held.get(`./history/${HASHES[1]}.json`).resolve();
    await moves[1];
    held.get(`./history/${HASHES[0]}.json`).resolve();
    await moves[0];

    assert.equal(app.state.semantic_hash, HASHES[1]);
    assert.equal(app.archive, HASHES[1]);
});

test('a state that was read once is not requested again', async () => {
    const { move, paths } = await pageHarness();

    for (const position of [0, 1, 0]) await move(position);

    assert.equal(paths.filter(path => path.includes(HASHES[0])).length, 1);
});

for (const [name, state] of [
    ['a different identity', archived('ffffffffffffffff')],
    ['another schema than its entry', archived(HASHES[0], { schema_version: 4 })],
    ['a malformed stack', archived(HASHES[0], { nodes: [{ id: 'a', label: 'A', x: 1, y: 1, display_stack: 0 }] })],
    ['a malformed surface label', archived(HASHES[0],
        { nodes: [{ id: 'a', label: 'A', x: 1, y: 1, surface_label: 42 }] })],
    ['a malformed summary', archived(HASHES[0], { nodes: [{ id: 'a', label: 'A', x: 1, y: 1, summary: {} }] })],
    ['a malformed learning note', archived(HASHES[0], { presentation: { learning_note: {} } })],
    ['malformed hardware', archived(HASHES[0], { presentation: { hardware: [null] } })],
    ['a malformed main stack', archived(HASHES[0], { presentation: { main_stack: {} } })],
    ['a malformed membership', archived(HASHES[0], { learning: [null] })],
    ['malformed interests', archived(HASHES[0], { interests: {} })],
    ['a malformed icon', archived(HASHES[0], { icons: { broken: { radius: 10 } } })],
]) {
    test(`an archive with ${name} leaves the page and its details as they are`, async () => {
        const { app, move, range, evaluate, toast } = await pageHarness({ states: [state] });
        evaluate('openEntry')('project:tool');

        await move(0);

        assert.equal(app.state.semantic_hash, 'aaaaaaaaaaaaaaaa');
        assert.equal(app.detailsOpen, true);
        assert.equal(range.value, 2);
        assert.equal(toast(), 'This earlier state could not be loaded');
    });
}

for (const schema of [undefined, '4', 2, 5]) {
    test(`an index of schema 4 rejects an entry with schema ${schema}`, async () => {
        const { app } = await pageHarness({
            index: { schema_version: 4, states: [{ hash: HASHES[0], file: `${HASHES[0]}.json`,
                state_schema: schema }] },
        });

        assert.equal(app.playback.choices.length, 0);
    });
}

test('uppercase producer hashes select the lowercase file', async () => {
    const hash = 'ABCDEF0123456789';
    const { app } = await pageHarness({
        index: { schema_version: 3, states: [{ hash, file: `${hash.toLowerCase()}.json` }] },
    });

    assert.equal(app.playback.choices[0].value, hash.toLowerCase());
});

test('details stay open for an entry that both states have and close for one that is gone', async () => {
    const states = [archived(HASHES[0]), archived(HASHES[1], { nodes: profileState().nodes.slice(0, 2) })];
    const { app, move, evaluate, elements } = await pageHarness({ states });
    evaluate('openEntry')('project:tool');

    await move(0);

    assert.equal(app.detailsOpen, true);
    assert.equal(elements.get('#detail-title').children.join(''), 'Tool');

    await move(1);

    assert.equal(app.detailsOpen, false);
    assert.equal(elements.get('#detail-link').href, undefined);
});

test('a project without artwork in an earlier state gets the one that it has today', async () => {
    const { evaluate, show } = await pageHarness();
    const icons = { mark: { radius: 10, name: 'today' } };
    evaluate('app').published = { nodes: [{ id: 'project:tool', icon: 'mark' }, { id: 'x', icon: 'mark' }], icons };

    const state = evaluate('withPresentArtwork')({
        icons: { old: {} }, nodes: [{ id: 'project:tool', icon: null }, { id: 'project:kit', icon: 'old' }],
    });

    assert.deepEqual([...state.nodes].map(node => node.icon), ['mark', 'old']);
    assert.deepEqual(Object.keys(state.icons).sort(), ['mark', 'old']);
    assert.equal(typeof show, 'function');
});

test('the replay runs from the first to the published state', async () => {
    const { app, context, handlers } = await pageHarness();
    const seen = [];
    const { show } = app.playback;
    app.playback.show = (choice, state) => {
        seen.push(choice.value);
        show(choice, state);
    };
    const { setTimeout } = globalThis;
    globalThis.setTimeout = run => queueMicrotask(run);

    try {
        await handlers.get('#time #replay-button:click')();
        while (app.playback.run) await new Promise(resolve => setImmediate(resolve));
    } finally {
        globalThis.setTimeout = setTimeout;
    }

    assert.deepEqual(seen, [...HASHES, '']);
    assert.equal(app.archive, '');
    assert.ok(context);
});

test('a chosen theme stays when the system changes', async () => {
    const harness = await browserHarness();
    harness.show(profileState());
    const { dataset } = harness.context.document.documentElement;
    dataset.theme = 'dark';
    const system = harness.handlers.get('(prefers-color-scheme: light):change');

    system();
    const followed = dataset.theme;
    dataset.theme = 'light';
    harness.handlers.get('#theme-button:click')();
    dataset.theme = 'light';
    system();

    assert.equal(followed, 'dark');
    assert.equal(harness.stored.get('sourcefield-theme'), 'dark');
    assert.equal(dataset.theme, 'light');
});

for (const [name, archive, shown] of [
    ['replaces the shown one', '', 'bbbbbbbbbbbbbbbb'], ['leaves an earlier state alone', 'x', 'aaaaaaaaaaaaaaaa'],
]) {
    test(`a newer publication ${name}`, async () => {
        const { app, context, evaluate, elements } = await pageHarness();
        const newer = profileState({ semantic_hash: 'bbbbbbbbbbbbbbbb', generated_at: '2026-01-04T00:00:00Z' });
        const { fetch } = context;
        context.fetch = async path => path.includes('profile-state') ? { ok: true, json: async () => newer } :
            fetch(path);
        evaluate('openEntry')('project:tool');
        app.archive = archive;

        await evaluate('refresh()');

        assert.equal(app.published.semantic_hash, 'bbbbbbbbbbbbbbbb');
        assert.equal(app.state.semantic_hash, shown);
        assert.equal(app.detailsOpen, true);
        assert.equal(elements.get('#status-text').textContent, 'Live');
        assert.equal(app.playback.choices.at(-1).date, '2026-01-04');
    });
}

test('a failed check keeps the shown state and says so', async () => {
    const { app, context, evaluate, elements } = await pageHarness();
    context.fetch = async () => { throw new Error('offline'); };

    await evaluate('refresh()');

    assert.equal(elements.get('#status-text').textContent, 'Offline');
    assert.equal(app.state.semantic_hash, 'aaaaaaaaaaaaaaaa');
});

for (const variant of ['personal', 'organization']) {
    test(`identity of a ${variant} profile comes from the state`, async () => {
        const { context, elements, show, evaluate } = await browserHarness();
        const organization = variant === 'organization';
        show(profileState({
            profile: {
                variant, username: 'independent-person', organization: 'independent-labs',
                source_url: 'https://github.com/independent-labs/.github',
                maintainer: { username: 'maintainer', role: 'Core maintainer', url: 'https://github.com/maintainer' },
            },
        }));
        const handle = organization ? 'independent-labs' : 'independent-person';
        const links = elements.get('#footer-links').children.map(link => link.attributes.href);

        assert.equal(context.document.documentElement.dataset.profileVariant, variant);
        assert.equal(context.document.title, `SOURCEFIELD / ${handle}`);
        assert.equal(elements.get('.identity .handle').textContent, handle);
        assert.equal(elements.get('#github-link').href, `https://github.com/${handle}`);
        assert.ok(links.includes('https://github.com/independent-labs/.github'));
        assert.equal(links.some(link => link === 'https://github.com/maintainer'), organization);
        assert.ok(evaluate('app').setup.view);
    });
}

test('headline numbers leave out what the state does not know', async () => {
    const { elements, show } = await browserHarness();
    const read = () => elements.get('#figures').children.map(item => item.children.map(part => part.textContent));
    show(profileState({ stats: { package_count: 3, contribution_total: null } }));

    assert.deepEqual(read(), [['Projects', '2'], ['Packages', '3']]);
});

for (const [name, stats, expected] of [
    ['a partial download total', { package_count: 2, package_downloads: null }, [['Projects', '2'], ['Packages', '2']]],
    ['contributions of a person', { contribution_total: 40 }, [['Projects', '2']]],
]) {
    test(`an organization shows no ${name}`, async () => {
        const { elements, show } = await browserHarness();
        const nodes = profileState().nodes.map(node =>
            node.kind === 'domain' ? { ...node, scope: 'organization' } : node);
        show(profileState({ profile: { variant: 'organization', organization: 'all' }, nodes, stats }));

        assert.deepEqual(elements.get('#figures').children.map(item => item.children.map(part => part.textContent)),
            expected);
    });
}

test('a mixed index admits an older state only under its declared schema', async () => {
    const index = schema => ({
        schema_version: 4, states: [{ hash: HASHES[0], file: `${HASHES[0]}.json`, state_schema: schema }],
    });
    const older = await pageHarness({ index: index(3) });
    const claimed = await pageHarness({ index: index(4) });

    await older.move(0);
    await claimed.move(0);

    assert.equal(older.app.state.semantic_hash, HASHES[0]);
    assert.equal(claimed.app.state.semantic_hash, 'aaaaaaaaaaaaaaaa');
});

test('a position outside the slider requests nothing', async () => {
    const { app, move, paths } = await pageHarness();
    const before = paths.length;

    await move(99);

    assert.equal(paths.length, before);
    assert.equal(app.state.semantic_hash, 'aaaaaaaaaaaaaaaa');
});

for (const icon of ['chip', 'laptop', 'server', undefined, 'moon', '', null]) {
    test(`hardware with the symbol ${icon}`, async () => {
        const { evaluate } = await browserHarness();
        const presentation = { hardware: [{ label: 'Machine', detail: 'Details',
            ...(icon !== undefined && { icon }) }] };
        const validate = () => evaluate('validateState')(profileState({ presentation }));

        if (['chip', 'laptop', 'server', undefined].includes(icon)) assert.doesNotThrow(validate);
        else assert.throws(validate, /presentation/);
    });
}

test('a package without a place of its own leads to its project', async () => {
    const { evaluate, show } = await browserHarness();
    const names = Array.from({ length: 60 }, (_, index) => `kit-${index}`);
    const rows = names.map(name => ({
        label: name, name, group: '', selector: 'latest', version: '1.0.0', status: 'live', verified: false,
        deprecated: false, url: `https://www.npmjs.com/package/${name}/v/1.0.0`,
    }));
    show(profileState({
        schema_version: 4, canvas: { width: 1800, height: 9000 }, stats: { package_count: 60 },
        sections: [{ id: 'kit', project: 'kit', domain: 'all', label: 'Kit', provider: 'npm', layout: 'compact',
            count: 60, rows }],
    }));

    evaluate('openEntry')('package:npm:kit-59');

    assert.equal(evaluate('app').scene.view.focus, 'project:kit');
    assert.equal(evaluate('app').detailsOpen, true);
});

test('a second click on an owner shows everything again', async () => {
    const { elements, evaluate, show } = await browserHarness();
    show(profileState());
    const app = evaluate('app');
    const buttons = elements.get('#owners').children;
    const seen = [];

    for (let click = 0; click < 2; click++) {
        buttons[1].listeners.click();
        seen.push(app.domain, app.scene.view.domain, buttons[1].attributes['aria-pressed'], buttons[1].title);
    }

    assert.deepEqual(seen, ['all', 'all', 'true', 'Show all owners', null, null, 'false', 'Show only all']);
    assert.equal(elements.get('#project-owners').children.length, 2);
});

test('an owner that the next state does not have is no filter any more', async () => {
    const { evaluate, show } = await browserHarness();
    show(profileState());
    evaluate('filterOwner')('all');

    show(profileState({ nodes: profileState().nodes.filter(node => node.domain === 'owner') }));

    assert.equal(evaluate('app').domain, null);
});

test('opening an entry of another owner removes the filter', async () => {
    const { evaluate, show } = await browserHarness();
    show(profileState());
    evaluate('filterOwner')('all');

    evaluate('openEntry')('project:tool');

    assert.equal(evaluate('app').domain, null);
    assert.equal(evaluate('app').scene.view.focus, 'project:tool');
});

test('details lead back through the entries that were opened before', async () => {
    const { elements, evaluate, handlers, show } = await browserHarness();
    show(profileState());
    const title = () => elements.get('#detail-title').children.join('');
    const back = elements.get('#detail-back');

    evaluate('openEntry')('project:tool');
    const first = back.hidden;
    evaluate('openEntry')('project:kit');

    assert.deepEqual([first, back.hidden, title()], [true, false, 'Kit']);

    handlers.get('#detail-back:click')();

    assert.deepEqual([back.hidden, title()], [true, 'Tool']);
    assert.equal(elements.get('#detail-link').href, 'https://github.com/owner/tool');
});

test('a technology leads to its official site', async () => {
    const { elements, evaluate, show } = await browserHarness();
    const state = profileState();
    state.nodes.push({ id: 'technology:cpp', kind: 'technology', label: 'C++', tags: ['language'], x: 3, y: 3,
        url: 'https://en.cppreference.com/w/cpp' });
    show(state);

    evaluate('openEntry')('technology:cpp');

    assert.equal(elements.get('#detail-link').href, 'https://en.cppreference.com/w/cpp');
    assert.equal(elements.get('#detail-link-label').textContent, 'Open website');
});

/** A profile whose tool uses one repository of the same owner. */
function repositoryState(change = {}, edge = {}) {
    const state = profileState();
    state.nodes.push({ id: 'repository:lint', kind: 'repository', domain: 'owner', label: 'lint', x: 3, y: 3,
        summary: 'Checks files', visibility: 'public', url: 'https://github.com/owner/lint',
        image: { name: 'ghcr.io/owner/lint', version: '1.4.0' }, ...change });
    state.edges.push({ from: 'project:tool', to: 'repository:lint', kind: 'uses', weight: .12, ...edge });

    return state;
}

test('a repository leads to GitHub, its container image and the projects that use it', async () => {
    const { elements, evaluate, show } = await browserHarness();
    const texts = item => typeof item === 'string' ? [item] :
        [item.textContent, ...(item.children ?? item.childNodes ?? []).flatMap(texts)];
    show(repositoryState());

    evaluate('openEntry')('repository:lint');

    const content = elements.get('#detail-content').children.flatMap(texts).filter(Boolean).join(' ');
    assert.equal(elements.get('#detail-link').href, 'https://github.com/owner/lint');
    assert.equal(elements.get('#detail-link-label').textContent, 'Open on GitHub');
    assert.match(content, /docker pull ghcr\.io\/owner\/lint:1\.4\.0/);
    assert.match(content, /Used by/);
    assert.match(content, /Tool/);
    assert.equal(evaluate('app').scene.view.focus, 'repository:lint');
});

test('the browser rejects repositories that are not what they claim', async () => {
    const { evaluate } = await browserHarness();
    const validate = (...changes) => () => evaluate('validateState')(repositoryState(...changes));

    for (const change of [{}, { image: undefined }, { image: { name: 'ghcr.io/owner/lint' } },
        { image: { name: 'ghcr.io/owner/group/lint', version: 'v2.0.0' } }]) {
        assert.doesNotThrow(validate(change), JSON.stringify(change));
    }

    for (const change of [{ url: 'https://example.org/owner/lint' }, { url: undefined }, { url: 'https://github.com/a/b/c' },
        { visibility: 'private-abstract' }, { image: null }, { image: 'ghcr.io/owner/lint' }, { image: { name: 'owner/lint' } },
        { image: { name: 'ghcr.io/lint' } }, { image: { name: 'ghcr.io/owner/lint:latest' } },
        { image: { name: 'ghcr.io/owner/lint', version: 'latest; rm' } },
        { image: { name: 'ghcr.io/owner/lint', size: 1 } }, { kind: 'project' }]) {
        assert.throws(validate(change), /Invalid node/, JSON.stringify(change));
    }

    assert.throws(validate({}, { from: 'domain:owner' }), /Invalid edge/);
    assert.throws(validate({}, { to: 'project:kit' }), /Invalid edge/);
});

test('a technology opens where the whole universe is shown, and otherwise in Capabilities', async () => {
    const { evaluate, handlers, show } = await browserHarness();
    const state = profileState();
    state.nodes.push({ id: 'technology:rust', kind: 'technology', label: 'Rust', tags: ['language'], x: 3, y: 3 });
    show(state);
    const { scene } = evaluate('app');

    for (const [clicks, form] of [[2, 'field'], [1, 'capabilities']]) {
        scene.set({ form: 'field', depth: 0, focus: null });
        for (let click = 0; click < clicks; click++) handlers.get('#farther-button:click')();
        evaluate('openEntry')('technology:rust');

        assert.equal(scene.view.form, form);
        evaluate('closeDetails')();
    }
});

test('the depth buttons say where they lead, and only those that lead somewhere are shown', async () => {
    const { elements, evaluate, show } = await browserHarness();
    show(profileState());
    const { scene } = evaluate('app');
    evaluate('updateControls')();
    const [farther, nearer, group] = ['#farther-button', '#nearer-button', '#depth'].map(id => elements.get(id));
    const seen = [];

    for (const [form, depth] of [['field', 0], ['field', 1], ['field', 2], ['systems', 2], ['capabilities', 2]]) {
        scene.set({ form, depth });
        evaluate('updateControls')();
        seen.push(group.hidden ? null : [farther.hidden ? null : farther.title, nearer.hidden ? null : nearer.title]);
    }

    assert.deepEqual(seen, [
        ['Zoom out to the galaxies', null], ['Zoom out to the whole universe', 'Zoom in to the main view'],
        [null, 'Zoom in to the galaxies'], null, [null, 'Zoom in to the main view'],
    ]);
});

test('closed details give up their link and return the focus once', async () => {
    const { elements, evaluate, show } = await browserHarness();
    show(profileState());
    let focused = 0;
    evaluate('document').activeElement = { isConnected: true, focus() { focused++; } };

    evaluate('openEntry')('project:tool');
    evaluate('openEntry')('project:kit');
    evaluate('closeDetails()');
    evaluate('closeDetails()');

    assert.equal(focused, 1);
    assert.equal(elements.get('#detail-link').href, undefined);
    assert.deepEqual(elements.get('#detail-content').children, []);
});

test('a control that is gone gets no focus back', async () => {
    const { context, evaluate, show } = await browserHarness();
    show(profileState());
    let focused = 0;
    context.document.querySelector('button[data-form="field"]').focus = () => { focused++; };
    context.document.activeElement = { isConnected: false, focus() { throw new Error('detached'); } };

    evaluate('openEntry')('project:tool');
    evaluate('closeDetails()');

    assert.equal(focused, 1);
});

test('an address opens its entry, and an unknown or malformed one opens nothing', async () => {
    const { context, evaluate, show } = await browserHarness();
    show(profileState());
    const app = evaluate('app');

    for (const hash of ['', '#projects', '#/project:none', '#/%']) {
        context.location.hash = hash;
        evaluate('openAddress()');
        assert.equal(app.detailsOpen, false, hash);
    }

    context.location.hash = '#/project%3Atool';
    evaluate('openAddress()');

    assert.deepEqual([...app.trail], ['project:tool']);
});

test('a failed initial index read is retried even when the publication is unchanged', async () => {
    const { evaluate, files, paths, range } = await pageHarness({ index: {} });
    files.set('./profile-state.json', profileState());
    files.set('./history/index.json', { schema_version: 3, states: [] });

    await evaluate('refresh()');

    assert.equal(paths.filter(path => path.endsWith('index.json')).length, 2);
    assert.equal(range['aria-valuetext'], 'Latest, 2026-01-03');
});

test('a failed timeline read retains history and distinguishes it from the reachable profile', async () => {
    const { evaluate, elements, files, app, range } = await pageHarness();
    files.set('./profile-state.json', profileState({ generated_at: '2026-01-04T00:00:00Z' }));
    files.get('./history/index.json').timeline = 'timeline.json';

    await evaluate('checkNow()');

    assert.equal(app.online, true);
    assert.equal(app.playback.last, 2);
    assert.match(elements.get('#status-result').textContent, /history/i);
    assert.equal(range['aria-valuetext'], 'Latest, 2026-01-04');
});

test('a timeline retry with the same profile succeeds once and ends the retries', async () => {
    const { evaluate, files, paths, app } = await pageHarness();
    files.set('./profile-state.json', profileState({ generated_at: '2026-01-04T00:00:00Z' }));
    files.get('./history/index.json').timeline = 'timeline.json';
    await evaluate('refresh()');
    const timeline = { schema_version: 1, dates: ['2026-01-01'], series: [], changes: [] };
    files.set('./history/timeline.json', timeline);

    await evaluate('refresh()');
    await evaluate('refresh()');

    assert.equal(app.timeline, timeline);
    assert.equal(paths.filter(path => path.endsWith('timeline.json')).length, 2);
});

test('a removed selection restores the latest state, banner and slider together', async () => {
    const { evaluate, move, files, app, elements, range } = await pageHarness();
    await move(0);
    files.get('./history/index.json').states.pop();

    await evaluate('loadHistory()');

    assert.equal(app.archive, '');
    assert.equal(app.state, app.published);
    assert.equal(app.scene.hold, false);
    assert.equal(elements.get('#archive').hidden, true);
    assert.equal(range.value, app.playback.last);
});

test('a retained selection follows its new position when an earlier snapshot is dropped', async () => {
    const { evaluate, move, files, app, range } = await pageHarness();
    await move(1);
    files.get('./history/index.json').states.pop();

    await evaluate('loadHistory()');

    assert.equal(app.archive, HASHES[1]);
    assert.equal(app.state.semantic_hash, HASHES[1]);
    assert.equal(range.value, 0);
});

test('an in-flight snapshot cannot overwrite the selection of a replacement index', async () => {
    const delayed = Promise.withResolvers();
    const held = new Map([[`./history/${HASHES[0]}.json`, delayed]]);
    const { evaluate, move, files, app, range } = await pageHarness({ held });
    const selection = move(0);
    files.get('./history/index.json').states.pop();

    await evaluate('loadHistory()');
    delayed.resolve();
    await selection;

    assert.equal(app.archive, '');
    assert.equal(app.state, app.published);
    assert.equal(app.playback.index, app.playback.last);
    assert.equal(range.value, app.playback.last);
});

test('a late history response cannot roll back a newer index', async () => {
    const { evaluate, context, files, app } = await pageHarness();
    const delayed = Promise.withResolvers();
    const { fetch } = context;
    context.fetch = () => delayed.promise;
    const pending = evaluate('loadHistory()');
    context.fetch = fetch;
    files.get('./history/index.json').states.pop();

    await evaluate('loadHistory()');
    delayed.resolve({ ok: true, json: async () => ({ schema_version: 3, states: [] }) });
    await pending;

    assert.equal(app.playback.last, 1);
    assert.equal(app.playback.choices[0].value, HASHES[1]);
});

test('the replay curve carries the last known total through days without counters', async () => {
    const { app, elements } = await pageHarness();
    const timeline = {
        dates: ['2026-01-01', '2026-01-02', '2026-01-03'],
        series: [{ provider: 'nuget', kind: 'downloads', period: 'lifetime', values: [100, null, 110] }],
    };

    app.playback.drawCurve(timeline);

    const [, line] = elements.get('#time #history-curve').children;
    assert.equal(line.attributes.points, '0.00,16.2 50.00,16.2 100.00,4.0');
});

test('drawing a long replay compares dates in linear time', async () => {
    const { app } = await pageHarness();
    const dates = Array.from({ length: 5000 }, (_, i) => new Date(i * 864e5).toISOString().slice(0, 10));
    const timeline = {
        dates, series: [{ provider: 'nuget', kind: 'downloads', period: 'lifetime', values: dates.map((_, i) => i) }],
    };

    // Count comparisons rather than wall time, which varies between runners.
    let comparisons = 0;
    app.playback.choices = dates.map(date => ({ date: { valueOf() {
        comparisons += 1;

        return date;
    } } }));

    app.playback.drawCurve(timeline);

    assert.ok(comparisons > 0 && comparisons <= dates.length * 3);
});

test('a day remapped to a different archive cannot keep the old field', async () => {
    const { app, move, files, evaluate, range } = await pageHarness();
    files.get('./history/index.json').timeline = 'timeline.json';
    files.set('./history/timeline.json', { schema_version: 1, dates: ['2026-01-01'], series: [], changes: [] });
    await evaluate('loadHistory()');
    await move(0);
    files.get('./history/index.json').states.pop();

    await evaluate('loadHistory()');

    assert.equal(app.state, app.published);
    assert.equal(app.archive, '');
    assert.equal(range.value, app.playback.last);
});

test('recent changes use new publication artwork while the field still shows an archive', async () => {
    const { app, files, evaluate, move } = await pageHarness();
    await move(0);
    const archivedScene = Object.create(Scene.prototype);
    app.scene.artwork = archivedScene.artwork.bind(archivedScene);
    app.scene.entryColor = archivedScene.entryColor.bind(archivedScene);
    const accent = { dark: '#123456', light: '#654321' };
    const next = profileState({
        generated_at: '2026-01-04T00:00:00Z', icons: { fresh: { radius: 32, accent, elements: [] } },
    });

    next.nodes[2].icon = 'fresh';
    files.set('./profile-state.json', next);

    await evaluate('refresh()');
    const activity = app.activity.view;
    const project = activity.publishedModel.byId.get('project:tool');

    assert.equal(app.archive, HASHES[0]);
    assert.equal(activity.artwork(project).attributes.viewBox, '-48 -48 96 96');
    assert.equal(activity.color(project), accent.dark);
    assert.equal(app.projects.view.artwork(project).attributes.viewBox, '-70 -70 140 140');
});
