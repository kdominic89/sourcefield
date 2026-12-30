import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import test from 'node:test';
import vm from 'node:vm';
import { BUILTIN_ICONS } from '../runtime/builtin-icons.js';
import { drawIcon } from '../runtime/icons.js';
import { buildModel } from '../runtime/model.js';
import { svgDocument } from './support/svg-document.mjs';

globalThis.document = svgDocument;
import * as field from './integration/field.mjs';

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

/** Record what the page asks of the scene. The real one needs a canvas and has its own checks. */
class SceneProbe {
    constructor({ reduced = false } = {}) {
        Object.assign(this, {
            reduced, running: !reduced, immersive: false, zoom: 1, engine: 'WebGL2', model: null, themes: [], bursts: 0,
            view: { form: 'field', domain: null, role: 'all', focus: null },
        });
    }

    setModel(model) { this.model = model; }
    setTheme(light) { this.themes.push(light); }
    set(change) { Object.assign(this.view, change); }
    setMotion({ running = this.running, reduced = this.reduced }) {
        this.reduced = reduced;
        this.running = running && !reduced;
    }
    reset() { this.zoom = 1; }
    resize() {}
    zoomBy(factor) { this.zoom *= factor; }
    pan(...step) { this.panned = step; }
    burst() { this.bursts++; }
    canBurst() { return true; }
    bursting() { return []; }
    ownerColor(domain) { return `color-${domain}`; }
}

/** Load browser helpers in a minimal host without starting I/O or animation. */
async function browserHarness({ reducedMotion = false } = {}) {
    const makeElement = () => ({
        children: [],
        textContent: '',
        dataset: {},
        style: { setProperty() {} },
        setAttribute(name, value) { this[name] = value; },
        removeAttribute(name) { delete this[name]; },
        addEventListener() {},
        append(...children) { this.children.push(...children); },
        replaceChildren(...children) { this.children = children; },
    });
    const handlers = new Map();
    const elements = new Map();
    const element = selector => {
        if (!elements.has(selector)) {
            elements.set(selector, {
                ...makeElement(),
                addEventListener: (event, handler) => handlers.set(`${selector}:${event}`, handler),
                classList: { add() {}, remove() {}, toggle() {} },
                focus() {}, contains() {return false;}, isConnected:true, toggleAttribute() {}, click() {},
                dispatchEvent(event) { return handlers.get(`${selector}:${event.type}`)?.(event); },
                getBoundingClientRect: () => ({ left: 20, top: 30 }),
                setPointerCapture() {}, releasePointerCapture() {},
                querySelector: child => element(`${selector} ${child}`),
                closest: () => null,
            });
        }

        return elements.get(selector);
    };
    const source = (await readFile(new URL('../runtime/app.js', import.meta.url), 'utf8'))
        .replace(/^import .*;\n/gm, '')
        .replace(/boot\(\)\.catch\([\s\S]*$/, '');
    const context = vm.createContext({
        window: {
            matchMedia: query => ({
                matches: query === '(prefers-reduced-motion: reduce)' && reducedMotion,
                addEventListener: (event, handler) => handlers.set(`${query}:${event}`, handler),
            }),
            addEventListener: (event, handler) => handlers.set(`window:${event}`, handler),
            scrollTo() {},
        },
        document: Object.assign(new EventTarget(), {
            querySelector: element, querySelectorAll: () => [],
            createElement: makeElement, body: element('body'), documentElement: element('html'),
        }),
        URL, TextEncoder, Event, BUILTIN_ICONS, buildModel, SceneProbe,
        drawIcon,
    });
    vm.runInContext(source, context);
    vm.runInContext(`app.scene = new SceneProbe({ reduced: ${reducedMotion} }); bindEvents();`, context);

    return { context, handlers, elements, evaluate: code => vm.runInContext(code, context) };
}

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

for (const value of [0, null, undefined]) {
    test(`private metric preserves availability: ${value}`, async () => {
        const harness = await browserHarness();
        harness.context.metric = value;
        harness.evaluate("app.state = {stats:{private_repository_count:metric},mode:'live'}");

        harness.evaluate('renderMetrics()');
        const collected = harness.elements.get('#metrics').children;
        const privateMetric = collected.find(item => item.children[0].includes('TOKEN-VISIBLE OWNED PRIVATE'));

        assert.equal(Boolean(privateMetric), value === 0);
        assert.equal(collected.length, value === 0 ? 5 : 4);
        if (privateMetric) assert.equal(privateMetric.children[1].textContent, '0');
    });
}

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

test('organization identity links maintainer and derives namespaces from state', async () => {
    const harness = await browserHarness();
    const identity = harness.context.document.querySelector('.identity');
    const label = identity.querySelector('.handle');
    harness.evaluate(`globalThis.organization = {
        profile:{variant:'organization',organization:'example-org',username:'unused',
            source_url:'https://github.com/example-org/.github',tagline:'Example',
            maintainer:{username:'maintainer',role:'Core maintainer',url:'https://github.com/maintainer'}},
        nodes:[{id:'domain:example-org',kind:'domain',domain:'example-org',scope:'organization',label:'Example'},
            {id:'domain:second',kind:'domain',domain:'second',scope:'organization',label:'Second'}],edges:[]
    }`);

    harness.evaluate('configureIdentity(organization)');
    const links = harness.elements.get('.footer-links').children;

    assert.equal(identity.href,'https://github.com/example-org');
    assert.equal(label.textContent,'example-org');
    assert.ok(links.some(link => link.href === 'https://github.com/maintainer'));
});

for (const variant of ['personal', 'organization']) {
    test(`profile chrome derives ${variant} styling from the variant with arbitrary owners`, async () => {
        // Arrange
        const harness = await browserHarness();
        harness.context.identityState = {
            profile: { variant, username: 'independent-person', organization: 'independent-labs',
                source_url: 'https://github.com/independent-person/profile', tagline: 'Profile' },
            nodes: [], edges: [],
        };

        // Act
        harness.evaluate('configureIdentity(identityState)');

        // Assert
        assert.equal(harness.context.document.documentElement.dataset.profileVariant, variant);
        assert.equal(harness.context.document.title,
            `SOURCEFIELD / ${variant === 'organization' ? 'independent-labs' : 'independent-person'}`);
    });
}

test('out-of-order history completion cannot replace the newest state', async () => {
    const harness = await browserHarness();
    const hashes = ['1111111111111111','2222222222222222'];
    const base = {schema_version:3,profile:{variant:'personal',username:'owner'},stats:{},mode:'preview',
        canvas:{width:100,height:100},nodes:[{id:'sample',label:'Sample',x:10,y:20}],edges:[]};
    const waiting = new Map();
    harness.context.fetch = async path => path.endsWith('index.json')
        ? {ok:true,json:async () => ({schema_version:3,states:hashes.map(hash => ({hash,file:`${hash}.json`}))})}
        : new Promise(resolve => waiting.set(path,() => resolve({ok:true,json:async () =>
            ({...base,semantic_hash:hashes.find(hash => path.includes(hash))})})));
    await harness.evaluate('loadHistory()');
    const select = harness.elements.get('#history-select');
    const change = harness.handlers.get('#history-select:change');

    select.value = hashes[0];
    const first = change();
    select.value = hashes[1];
    const second = change();
    waiting.get(`./history/${hashes[1]}.json`)();
    await second;
    waiting.get(`./history/${hashes[0]}.json`)();
    await first;

    assert.equal(harness.evaluate('app.state.semantic_hash'),hashes[1]);
    assert.equal(harness.evaluate('app.archive'),hashes[1]);
});

test('organization inspector exposes approved maintainer attribution', async () => {
    const harness = await browserHarness();
    harness.evaluate(`app.state={organizations:[{id:'example',maintainer:{username:'maintainer',role:'Core maintainer',url:'https://github.com/maintainer'}}]};
        globalThis.node={id:'project:example:sample',kind:'project',domain:'example',label:'Sample',summary:'Approved description'};`);

    harness.evaluate('openDetails(node)');
    const items = harness.elements.get('#detail-list').children;

    assert.equal(items.length,1);
    assert.equal(items[0].children[0].href,'https://github.com/maintainer');
    assert.equal(items[0].children[0].textContent,'maintainer / Core maintainer');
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

test('uppercase producer history hashes select canonical lowercase filenames', async () => {
    const harness = await browserHarness();
    const hash = 'ABCDEF0123456789';
    harness.context.fetch = async () => ({ok:true,json:async () => ({schema_version:3,
        states:[{hash,file:`${hash.toLowerCase()}.json`,generated_at:'2026-10-03T00:00:00Z'}]})});

    await harness.evaluate('loadHistory()');
    const select = harness.elements.get('#history-select');

    assert.notEqual(select.disabled,true);
    assert.equal(select.children[0]?.value,hash.toLowerCase());
});

test('closing an already closed inspector does not restore stale focus', async () => {
    const harness = await browserHarness();
    let focuses = 0;
    harness.context.initiator = {isConnected:true,focus() {focuses++;}};
    harness.evaluate('app.returnFocus=initiator');

    harness.evaluate('closeDetails()');

    assert.equal(focuses,0);
    assert.equal(harness.evaluate('app.returnFocus'),null);
});

test('organization metrics replace unavailable followers with package downloads', async () => {
    const harness = await browserHarness();
    harness.evaluate("app.state={profile:{variant:'organization'},mode:'live',stats:{organization_public_repositories:2,package_count:4,package_downloads:1200,followers:null}}");

    harness.evaluate('renderMetrics()');
    const signals = harness.elements.get('#metrics').children;

    assert.ok(signals.some(item => item.children[0] === 'DOWNLOADS ' && item.children[1].textContent === '1200'));
    assert.ok(signals.every(item => item.children[0] !== 'FOLLOWERS '));
});

for (const [name, entry] of [
    ['traversal',{hash:'ABCDEF0123456789',file:'../abcdef0123456789.json'}],
    ['mismatched identity',{hash:'ABCDEF0123456789',file:'0000000000000000.json'}],
    ['malformed hash',{hash:'not-a-hash',file:'not-a-hash.json'}],
]) {
    test(`history rejects ${name} before adding any options`, async () => {
        const harness = await browserHarness();
        harness.context.index={schema_version:3,states:[entry]};

        const parse = () => harness.evaluate('validatedHistoryEntries(index)');

        assert.throws(parse,/Invalid history/);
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

test('the browser reads as many archives as the generator writes', async () => {
    const harness = await browserHarness();
    const source = await readFile(new URL('../crates/sourcefield-core/src/constants.rs', import.meta.url), 'utf8');
    const maximum = Number(source.match(/MAX_HISTORY_ENTRIES: usize = ([\d_]+);/)[1].replaceAll('_', ''));

    assert.equal(harness.evaluate('MAX_HISTORY_ENTRIES'), maximum);
});

test('history rejects duplicate hashes differing only in case', async () => {
    const harness=await browserHarness();
    harness.context.index={schema_version:3,states:[
        {hash:'ABCDEF0123456789',file:'abcdef0123456789.json'},
        {hash:'abcdef0123456789',file:'abcdef0123456789.json'},
    ]};

    const parse=() => harness.evaluate('validatedHistoryEntries(index)');

    assert.throws(parse,/duplicate identity/);
});

test('closing details restores a connected initiator and clears its reference', async () => {
    const harness=await browserHarness();
    let focused=0;
    harness.context.initiator={isConnected:true,focus() {focused++;}};
    harness.evaluate('app.detailsOpen=true; app.returnFocus=initiator');

    harness.evaluate('closeDetails()');

    assert.equal(focused,1);
    assert.equal(harness.evaluate('app.returnFocus'),null);
    assert.equal(harness.evaluate('app.detailsOpen'),false);
});

test('detached inspector initiator falls back to an available formation control', async () => {
    const harness=await browserHarness();
    let focused=0;
    let detachedFocus=0;
    harness.context.document.querySelector('button[data-form="field"]').focus=() => {focused++;};
    harness.context.initiator={isConnected:false,focus() {detachedFocus++;}};
    harness.evaluate('app.detailsOpen=true; app.returnFocus=initiator');

    harness.evaluate('closeDetails()');

    assert.equal(focused,1);
    assert.equal(detachedFocus,0);
});

test('switching inspector content preserves its original external initiator', async () => {
    const harness=await browserHarness();
    const initiator={isConnected:true};
    harness.context.initiator=initiator;
    harness.elements.get('#detail-panel').contains=() => true;
    harness.evaluate('app.detailsOpen=true; app.returnFocus=initiator; app.state={};');

    harness.evaluate("openDetails({id:'next',kind:'project',label:'Next',summary:'Example'})");

    assert.strictEqual(harness.evaluate('app.returnFocus'),initiator);
});

test('personal ownership uses domain scope with arbitrary identifiers', async () => {
    const harness=await browserHarness();
    harness.evaluate(`globalThis.state={profile:{variant:'personal',username:'person',source_url:'https://github.com/person/person'},
        nodes:[{id:'domain:my-space',kind:'domain',domain:'my-space',scope:'personal',label:'Person',url:'https://github.com/person'},
            {id:'domain:first',kind:'domain',domain:'first',scope:'organization',label:'First',url:'https://github.com/first'},
            {id:'domain:second',kind:'domain',domain:'second',scope:'organization',label:'Second',url:'https://github.com/second'}],edges:[]};`);

    harness.evaluate('app.state=state; showState({...state,semantic_hash:"0123456789abcdef",mode:"preview",stats:{}})');
    const links=harness.elements.get('.footer-links').children;

    assert.equal(links.filter(link => link.href==='https://github.com/person').length,1);
    assert.deepEqual(harness.elements.get('#owners').children.map(button => button.dataset.owner),
        ['my-space','first','second']);
});

test('organization metrics preserve known zero downloads and available followers', async () => {
    const harness=await browserHarness();
    harness.evaluate("app.state={profile:{variant:'organization'},mode:'live',stats:{package_downloads:0,followers:0}}");

    harness.evaluate('renderMetrics()');
    const signals=harness.elements.get('#metrics').children;

    assert.equal(signals.find(item => item.children[0]==='DOWNLOADS ').children[1].textContent,'0');
    assert.equal(signals.find(item => item.children[0]==='FOLLOWERS ').children[1].textContent,'0');
});

test('history rejects a different archive identity before replacing current state', async () => {
    const harness = await browserHarness();
    const hash = 'ABCDEF0123456789';
    const archive = {
        schema_version: 3, profile: { variant: 'personal' }, stats: {}, mode: 'preview',
        semantic_hash: 'FFFFFFFFFFFFFFFF', canvas: { width: 100, height: 100 },
        nodes: [{ id: 'sample', label: 'Sample', x: 10, y: 20 }], edges: [],
    };

    harness.context.fetch = async path => ({ ok: true, json: async () => path.endsWith('index.json')
        ? { schema_version: 3, states: [{ hash, file: `${hash.toLowerCase()}.json` }] } : archive });
    harness.evaluate("app.state = { semantic_hash: 'CURRENT' };");
    await harness.evaluate('loadHistory()');
    harness.elements.get('#history-select').value = hash.toLowerCase();

    await harness.handlers.get('#history-select:change')();

    assert.equal(harness.evaluate('app.state.semantic_hash'), 'CURRENT');
    assert.equal(harness.elements.get('#state-label').textContent, 'SNAPSHOT UNAVAILABLE');
});

test('history rejects a forged selection without requesting its path', async () => {
    const harness = await browserHarness();
    const paths = [];
    harness.context.fetch = async path => {
        paths.push(path);

        return { ok: true, json: async () => ({ schema_version: 3, states: [] }) };
    };
    await harness.evaluate('loadHistory()');
    harness.elements.get('#history-select').value = '../other';

    await harness.handlers.get('#history-select:change')();

    assert.deepEqual(paths, ['./history/index.json']);
    assert.equal(harness.elements.get('#state-label').textContent, 'SNAPSHOT UNAVAILABLE');
});

/** Prepare an active, previously filtered graph with one selectable archive. */
async function historyHarness(overrides, indexSchema = 3, stateSchema) {
    const harness = await browserHarness();
    const hash = '0123456789abcdef';
    const state = {
        schema_version: 3, profile: { variant: 'personal', username: 'owner' }, stats: {}, mode: 'preview',
        semantic_hash: hash, canvas: { width: 100, height: 100 }, edges: [],
        nodes: [{ id: 'a', label: 'A', x: 1, y: 1, display_stack: ['Rust'] }], ...overrides,
    };

    harness.context.fetch = async path => ({ ok: true, json: async () => path.endsWith('index.json')
        ? { schema_version: indexSchema, states: [{ hash, file: `${hash}.json`, state_schema: stateSchema }] }
        : state });
    harness.context.document.querySelector('#node-list').append('previous');
    harness.evaluate("app.domain = 'first'; app.state = { semantic_hash: 'current' }");
    await harness.evaluate('loadHistory()');
    const select = harness.elements.get('#history-select');
    select.value = hash;

    return { harness, select, change: harness.handlers.get('#history-select:change') };
}

test('a mixed history index admits legacy state only under its declared schema', async () => {
    const { harness, change } = await historyHarness({}, 4, 3);

    await change();

    assert.equal(harness.evaluate('app.state.schema_version'), 3);
    assert.equal(harness.evaluate('app.scene.model.byId.size'), 0);
});

for (const [schema, recorded] of [[4, 3], [3, 4], [5, 4]]) {
    test(`history keeps the active inspector when schema ${schema} disagrees with ${recorded}`, async () => {
        const { harness, change, select } = await historyHarness({ schema_version: schema }, 4, recorded);
        harness.evaluate("app.detailsOpen = true");

        await change();

        assert.equal(harness.evaluate('app.scene.model'), null);
        assert.equal(harness.evaluate('app.state.semantic_hash'), 'current');
        assert.equal(harness.evaluate('app.detailsOpen'), true);
        assert.equal(select.value, '');
    });
}

for (const schema of [undefined, '4', 2, 5]) {
    test(`history index 4 rejects missing or unsupported entry schema ${schema}`, async () => {
        const { select } = await historyHarness({}, 4, schema);

        assert.equal(select.disabled, true);
        assert.deepEqual(select.children, []);
    });
}

for (const [field, overrides] of [
    ['display stack', { nodes: [{ id: 'a', label: 'A', x: 1, y: 1, display_stack: 0 }] }],
    ['surface label', { nodes: [{ id: 'a', label: 'A', x: 1, y: 1, surface_label: 42 }] }],
    ['summary', { nodes: [{ id: 'a', label: 'A', x: 1, y: 1, summary: { toString: 'invalid' } }] }],
    ['learning note', { presentation: { learning_note: {} } }],
    ['hardware', { presentation: { hardware: [null] } }],
    ['main stack', { presentation: { main_stack: {} } }],
    ['membership', { learning: [null] }],
    ['interest', { interests: {} }],
    ['icon', { icons: { broken: { radius: 10 } } }],
]) {
    test(`malformed archived ${field} preserves the previous field`, async () => {
        // Arrange
        const { harness, change, select } = await historyHarness(overrides);

        // Act
        await change();

        // Assert
        assert.equal(harness.evaluate('app.scene.model'), null);
        assert.equal(harness.evaluate('app.state.semantic_hash'), 'current');
        assert.equal(harness.elements.get('#state-label').textContent, 'SNAPSHOT UNAVAILABLE');
        assert.deepEqual(harness.elements.get('#node-list').children, ['previous']);
        assert.equal(select.value, '');
    });
}

test('returning to Current shows every owner again', async () => {
    // Arrange
    const { harness, change, select } = await historyHarness();
    await change();
    assert.equal(harness.elements.get('#archive').hidden, false);
    harness.evaluate("filterOwner('other')");
    select.value = '';

    // Act
    await change();

    // Assert
    assert.equal(harness.evaluate('app.domain'), null);
    assert.equal(harness.evaluate('app.scene.view.domain'), null);
    assert.equal(harness.elements.get('#node-list').children.length, 1);
    assert.equal(harness.elements.get('#archive').hidden, true);
});

/** Two owners with one project each. The first uses a name that the page must not treat as a command. */
async function ownerHarness() {
    const harness = await browserHarness();
    harness.context.owners = {
        schema_version: 3, profile: { variant: 'personal', username: 'owner' }, stats: {}, mode: 'preview',
        semantic_hash: '0123456789abcdef', edges: [], nodes: ['all', 'other'].flatMap(domain => [
            { id: `domain:${domain}`, kind: 'domain', label: domain, domain, x: 1, y: 1 },
            { id: `project:${domain}`, kind: 'project', label: `Project ${domain}`, domain, x: 2, y: 2 },
        ]),
    };
    harness.evaluate('showState(owners)');
    const buttons = harness.elements.get('#owners').children;
    for (const button of buttons) button.click = () => harness.evaluate('filterOwner')(
        harness.evaluate('app.domain') === button.dataset.owner ? null : button.dataset.owner);

    return { harness, buttons };
}

test('a domain named all can be selected, and a second click shows everything again', async () => {
    // Arrange
    const { harness, buttons } = await ownerHarness();
    const listed = () => harness.elements.get('#node-list').children.length;
    const seen = [listed()];

    // Act
    for (let click = 0; click < 2; click++) {
        buttons[0].click();
        seen.push(listed(), harness.evaluate('app.scene.view.domain'), buttons[0]['aria-pressed'], buttons[0].title);
    }

    // Assert
    assert.deepEqual(seen, [2, 1, 'all', 'true', 'Show all owners', 2, null, 'false', 'Show only all']);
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

test('headline numbers leave out what the state does not know', async () => {
    const harness = await browserHarness();
    const read = () => harness.elements.get('#figures').children.map(item =>
        item.children.map(part => part.textContent));
    harness.evaluate(`app.state = { nodes: [{ kind: 'project' }, { kind: 'domain' }],
        stats: { package_count: 3, package_downloads: 12345, contribution_total: null } }; renderFigures();`);

    assert.deepEqual(read(), [['Projects', '1'], ['Packages', '3'], ['Downloads', '12,345']]);

    harness.evaluate("app.state.sections = [{ provider: 'npm', rows: [{ name: 'a', url: 'x' }], count: 1 }]; renderFigures()");

    assert.equal(read().at(-1)[0], 'NuGet downloads');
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

        assert.throws(() => harness.evaluate(`validatePresentation({
            profile:{variant:'personal'},presentation:{publication_layout:layout}
        })`), /Invalid snapshot presentation/);
    });
}

/** One family with a package that shares its anchor. */
async function familyHarness(layout) {
    const harness = await browserHarness({ reducedMotion: true });
    harness.context.layout = layout;
    harness.evaluate(`
        app.state = { presentation: { publication_layout: layout } };
        globalThis.nodes = [
            { id: 'package:Core', kind: 'package', label: 'Core' },
            { id: 'publication:core', kind: 'publication', label: 'Family', details: ['Core'] },
        ];
        app.nodeById = new Map(nodes.map((node, index) => [node.id, { node, index }]));
    `);

    return harness;
}

test('a matching package name outside the family stays plain text', async () => {
    const harness = await familyHarness('compact');
    harness.evaluate("app.neighbors = new Map([['publication:core', new Set()]])");

    const item = harness.evaluate("detailItem(nodes[1], 'Core')");

    assert.equal(item.textContent, 'Core');
    assert.equal(item.children.length, 0);
});

test('the package inspector preserves release lines as separate plain text details', async () => {
    // Arrange
    const harness = await familyHarness('compact');
    const details = ['11.0.2 / .NET 11', '10.7.2 / .NET 10'];
    harness.context.details = details;
    harness.evaluate('nodes[0].details = details');

    // Act
    harness.evaluate('openDetails(nodes[0])');

    // Assert
    const items = harness.elements.get('#detail-list').children;
    assert.deepEqual(items.map(item => item.textContent), details);
    assert.ok(items.every(item => item.children.length === 0));
});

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

test('grouped publication counts separate members from selectors in history', async () => {
    const { harness, change } = await historyHarness(publicationState(), 4, 4);

    await change();

    assert.equal(harness.evaluate('app.state.sections[0].count'), 1);
    assert.equal(harness.evaluate('app.state.sections[0].rows.length'), 2);
    assert.equal(harness.elements.get('#publication-sections').children.length, 1);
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
    ['negative counter', (_, section, row) => { row.metrics = [{ kind: 'downloads', period: 'last-week', value: -1 }]; }],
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

test('publication details name the summary, project and each counter with its period', async () => {
    // Arrange
    const harness = await browserHarness();
    const state = publicationState();
    const [section] = state.sections;
    state.nodes.push({
        id: 'project:kit', domain: 'one', kind: 'project', label: 'Kit project', visibility: 'public', x: 20, y: 20,
    });
    section.project = 'kit';
    for (const row of section.rows) row.summary = 'Shared base';
    section.rows[0].metrics = [
        { kind: 'downloads', period: 'last-week', value: 1200 },
        { kind: 'downloads', period: 'lifetime', value: 45000 },
    ];

    // Act
    const admitted = harness.evaluate('validateState')(state);
    harness.evaluate('app').nodeById = new Map([['project:kit', { node: { label: 'Kit project' } }]]);
    harness.evaluate('inspectPublication')(section, section.rows[0]);

    // Assert
    assert.equal(admitted.sections[0].project, 'kit');
    assert.match(harness.elements.get('#detail-summary').textContent, /^Shared base\n/);
    assert.deepEqual(harness.elements.get('#detail-list').children.map(item => item.textContent),
        ['1,200 downloads (last-week)', '45,000 downloads (lifetime)']);
    assert.ok(harness.elements.get('#detail-tags').children.some(item => item.textContent === 'Kit project'));
});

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
    state.presentation = { featured: ['project:kit'] };

    return state;
}

test('project details explain a technology by role and purpose as plain text', async () => {
    // Arrange
    const harness = await browserHarness();
    const state = harness.evaluate('validateState')(connectedState());
    const app = harness.evaluate('app');
    app.state = state;
    app.nodeById = new Map(state.nodes.map(node => [node.id, { node }]));

    // Act
    harness.evaluate('openDetails')(state.nodes[1]);

    // Assert
    const items = harness.elements.get('#detail-list').children;
    assert.deepEqual(items.map(item => item.textContent),
        ['Supports SQL: Supported <server>', 'Integrates SQL']);
    assert.ok(items.every(item => item.children.length === 0));
});

for (const [name, tamper] of [
    ['purpose on ownership', state => { state.edges[0].kind = 'contains'; }],
    ['empty purpose', state => { state.edges[0].purpose = ''; }],
    ['multiline purpose', state => { state.edges[0].purpose = 'a\nb'; }],
    ['long purpose', state => { state.edges[0].purpose = 'x'.repeat(81); }],
    ['unknown featured project', state => { state.presentation.featured = ['project:absent']; }],
    ['featured domain', state => { state.presentation.featured = ['domain:one']; }],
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

test('closing a publication inspector drops its stale link and member callbacks', async () => {
    const harness = await browserHarness();
    const [section] = publicationState().sections;
    harness.evaluate('inspectPublication')(section, section.rows[0]);

    harness.evaluate('closeDetails()');

    assert.equal(harness.elements.get('#detail-link').href, undefined);
    assert.deepEqual(harness.elements.get('#detail-list').children, []);
});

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
    assert.equal(harness.evaluate('groupCaption')(section.provider, 'Base', section.rows), 'Base / 2');
});

test('organization displays the package union and omits partial downloads', async () => {
    const harness = await browserHarness();
    const state = publicationState();
    state.profile = { variant: 'organization', organization: 'owner' };
    state.nodes[0].scope = 'organization';
    state.nodes.push({ id: 'package:Core', kind: 'package', label: 'Core', x: 15, y: 20 });
    state.stats = { package_count: 2, package_downloads: null };
    harness.context.state = state;

    harness.evaluate('app.state = validateState(state); renderMetrics()');

    const signals = harness.elements.get('#metrics').children;
    assert.equal(signals.find(item => item.children[0] === 'PACKAGES ').children[1].textContent, '2');
    assert.ok(signals.every(item => item.children[0] !== 'DOWNLOADS '));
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
