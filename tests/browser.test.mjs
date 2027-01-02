import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import test from 'node:test';
import { RecordedHistory } from '../runtime/history.js';
import * as field from './integration/field.mjs';
import { browserHarness } from './support/page-harness.mjs';

test('one project occupies a full turn between successive connection ports', () => {
    const angles = [-123.5];

    const gaps = field.measurePortGaps(angles);

    assert.deepEqual(gaps, [360]);
});

test('multiple ports retain the closing gap across the angular seam', () => {
    const angles = [-130, -40, 50, 140];

    const gaps = field.measurePortGaps(angles);

    assert.deepEqual(gaps, [90, 90, 90, 90]);
});

test('an overlapping port cannot masquerade as a complete turn', () => {
    const angles = [20, 20];

    const measure = () => field.measurePortGaps(angles);

    assert.throws(measure, /Uneven private connection spacing/);
});

test('reduced motion overrides resume and unsafe public links are rejected', async () => {
    const harness = await browserHarness();

    harness.evaluate('app.scene.setMotion({ running: true, reduced: true }); updateMotionButton()');

    assert.equal(harness.evaluate('app.scene.running'), false);
    assert.equal(harness.evaluate("safePublicUrl('https://www.nuget.org/packages/example')"), true);
    assert.equal(harness.evaluate("safePublicUrl('javascript:alert(1)')"), false);
    assert.equal(harness.evaluate("safePublicUrl('https://user:password@example.com')"), false);
});

test('snapshot validation rejects corrupt geometry before active-state mutation', async () => {
    const harness = await browserHarness();
    harness.evaluate(`globalThis.validSnapshot = {
        nodes: [{id:'project:sample',label:'Sample',x:10,y:20}], edges: [],
        schema_version:3, canvas: {width:1800,height:1680}, profile: {variant:"personal"}, stats: {}, mode:'preview',
        semantic_hash:'0123456789abcdef'
    }`);

    const valid = harness.evaluate('validateState(validSnapshot).nodes.length');

    assert.equal(valid, 1);
    assert.throws(() => harness.evaluate('validateState({...validSnapshot, canvas:{width:NaN,height:1680}})'));
    assert.throws(() => harness.evaluate(
        'validateState({...validSnapshot, nodes:[...validSnapshot.nodes,...validSnapshot.nodes]})'));
    assert.throws(() => harness.evaluate(
        "validateState({...validSnapshot, edges:[{from:'missing',to:'project:sample',weight:1}]})"));
    assert.equal(harness.evaluate('app.state'), null);
});

for (const reducedMotion of [false,true]) {
    test(`keyboard pause respects reduced motion: ${reducedMotion}`, async () => {
        const harness = await browserHarness({reducedMotion});
        const event = {key:' ',code:'Space',target:harness.elements.get('body'),preventDefault() {}};

        harness.handlers.get('window:keydown')(event);

        assert.equal(harness.evaluate('app.scene.running'), false);
        assert.equal(harness.evaluate('app.userPaused'), !reducedMotion);
    });
}

test('organization state rejects personal data before display', async () => {
    const harness = await browserHarness();
    harness.evaluate(`globalThis.organization = {
        schema_version:3, profile:{variant:'organization'}, stats:{}, mode:'preview',
        semantic_hash:'0123456789abcdef', canvas:{width:100,height:100},
        nodes:[{id:'domain:sample',kind:'domain',scope:'organization',label:'Sample',x:50,y:50}], edges:[]
    }`);

    const valid = harness.evaluate('validateState(organization).profile.variant');
    const privateHardware = () => harness.evaluate('validateState({...organization,presentation:{hardware:[{label:"Private"}]}})');
    const privateMetrics = () => harness.evaluate('validateState({...organization,stats:{private_repository_count:0}})');
    const legacy = () => harness.evaluate('validateState({...organization,schema_version:2})');

    assert.equal(valid, 'organization');
    assert.throws(privateHardware, /personal content/);
    assert.throws(privateMetrics, /personal content/);
    assert.throws(legacy, /Invalid state/);
});

test('organization state permits approved high-level private organization projects', async () => {
    const harness = await browserHarness();
    harness.evaluate(`globalThis.organization = {
        schema_version:3,profile:{variant:'organization'},stats:{},mode:'preview',semantic_hash:'0123456789abcdef',
        canvas:{width:100,height:100},edges:[],nodes:[
            {id:'domain:example',kind:'domain',scope:'organization',domain:'example',label:'Example',x:10,y:20},
            {id:'project:example:private',kind:'project',scope:'private',domain:'example',visibility:'private',label:'Approved project',x:30,y:40}]
    }`);

    const count = harness.evaluate('validateState(organization).nodes.length');

    assert.equal(count,2);
});

const recorded = JSON.parse(await readFile(new URL('./fixtures/history.json', import.meta.url), 'utf8'));

/** Entries of a state file without its null fields, which the history file leaves out. */
function withoutNulls(state) {
    const strip = value => value && typeof value === 'object' && !Array.isArray(value) ?
        Object.fromEntries(Object.entries(value).filter(([, field]) => field !== null)) : value;

    return Object.fromEntries(Object.entries(state).filter(([, value]) => value !== null)
        .map(([name, value]) => [name, Array.isArray(value) ? value.map(strip) : strip(value)]));
}

test('every state and number returns from the file of the generator, in any order', () => {
    const history = new RecordedHistory(recorded.text);

    assert.equal(history.entries.length, recorded.states.length);

    for (const position of [0, 1, 2, 3, 1, 3, 0]) {
        assert.deepEqual(history.state(history.entries[position]), withoutNulls(recorded.states[position]));
    }

    assert.deepEqual(history.timeline, recorded.timeline);
    assert.deepEqual(history.entries.map(entry => entry.hash), recorded.states.map(state => state.semantic_hash));
});

for (const { name, text } of recorded.rejected) {
    test(`the history reader rejects: ${name}`, () => {
        assert.throws(() => {
            const history = new RecordedHistory(text);
            history.entries.forEach(entry => history.state(entry));
        });
    });
}

/** Two days of one package and one project, with a full state for the first day only. */
function dailyHistory() {
    const pack = { provider: 'nuget', id: 'Example' };

    return { schema_version: 1, dates: ['2026-09-05', '2026-09-06'], since: { nuget: { '2026-09-06': '2026-09-05' } },
        series: [{ ...pack, kind: 'downloads', period: 'lifetime', values: [1200, 1234] }],
        changes: [
            { date: '2026-09-05', kind: 'project-added', id: 'example', label: 'Example' },
            { ...pack, date: '2026-09-05', kind: 'package-added' },
            { ...pack, date: '2026-09-05', kind: 'baseline', channel: 'latest', to: '1.0.0' },
            { ...pack, date: '2026-09-06', kind: 'version', channel: 'latest', from: '1.0.0', to: '1.1.0' },
            { ...pack, date: '2026-09-06', kind: 'version', channel: '1', to: '1.1.0' },
        ] };
}

test('daily history offers every day with exact numbers and the nearest full state', async () => {
    const harness = await browserHarness();
    harness.context.timeline = dailyHistory();
    harness.context.entries = [{ hash: 'ABCDEF0123456789', generated_at: '2026-09-05T23:00:00Z' }];

    const choices = harness.evaluate('historyChoices(entries, validatedTimeline(timeline))');

    assert.deepEqual([...choices].map(choice => [choice.value, choice.caption()]), [
        ['2026-09-06', '2026-09-06 / NuGet 1,234 downloads / 1 updated / field from 2026-09-05'],
        ['2026-09-05', '2026-09-05 / NuGet 1,200 downloads / 2 added'],
    ]);
});

const timelines = JSON.parse(await readFile(new URL('./fixtures/timelines.json', import.meta.url), 'utf8'));

for (const { name, valid, timeline } of timelines) {
    test(`daily history ${valid ? 'accepts' : 'rejects'}: ${name}`, async () => {
        const harness = await browserHarness();
        harness.context.timeline = timeline;
        const parse = () => harness.evaluate('validatedTimeline(timeline)');

        if (valid) assert.equal(parse(), timeline);
        else assert.throws(parse);
    });
}

test('daily history finds the closest state on both sides and the last one of a day', async () => {
    const harness = await browserHarness();
    const days = ['2026-09-01', '2026-09-03', '2026-09-07', '2026-09-08'];
    harness.context.timeline = { dates: days, series: [], changes: [] };
    harness.context.entries = ['2026-09-08T20:00:00Z', '2026-09-08T06:00:00Z', '2026-09-02T00:00:00Z']
        .map(generated_at => ({ generated_at }));

    const choices = harness.evaluate('historyChoices(entries, timeline)');

    assert.deepEqual([...choices].map(({ value, entry }) => [value, entry.generated_at]), [
        ['2026-09-08', '2026-09-08T20:00:00Z'], ['2026-09-07', '2026-09-08T20:00:00Z'],
        ['2026-09-03', '2026-09-02T00:00:00Z'], ['2026-09-01', '2026-09-02T00:00:00Z'],
    ]);
});

test('shortcuts change the formation only when no control has the focus', async () => {
    // Arrange
    const harness = await browserHarness();
    const clicks = [];
    for (const form of ['field', 'systems', 'capabilities']) {
        harness.context.document.querySelector(`button[data-form="${form}"]`).click = () => clicks.push(form);
    }

    const press = (key, target = harness.elements.get('body'), modifiers = {}) =>
        harness.handlers.get('window:keydown')({ key, target, preventDefault() {}, ...modifiers });

    // Act
    for (const key of ['1', '2', '3']) press(key);
    press('2', { closest: () => null });
    press('2', undefined, { metaKey: true });
    press('+');
    press('f');

    // Assert
    assert.deepEqual(clicks, ['field', 'systems', 'capabilities']);
    assert.equal(harness.evaluate('app.scene.zoom'), 1.25);
    assert.equal(harness.evaluate('app.scene.immersive'), true);
    press('Escape');
    assert.equal(harness.evaluate('app.scene.immersive'), false);
});

for (const layout of [undefined, 'legacy', 'compact', 'detailed']) {
    test(`publication layout accepts ${layout ?? 'legacy missing'}`, async () => {
        const harness = await browserHarness();
        harness.context.layout = layout;

        const state = harness.evaluate(`validateState({
            schema_version:3, semantic_hash:'0123456789abcdef',mode:'preview',stats:{},
            profile:{variant:'personal'},canvas:{width:1800,height:1680},edges:[],
            presentation:{publication_layout:layout},
            nodes:[{id:'domain:personal',kind:'domain',label:'Personal',x:10,y:10,radius:55,
                icon:'builtin:sourcefield'}]
        })`);

        assert.equal(state.nodes[0].radius, 55);
    });
}

for (const layout of [null, '', 'expanded', true, 1, {}]) {
    test(`publication layout rejects ${JSON.stringify(layout)}`, async () => {
        const harness = await browserHarness();
        harness.context.layout = layout;

        assert.throws(() => harness.evaluate(`validateState({
            schema_version:3, semantic_hash:'0123456789abcdef',mode:'preview',stats:{},
            profile:{variant:'personal'},canvas:{width:1800,height:1680},edges:[],
            presentation:{publication_layout:layout},nodes:[]
        })`), /Invalid snapshot presentation/);
    });
}

/** One detached observation with the same spelling under two independent selectors. */
function publicationState() {
    const row = {
        label: 'Toolkit', name: '@kit/core', group: 'Base', selector: 'latest', version: '2.0.0',
        url: 'https://www.npmjs.com/package/@kit/core/v/2.0.0', status: 'live', verified: true, deprecated: false,
    };

    return {
        schema_version: 4, profile: { variant: 'personal', username: 'owner' },
        stats: { package_count: 1 }, mode: 'live',
        semantic_hash: '0123456789abcdef', canvas: { width: 1800, height: 1680 }, edges: [],
        nodes: [{ id: 'domain:one', domain: 'one', kind: 'domain', label: 'One', x: 10, y: 10 }],
        sections: [{
            id: 'kit', domain: 'one', label: 'Kit', provider: 'npm', layout: 'grouped', count: 1,
            rows: [row, { ...row, selector: 'next', version: '3.0.0-rc.1', status: 'fallback',
                url: 'https://www.npmjs.com/package/@kit/core/v/3.0.0-rc.1', deprecated: true }],
        }],
    };
}

for (const [provider, length, expected] of [
    ['homebrew', 256, true],
    ['homebrew', 257, false],
    ['github-releases', 129, false],
]) {
    test(`release token limit for ${provider} at ${length} bytes`, async () => {
        // Arrange
        const harness = await browserHarness();
        const accepts = harness.evaluate('validPublicationRow');
        const version = 'a'.repeat(length);
        const row = {
            label: 'Example', name: 'formula/example', group: '', selector: version, version,
            url: provider === 'homebrew' ? 'https://formulae.brew.sh/formula/example'
                : `https://github.com/formula/example/releases/tag/${version}`,
            status: 'live', verified: false, deprecated: false,
        };

        // Act
        const accepted = accepts(provider, row);

        // Assert
        assert.equal(accepted, expected);
    });
}

test('published selections bind to the exact public URL for all providers', async () => {
    const harness = await browserHarness();
    const cases = JSON.parse(await readFile(new URL('./support/provider-links.json', import.meta.url), 'utf8'));
    const matches = harness.evaluate('validDestination');

    for (const { provider, name, version, url } of cases) {
        // An empty URL alone would reject a malformed Go path without testing the name.
        const candidate = !url && provider === 'go-modules' ? `https://pkg.go.dev/${name}@${version}` : url;
        const accepted = matches(provider, name, version, candidate);

        assert.equal(accepted, url !== null, provider);
        if (!url) continue;

        for (const invalid of [url + '#', url + '?x', url.replace('https://', 'https://x@'),
            url.replace('https://', 'https://other.invalid/'), url + '/..', url.replace('https:', 'http:')]) {
            assert.equal(matches(provider, name, version, invalid), false, invalid);
        }
    }

    assert.equal(new Set(cases.filter(row => row.url).map(row => row.provider)).size, 18);
});

for (const [field, tamper] of [
    ['legacy schema', state => { state.schema_version = 3; }],
    ['unresolved layout', (_, section) => { section.layout = 'auto'; }],
    ['duplicate section', (state, section) => { state.sections.push(section); }],
    ['inflated count', (_, section) => { section.count = 2; }],
    ['counted selectors', state => { state.stats.package_count = 2; }],
    ['omitted linked package', state => { state.stats.package_count = 0; }],
    ['a partial download total', state => { state.stats.package_downloads = 0; }],
    ['duplicate ownership', (state, section) => { state.sections.push({ ...section, id: 'alias' }); }],
    ['empty heading', (_, section) => { section.rows = []; section.count = 0; }],
    ['unknown owner', (_, section) => { section.domain = 'outsider'; }],
    ['insufficient panel space', state => { state.canvas.height = 640; }],
    ['invalid label', (_, section) => { section.label = '\nKit'; }],
    ['excessive row count', (_, section) => { section.rows = Array(4097).fill(section.rows[0]); }],
    ['duplicate selector', (_, section) => { section.rows[1].selector = 'latest'; }],
    ['inconsistent group', (_, section) => { section.rows[1].group = 'Other'; }],
    ['unknown status', (_, section, row) => { row.status = 'other'; }],
    ['public URL on a plan', (_, section, row) => { row.status = 'planned'; }],
    ['version swap', (_, section, row) => { row.url = section.rows[1].url; }],
    ['credentials', (_, section, row) => { row.url = row.url.replace('https://', 'https://user@'); }],
    ['missing flag', (_, section, row) => { delete row.verified; }],
    ['unknown project', (_, section) => { section.project = 'absent'; }],
    ['unknown section field', (_, section) => { section.extra = 'x'; }],
    ['empty summary', (_, section, row) => { row.summary = ''; }],
    ['conflicting summary', (_, section, row) => { row.summary = 'Core'; }],
    ['negative counter', (_, section, row) => { row.metrics = [{ kind: 'downloads', period: 'last-week',
        value: -1 }]; }],
    ['counter without a period', (_, section, row) => { row.metrics = [{ kind: 'downloads', value: 1 }]; }],
    ['encoded identity', (_, section, row) => { row.name = '@kit%2Fcore'; }],
]) {
    test(`detached publication state rejects ${field} before replacing navigation`, async () => {
        const harness = await browserHarness();
        const state = publicationState();
        tamper(state, state.sections[0], state.sections[0].rows[0]);

        const validate = () => harness.evaluate('validateState')(state);

        assert.throws(validate, /publication/);
        assert.equal(harness.evaluate('app.state'), null);
    });
}

/** A project with one technology relationship, detached from any configuration. */
function connectedState() {
    const state = publicationState();
    state.nodes.push(
        { id: 'project:kit', domain: 'one', kind: 'project', label: 'Kit', visibility: 'public', x: 20, y: 20 },
        { id: 'technology:sql', kind: 'technology', label: 'SQL', x: 30, y: 30 },
    );
    state.edges = [{
        from: 'technology:sql', to: 'project:kit', kind: 'targets', weight: 0.35, purpose: 'Supported <server>',
    }, { from: 'technology:sql', to: 'project:kit', kind: 'integrates', weight: 0.35 }];
    state.presentation = {
        featured: ['project:kit'],
        order: { projects: ['project:kit'], release_lines: ['section:hidden'], technologies: ['technology:sql'] },
    };

    return state;
}

test('the browser accepts an order that names a section without public rows', async () => {
    const harness = await browserHarness();

    assert.doesNotThrow(() => harness.evaluate('validateState')(connectedState()));
});

for (const [name, tamper] of [
    ['purpose on ownership', state => { state.edges[0].kind = 'contains'; }],
    ['empty purpose', state => { state.edges[0].purpose = ''; }],
    ['multiline purpose', state => { state.edges[0].purpose = 'a\nb'; }],
    ['long purpose', state => { state.edges[0].purpose = 'x'.repeat(81); }],
    ['unknown featured project', state => { state.presentation.featured = ['project:absent']; }],
    ['featured domain', state => { state.presentation.featured = ['domain:one']; }],
    ['unknown project in the order', state => { state.presentation.order.projects = ['project:absent']; }],
    ['repeated project in the order', state => { state.presentation.order.projects.push('project:kit'); }],
    ['technology among the projects', state => { state.presentation.order.projects = ['technology:sql']; }],
    ['unknown list in the order', state => { state.presentation.order.domains = ['domain:one']; }],
    ['repeated featured project', state => { state.presentation.featured.push('project:kit'); }],
]) {
    test(`the browser rejects ${name}`, async () => {
        // Arrange
        const harness = await browserHarness();
        const state = connectedState();
        tamper(state);

        // Act
        const validate = () => harness.evaluate('validateState')(state);

        // Assert
        assert.throws(validate);
    });
}

test('GitHub release counts deduplicate matching tags across channels within a repository', async () => {
    const harness = await browserHarness();
    const state = publicationState();
    const [section] = state.sections;
    section.provider = 'github-releases';
    section.count = 2;
    state.stats.package_count = 0;
    section.rows = ['latest', 'v2', 'v1'].map(selector => {
        const version = selector === 'latest' ? 'v2' : selector;

        return {
            ...section.rows[0], selector, version, name: 'team/core', verified: false,
            url: 'https://github.com/team/core/releases/tag/' + version,
        };
    });

    const admitted = harness.evaluate('validateState')(state);

    assert.equal(admitted.sections[0].count, 2);
});

test('legacy NuGet ownership rejects a differently cased member in a second section', async () => {
    const harness = await browserHarness();
    const state = publicationState();
    state.nodes.push({ id: 'package:Core', kind: 'package', label: 'Core', x: 15, y: 20 });
    const section = state.sections[0];
    section.provider = 'nuget';
    section.rows = [{
        ...section.rows[0], name: 'core', verified: false, url: 'https://www.nuget.org/packages/core/2.0.0',
    }];
    state.stats.package_count = 2;

    const validate = () => harness.evaluate('validateState')(state);

    assert.throws(validate, /Ambiguous publication member/);
});

test('the browser admits 512 sections and rejects a 513th on the same canvas', async () => {
    const harness = await browserHarness();
    const state = publicationState();
    const [section] = state.sections;
    state.sections = Array.from({ length: 513 }, (_, i) => {
        const name = 'component-' + i;
        const row = { ...section.rows[0], name, url: 'https://www.npmjs.com/package/' + name + '/v/2.0.0' };

        return { ...section, id: name, layout: 'compact', rows: [row] };
    });
    state.canvas.height = 100000;
    state.stats.package_count = 513;
    const valid = { ...state, sections: state.sections.slice(0, 512), stats: { package_count: 512 } };

    const admitted = harness.evaluate('validateState')(valid);

    assert.equal(admitted.sections.length, 512);
    assert.throws(() => harness.evaluate('validateState')(state), /Invalid publication sections/);
});

test('a public NuGet link alone cannot claim verified npm provenance', async () => {
    const harness = await browserHarness();
    const state = publicationState();
    const section = state.sections[0];
    section.provider = 'nuget';
    section.rows = [{
        ...section.rows[0], name: 'Core', verified: true, url: 'https://www.nuget.org/packages/Core/2.0.0',
    }];

    const validate = () => harness.evaluate('validateState')(state);

    assert.throws(validate, /Invalid publication row/);
});
