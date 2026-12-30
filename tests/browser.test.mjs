import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import test from 'node:test';
import vm from 'node:vm';
import { Simulator } from '../runtime/simulation-fallback.js';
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

/** Load browser helpers in a minimal host without starting I/O or animation. */
async function browserHarness({ reducedMotion = false } = {}) {
    const makeElement = () => ({
        children: [],
        textContent: '',
        dataset: {},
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
                setAttribute() {}, focus() {}, contains() {return false;}, isConnected:true,
                getBoundingClientRect: () => ({ left: 20, top: 30 }),
                setPointerCapture() {}, releasePointerCapture() {},
                querySelector: () => null,
            });
        }

        return elements.get(selector);
    };
    const source = (await readFile(new URL('../runtime/app.js', import.meta.url), 'utf8'))
        .replace(/^import .*;\n/m, '')
        .replace(/boot\(\)\.catch\([\s\S]*$/, '');
    const context = vm.createContext({
        window: {
            matchMedia: query => ({
                matches: query === '(prefers-reduced-motion: reduce)' && reducedMotion,
                addEventListener: (event, handler) => handlers.set(`${query}:${event}`, handler),
            }),
            addEventListener: (event, handler) => handlers.set(`window:${event}`, handler),
        },
        document: Object.assign(new EventTarget(), {
            querySelector: element, querySelectorAll: () => [],
            createElement: makeElement, body: element('body'), documentElement: element('html'),
        }),
        performance: { now: () => 0 }, URL, TextEncoder,
    });
    vm.runInContext(source, context);
    vm.runInContext('bindEvents()', context);

    return { context, handlers, elements, evaluate: code => vm.runInContext(code, context) };
}

test('fallback motion remains deterministic and bounded', () => {
    const anchors = [0, 0, 2200, 1900];
    const left = new Simulator(anchors, anchors, [0, 1], [1], 42, 2200, 1900);
    const right = new Simulator(anchors, anchors, [0, 1], [1], 42, 2200, 1900);
    let bounded = true;

    for (let iteration = 0; iteration < 1000; iteration++) {
        left.advance(.05);
        right.advance(.05);
        bounded &&= left.positionData.every((value, index) => value >= 0 && value <= (index % 2 ? 1900 : 2200));
    }

    assert.deepEqual(left.positions(), right.positions());
    assert.ok(bounded);
});

test('fallback reset restores anchors after motion', () => {
    const anchors = [10,20];
    const simulator = new Simulator(anchors,anchors,[],[]);
    simulator.advance(.05);

    const reset = simulator.reset();

    assert.deepEqual([...reset], anchors);
    assert.equal(simulator.elapsed,0);
});

test('fallback rejects malformed inputs and ignores nonfinite time', () => {
    const anchors = [100, 100];
    const simulator = new Simulator(anchors, anchors, [], []);

    const unchanged = simulator.tick(Number.NaN);

    assert.deepEqual([...unchanged], anchors);
    assert.throws(() => new Simulator([NaN, 0], anchors, [], []), RangeError);
    assert.throws(() => new Simulator(anchors, anchors, [0, 1], [1]), RangeError);
    assert.throws(() => new Simulator(anchors, anchors, [], [], 1, -1, 100), RangeError);
    assert.throws(() => new Simulator(anchors, [0], [], []), RangeError);
});

test('a tap updates its coordinates without any pointermove', async () => {
    const harness = await browserHarness();
    harness.evaluate(`app.layer = 'systems'; app.size = {width:1800,height:1680,fit:1};
        app.nodes = []; app.positions = [];`);
    const event = { clientX: 220, clientY: 330, pointerId: 1, target: { closest: () => null } };

    harness.handlers.get('#stage:pointerdown')(event);
    const x = harness.evaluate('app.pointer.x');
    const y = harness.evaluate('app.pointer.y');
    harness.handlers.get('#stage:pointerup')(event);

    assert.equal(x, 200);
    assert.equal(y, 300);
    assert.equal(harness.evaluate('app.pointer.down'), false);
});

test('canceled gestures and panel controls cannot select a node', async () => {
    const harness = await browserHarness();
    harness.evaluate("app.layer = 'systems'");
    const event = { clientX: 100, clientY: 100, pointerId: 1, target: { closest: () => null } };

    harness.handlers.get('#stage:pointerdown')(event);
    harness.handlers.get('#stage:pointercancel')(event);
    harness.handlers.get('#stage:pointerup')(event);
    harness.handlers.get('#stage:pointerdown')({ ...event, target: { closest: () => ({}) } });

    assert.equal(harness.evaluate('app.pointer.down'), false);
    assert.equal(harness.evaluate('app.selected'), null);
});

test('reduced motion overrides resume and unsafe public links are rejected', async () => {
    const harness = await browserHarness();

    harness.evaluate('app.running = true; app.reducedMotion = true; updateMotionButton()');

    assert.equal(harness.evaluate('app.running'), false);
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

        assert.equal(harness.evaluate('app.running'), false);
        assert.equal(harness.evaluate('app.userPaused'), !reducedMotion);
    });
}

test('profile animation timing preserves scan speed and safe signal phases', async () => {
    const harness = await browserHarness();
    const timings = [];
    const fixtures = [
        ['orbit', '', false], ['orbit', '', true], ['flow', '', false],
        ['signal', '-0.8', false], ['signal', '0', false],
        ['signal', 'url(https://example.com)', false], ['signal', 'Infinity', false],
        ['signal', '1', false], ['signal', '-1e309', false], ['signal', '', false],
    ];
    harness.context.svg = {
        getAnimations: () => fixtures.map(([animationName, signalDelay, scan]) => ({
            animationName,
            effect: {
                target: { dataset: { signalDelay }, classList: { contains: value => value === 'scan' && scan } },
                updateTiming: timing => timings.push({ ...timing }),
            },
        })),
    };

    harness.evaluate('configureProfileAnimations(svg, 32)');

    assert.deepEqual(timings.slice(0, 5), [
        { duration: 58000 }, { duration: 24000 }, { duration: 32000 },
        { duration: 3600, delay: -800 }, { duration: 3600, delay: 0 },
    ]);
    assert.ok(timings.slice(5).every(timing => timing.duration === 3600 && timing.delay === 0));
});

for (const { name, hidden, reducedMotion, paused } of [
    { name: 'visible running', hidden: false, reducedMotion: false, paused: false },
    { name: 'visible paused', hidden: false, reducedMotion: false, paused: true },
    { name: 'hidden', hidden: true, reducedMotion: false, paused: false },
    { name: 'reduced motion', hidden: false, reducedMotion: true, paused: false },
]) {
    test(`direct document visibility event respects ${name} state`, async () => {
        const harness = await browserHarness({ reducedMotion });
        const timing = { duration: 7777, delay: 137 };
        const svg = harness.context.document.querySelector('#profile-view svg');
        const running = !reducedMotion && !paused;
        svg.getAnimations = () => [{
            animationName: 'icon-signal',
            effect: {
                target: { classList: { contains: value => value === 'icon-signal-phase-2' } },
                updateTiming: update => Object.assign(timing, update),
            },
        }];
        harness.context.document.hidden = hidden;
        harness.context.initialVisibility = { running, paused };
        harness.evaluate(`app.state = { canvas: { motion_seconds: 32 } };
            app.running = initialVisibility.running; app.userPaused = initialVisibility.paused;`);

        harness.context.document.dispatchEvent(new Event('visibilitychange'));

        assert.deepEqual(timing, hidden || reducedMotion
            ? { duration: 7777, delay: 137 } : { duration: 5400, delay: -3600 });
        assert.equal(harness.evaluate('app.running'), running);
        assert.equal(harness.evaluate('app.userPaused'), paused);
    });
}

for (const layer of ['overview','systems']) {
 test(`frame simulation follows active layer: ${layer}`, async () => {
    const harness = await browserHarness();
    let ticks = 0;
    let renders = 0;
    let decorationMoves = 0;
    harness.context.document.querySelectorAll = () => [{
        dataset: { nodeId: 'project:sample' },
        querySelector: () => ({ setAttribute: () => { decorationMoves++; } }),
    }];
    harness.context.requestAnimationFrame = () => {};
    harness.context.simulator = { advance: () => { ticks++; }, coordinate: index => [50,60][index] };
    harness.context.renderer = { render: () => { renders++; } };
    harness.evaluate(`app.simulator = simulator; app.renderer = renderer;
        readPalette = () => ({}); buildVisualFrame = () => ({}); drawOverlay = () => {};
        app.positions = [10, 20];
        app.nodeById = new Map([['project:sample', {index:0, node:{x:5, y:5}}]]);`);

    harness.context.layer = layer;
    harness.evaluate('app.layer = layer');

    harness.evaluate('frame(16)');

    assert.equal(ticks, layer === 'overview' ? 0 : 1);
    assert.equal(renders, layer === 'overview' ? 0 : 1);
    assert.equal(decorationMoves, 0);
    assert.deepEqual([...harness.evaluate('app.positions')], layer === 'overview' ? [10,20] : [50,60]);
 });
}

test('leaving reduced motion reapplies phases to recreated animations without overriding user pause', async () => {
    for (const initiallyReduced of [false, true]) {
        const harness = await browserHarness({ reducedMotion: initiallyReduced });
        const timings = [];
        const svg = harness.context.document.querySelector('#profile-view svg');
        svg.getAnimations = () => [{
            animationName: 'signal',
            effect: {
                target: { dataset: { signalDelay: '-1.6' } },
                updateTiming: timing => timings.push({ ...timing }),
            },
        }];
        harness.evaluate('app.state = {canvas:{motion_seconds:48}}; app.userPaused = true');
        const change = harness.handlers.get('(prefers-reduced-motion: reduce):change');

        change({ matches: true });
        change({ matches: false });

        assert.deepEqual(timings, [{ duration: 3600, delay: -1600 }]);
        assert.equal(harness.evaluate('app.running'), false);
        assert.equal(harness.evaluate('app.userPaused'), true);
    }
});

test('resume and resize restore timing on newly created profile effects', async () => {
    const harness = await browserHarness();
    const timings = [];
    const svg = harness.context.document.querySelector('#profile-view svg');
    svg.getAnimations = () => [{
        animationName: 'signal',
        effect: {
            target: { dataset: { signalDelay: '-0.65' } },
            updateTiming: timing => timings.push({ ...timing }),
        },
    }];
    harness.evaluate('app.state = {canvas:{motion_seconds:32}}; app.renderer = {resize() {}}; app.running = false');

    harness.handlers.get('#motion-button:click')();
    harness.handlers.get('window:resize')();

    assert.deepEqual(timings, [
        { duration: 3600, delay: -650 },
        { duration: 3600, delay: -650 },
    ]);
    assert.equal(harness.evaluate('app.running'), true);
});


test('fallback advance retains storage and matches snapshot stepping', () => {
    const anchors = [100, 100, 200, 100];
    const buffered = new Simulator(anchors, anchors, [0, 1], [.8], 42);
    const snapshots = new Simulator(anchors, anchors, [0, 1], [.8], 42);
    const positions = buffered.positionData;
    const forces = buffered.forceData;

    for (let frame = 0; frame < 1000; frame++) {
        buffered.advance(.016);
        snapshots.tick(.016);
    }

    assert.strictEqual(buffered.positionData, positions);
    assert.strictEqual(buffered.forceData, forces);
    assert.deepEqual(buffered.positions(), snapshots.positions());
    assert.ok(Number.isNaN(buffered.coordinate(100)));
});

test('fallback rejects node and edge resource exhaustion', () => {
    const nodes = new Array(1026).fill(0);
    const pairs = new Array(8193 * 2).fill(0);
    const weights = new Array(8193).fill(.5);

    const excessiveNodes = () => new Simulator(nodes, nodes, [], []);
    const excessiveEdges = () => new Simulator([0,0], [0,0], pairs, weights);

    assert.throws(excessiveNodes, RangeError);
    assert.throws(excessiveEdges, RangeError);
});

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

test('visual frames reuse object storage and preserve camera projection', async () => {
    const harness = await browserHarness();
    harness.evaluate(`app.nodes = [{id:'sample',kind:'project',label:'Sample',x:100,y:100}];
        app.edges = []; app.positions = [100,100]; app.state = {semantic_hash:'0123456789abcdef'};
        app.size = {fit:1,width:1800,height:1680}; app.camera = {x:15,y:-5,zoom:2};
        globalThis.palette = {personal:'#ffffff'};
        globalThis.first = buildVisualFrame(0,palette); globalThis.item = first.nodes[0];`);

    const result = harness.evaluate(`(() => {const next = buildVisualFrame(1,palette);
        const expected = logicalToScreen(100,100);
        return [next === first,next.nodes[0] === item,item.x === expected.x,item.y === expected.y];})()`);

    assert.deepEqual([...result], [true,true,true,true]);
});

test('organization identity links maintainer and derives namespaces from state', async () => {
    const harness = await browserHarness();
    const identity = harness.context.document.querySelector('.identity');
    const label = {textContent:''};
    identity.querySelector = () => label;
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
    assert.equal(label.textContent,'/ example-org');
    assert.ok(links.some(link => link.href === 'https://github.com/maintainer'));
    assert.deepEqual([...harness.evaluate('app.domainCycle')], [null,'example-org','second']);
    assert.equal(harness.evaluate("app.organizationDomains.has('second')"),true);
});

for (const variant of ['personal', 'organization']) {
    test(`profile chrome derives ${variant} styling from the variant with arbitrary owners`, async () => {
        // Arrange
        const harness = await browserHarness();
        const identity = harness.context.document.querySelector('.identity');
        identity.querySelector = () => ({ textContent: '' });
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

test('fallback rejects canvas sizes that overflow force calculations', () => {
    const anchors = [10,20];

    const construct = () => new Simulator(anchors,anchors,[],[],1,Number.MAX_VALUE,100);

    assert.throws(construct,RangeError);
});

test('out-of-order history completion cannot replace the newest state or engine', async () => {
    const harness = await browserHarness();
    const hashes = ['1111111111111111','2222222222222222'];
    const base = {schema_version:3,profile:{variant:'personal'},stats:{},mode:'preview',
        canvas:{width:100,height:100},nodes:[{id:'sample',label:'Sample',x:10,y:20}],edges:[]};
    const waiting = new Map();
    const freed = [];
    harness.context.fetch = async path => ({ok:true,json:async () => path.endsWith('index.json')
        ? {schema_version:3,states:hashes.map(hash => ({hash,file:`${hash}.json`}))}
        : {...base,semantic_hash:path.includes(hashes[0]) ? hashes[0] : hashes[1]}});
    harness.context.pending = state => new Promise(resolve => waiting.set(state.semantic_hash,resolve));
    harness.evaluate(`createSimulator = pending; configureIdentity = () => {}; renderMetrics = () => {};
        renderNavigation = () => {}; resetView = () => {}; updateLayer = () => {};
        app.simulator = {free() {}}; app.renderer = {name:'test'};`);
    await harness.evaluate('loadHistory()');
    const select = harness.elements.get('#history-select');
    const change = harness.handlers.get('#history-select:change');

    select.value = hashes[0];
    const first = change();
    await new Promise(resolve => setImmediate(resolve));
    select.value = hashes[1];
    const second = change();
    await new Promise(resolve => setImmediate(resolve));
    waiting.get(hashes[1])({engineLabel:'newest',free() {freed.push('newest');}});
    await second;
    waiting.get(hashes[0])({engineLabel:'stale',free() {freed.push('stale');}});
    await first;

    assert.equal(harness.evaluate('app.state.semantic_hash'),hashes[1]);
    assert.equal(harness.evaluate('app.engine'),'newest');
    assert.deepEqual(freed,['stale']);
});


test('paused exploration redraws only when interaction invalidates the frame', async () => {
    const harness = await browserHarness();
    let renders = 0;
    harness.context.requestAnimationFrame = () => {};
    harness.context.renderer = {render() {renders++;}};
    harness.evaluate(`app.layer='systems'; app.running=false; app.renderer=renderer;
        app.positions=[]; readPalette=() => ({}); buildVisualFrame=() => ({}); drawOverlay=() => {};`);

    harness.evaluate('frame(16); frame(32); frame(48)');

    assert.equal(renders,1);
    assert.equal(harness.evaluate('app.dirty'),false);
});


for (const reducedMotion of [false, true]) {
    test(`hover exit paints once without simulation: ${reducedMotion ? 'reduced-motion' : 'paused'}`, async () => {
        // Arrange
        const harness = await browserHarness({ reducedMotion });
        let renders = 0;
        let advances = 0;
        harness.context.requestAnimationFrame = () => {};
        harness.context.renderer = { render() { renders++; } };
        harness.context.simulator = { advance() { advances++; } };
        harness.evaluate(`app.layer = 'systems'; app.running = false; app.renderer = renderer;
            app.simulator = simulator; app.positions = []; app.hovered = { id: 'project:sample' };
            app.dirty = false; buildVisualFrame = () => ({}); drawOverlay = () => {}; app.palette = {};`);

        // Act
        harness.handlers.get('#stage:pointerleave')();
        harness.evaluate('frame(16); frame(32); frame(48)');

        // Assert
        assert.equal(harness.evaluate('app.hovered'), null);
        assert.equal(renders, 1);
        assert.equal(advances, 0);
        assert.equal(harness.evaluate('app.running'), false);
        assert.equal(harness.evaluate('app.dirty'), false);
    });
}

test('leaving an unhovered paused field does not repaint', async () => {
    // Arrange
    const harness = await browserHarness();
    let renders = 0;
    harness.context.requestAnimationFrame = () => {};
    harness.context.renderer = { render() { renders++; } };
    harness.evaluate(`app.layer = 'systems'; app.running = false; app.renderer = renderer;
        app.positions = []; app.dirty = false; app.palette = {};
        buildVisualFrame = () => ({}); drawOverlay = () => {};`);

    // Act
    harness.handlers.get('#stage:pointerleave')();
    harness.evaluate('frame(16); frame(32)');

    // Assert
    assert.equal(renders, 0);
    assert.equal(harness.evaluate('app.dirty'), false);
});

test('leaving during a captured gesture preserves hover and paused idle state', async () => {
    // Arrange
    const harness = await browserHarness();
    harness.evaluate(`app.running = false; app.pointer.down = true; app.dirty = false;
        app.hovered = { id: 'project:sample' };`);

    // Act
    harness.handlers.get('#stage:pointerleave')();

    // Assert
    assert.equal(harness.evaluate('app.hovered.id'), 'project:sample');
    assert.equal(harness.evaluate('app.dirty'), false);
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

test('detached inspector initiator falls back to an available layer control', async () => {
    const harness=await browserHarness();
    let focused=0;
    let detachedFocus=0;
    harness.context.document.querySelector('[data-layer="systems"]').focus=() => {focused++;};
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
    harness.context.document.querySelector('.identity').querySelector=() => ({textContent:''});
    harness.evaluate(`globalThis.state={profile:{variant:'personal',username:'person',source_url:'https://github.com/person/person'},
        nodes:[{id:'domain:my-space',kind:'domain',domain:'my-space',scope:'personal',label:'Person',url:'https://github.com/person'},
            {id:'domain:first',kind:'domain',domain:'first',scope:'organization',label:'First',url:'https://github.com/first'},
            {id:'domain:second',kind:'domain',domain:'second',scope:'organization',label:'Second',url:'https://github.com/second'}],edges:[]};`);

    harness.evaluate('configureIdentity(state)');
    const links=harness.elements.get('.footer-links').children;

    assert.equal(links.filter(link => link.href==='https://github.com/person').length,1);
    assert.deepEqual([...harness.evaluate('app.domainCycle')],[null,'my-space','first','second']);
    assert.deepEqual([...harness.evaluate('app.organizationDomains')],['first','second']);
    assert.equal(harness.evaluate('app.domainNodes.length'),3);
});

test('organization metrics preserve known zero downloads and available followers', async () => {
    const harness=await browserHarness();
    harness.evaluate("app.state={profile:{variant:'organization'},mode:'live',stats:{package_downloads:0,followers:0}}");

    harness.evaluate('renderMetrics()');
    const signals=harness.elements.get('#metrics').children;

    assert.equal(signals.find(item => item.children[0]==='DOWNLOADS ').children[1].textContent,'0');
    assert.equal(signals.find(item => item.children[0]==='FOLLOWERS ').children[1].textContent,'0');
});

test('theme transitions refresh cached font and color tokens exactly once', async () => {
    const harness=await browserHarness();
    let reads=0;
    let theme='dark';
    harness.context.getComputedStyle=() => {reads++; return {getPropertyValue:key => `${theme}-${key}`};};
    harness.evaluate('app.palette=readPalette(); loadProfile=() => {};');
    const initial=harness.evaluate('app.palette.mono');

    theme='light';
    harness.handlers.get('(prefers-color-scheme: light):change')();

    assert.equal(reads,2);
    assert.equal(initial,'dark---mono');
    assert.equal(harness.evaluate('app.palette.mono'),'light---mono');
    assert.equal(harness.evaluate('app.palette.text'),'light---text');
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

/** Observe the XML parser boundary without treating the stub as SVG validation. */
async function profileHarness(source) {
    const harness = await browserHarness();
    const parses = [];
    const svg = { localName: 'svg', attributes: [], querySelectorAll: () => [] };
    harness.context.source = source;
    harness.context.DOMParser = class {
        parseFromString(markup, type) {
            parses.push({ markup, type });
            return { documentElement: svg, querySelector: () => null };
        }
    };
    harness.context.document.importNode = node => node;

    return { ...harness, parses, svg };
}

for (const [name, source, expected] of [
    ['ordinary geometry', '<svg><rect width="4" /></svg>', '<svg><rect width="4" /></svg>'],
    ['generated CSS', '<svg><style>rect { fill: red; }</style><rect /></svg>', '<svg><rect /></svg>'],
    ['multiple CSS blocks', '<svg><style type="text/css">a {}</style><STYLE>rect {}</STYLE></svg>', '<svg></svg>'],
    ['CSS CDATA', '<svg><style><![CDATA[rect { fill: red; }]]></style><rect /></svg>', '<svg><rect /></svg>'],
    ['text mentioning style', '<svg><text> style=example </text></svg>', '<svg><text> style=example </text></svg>'],
    ['quoted metadata', '<svg data-note=" > style=example" />', '<svg data-note=" > style=example" />'],
    ['quoted event metadata', '<svg data-note=" > onload=example"><text> onclick=example </text></svg>',
        '<svg data-note=" > onload=example"><text> onclick=example </text></svg>'],
    ['entity-quoted event metadata', '<svg data-note="&quot; onclick=example" />',
        '<svg data-note="&quot; onclick=example" />'],
]) {
    test(`profile preprocessing preserves ${name} with one XML parse`, async () => {
        // Arrange
        const harness = await profileHarness(source);

        // Act
        const svg = harness.evaluate('parseProfileSvg(source)');

        // Assert
        assert.equal(svg, harness.svg);
        assert.deepEqual(harness.parses, [{ markup: expected, type: 'image/svg+xml' }]);
    });
}

for (const [name, body] of [
    ['recreated style tag', '<sty<style>discard</style>le>rect { fill: red; }</sty<style>discard</style>le>'],
    ['nested style tag', '<style><style>discard</style>rect { fill: red; }</style>'],
    ['unclosed style tag', '<style>rect { fill: red; }'],
    ['unpaired closing style tag', '</style>'],
    ['Unicode-qualified style tag', '<\u03c0:style>rect {}</\u03c0:style>'],
    ['self-closing style tag', '<style />'],
    ['qualified style tag', '<s:style xmlns:s="http://www.w3.org/2000/svg">rect {}</s:style>'],
    ['qualified uppercase style tag', '<s:STYLE xmlns:s="http://www.w3.org/2000/svg">rect {}</s:STYLE>'],
    ['stylesheet instruction', '<?xml-stylesheet type="text/css" href="https://example.invalid/probe.css"?>'],
    ['inline style attribute', '<rect style="fill: red" />'],
    ['qualified style attribute', '<rect s:style="fill: red" xmlns:s="http://www.w3.org/2000/svg" />'],
    ['style attribute after a quoted angle', '<rect data-note=">" style="fill: red" />'],
    ['single-quoted style attribute', "<rect style='fill: red' />"],
    ['multiline style attribute', '<rect\nstyle\t=\n"fill: red" />'],
    ['event attribute', '<g onload="globalThis.svgProbeExecuted = true" />'],
    ['recreated event attribute', '<g o<style>discard</style>nload="alert(1)" />'],
    ['uppercase event attribute', '<g ONLOAD="globalThis.svgProbeExecuted = true" />'],
    ['qualified event attribute', '<g s:onclick="alert(1)" xmlns:s="http://www.w3.org/2000/svg" />'],
    ['event attribute after quoted metadata', '<g data-note=" onload=example" onclick="alert(1)" />'],
    ['multiline event attribute', "<g data-note='>'\nOnClIcK\t=\n'alert(1)' />"],
    ['bare event prefix attribute', '<g on="alert(1)" />'],
]) {
    test(`profile preprocessing rejects ${name} before XML parsing`, async () => {
        // Arrange
        const harness = await profileHarness(`<svg>${body}</svg>`);
        let failure;

        // Act
        try {
            harness.evaluate('parseProfileSvg(source)');
        } catch (error) {
            failure = error.message;
        }

        // Assert
        assert.equal(failure, 'Invalid profile SVG');
        assert.deepEqual(harness.parses, []);
    });
}

test('profile preprocessing rejects entity declarations before XML parsing', async () => {
    const harness = await profileHarness(
        '<!DOCTYPE svg [<!ENTITY css "&#60;style&#62;rect {}&#60;/style&#62;">]><svg>&css;</svg>',
    );
    let failure;

    try {
        harness.evaluate('parseProfileSvg(source)');
    } catch (error) {
        failure = error.message;
    }

    assert.equal(failure, 'Invalid profile SVG');
    assert.deepEqual(harness.parses, []);
});

for (const [name, body] of [
    ['unclosed tags', '<style>'.repeat(50000)], ['unterminated tags', '<style '.repeat(50000)],
]) {
    test(`profile preprocessing rejects 50000 ${name} before parsing`, async () => {
        const harness = await profileHarness(`<svg>${body}</svg>`);
        let failure;

        try {
            harness.evaluate('parseProfileSvg(source)');
        } catch (error) {
            failure = error.message;
        }

        assert.equal(failure, 'Invalid profile SVG');
        assert.deepEqual(harness.parses, []);
    });
}

test('profile preprocessing preserves geometry across 10000 independent CSS blocks', async () => {
    const harness = await profileHarness(`<svg>${'<style>rect {}</style><rect />'.repeat(10000)}</svg>`);

    harness.evaluate('parseProfileSvg(source)');

    assert.equal(harness.parses.length, 1);
    assert.equal(harness.parses[0].markup, `<svg>${'<rect />'.repeat(10000)}</svg>`);
});

for (const body of ['<stylesheet />', '<styleable />', '<s:stylesheet xmlns:s="http://www.w3.org/2000/svg" />']) {
    test(`profile preprocessing preserves non-style XML names: ${body}`, async () => {
        const source = `<svg>${body}</svg>`;
        const harness = await profileHarness(source);

        harness.evaluate('parseProfileSvg(source)');

        assert.deepEqual(harness.parses, [{ markup: source, type: 'image/svg+xml' }]);
    });
}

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
    harness.context.document.querySelector('.identity').querySelector = () => ({});
    harness.context.document.querySelector('#node-list').append('previous');
    const dimmed = { dataset: { domain: 'other' }, classList: { toggle(_, active) { dimmed.active = active; } },
        active: true };

    harness.context.document.querySelectorAll = selector => selector === '#profile-view [data-domain]' ? [dimmed] : [];
    harness.evaluate(`globalThis.released = false; app.simulator = {free() { released = true; }};
        createSimulator = async () => ({ engineLabel: 'new', reset: () => [] });
        app.renderer = { name: 'test', resize() {} }; app.domain = 'first'; app.state = { semantic_hash: 'current' };
        renderMetrics = () => {}; updateLayer = () => {}; resetView = () => {};`);
    await harness.evaluate('loadHistory()');
    const select = harness.elements.get('#history-select');
    select.value = hash;

    return { harness, select, dimmed, change: harness.handlers.get('#history-select:change') };
}

test('a mixed history index admits legacy state only under its declared schema', async () => {
    const { harness, change } = await historyHarness({}, 4, 3);

    await change();

    assert.equal(harness.evaluate('app.state.schema_version'), 3);
    assert.equal(harness.evaluate('released'), true);
});

for (const [schema, recorded] of [[4, 3], [3, 4], [5, 4]]) {
    test(`history keeps the active inspector when schema ${schema} disagrees with ${recorded}`, async () => {
        const { harness, change, select } = await historyHarness({ schema_version: schema }, 4, recorded);
        harness.evaluate("app.selected = { id: 'keep' }; app.detailsOpen = true");

        await change();

        assert.equal(harness.evaluate('released'), false);
        assert.equal(harness.evaluate('app.selected.id'), 'keep');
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
]) {
    test(`malformed archived ${field} preserves the previous graph and engine`, async () => {
        // Arrange
        const { harness, change, select } = await historyHarness(overrides);

        // Act
        await change();

        // Assert
        assert.equal(harness.evaluate('released'), false);
        assert.equal(harness.evaluate('app.state.semantic_hash'), 'current');
        assert.equal(harness.elements.get('#state-label').textContent, 'SNAPSHOT UNAVAILABLE');
        assert.deepEqual(harness.elements.get('#node-list').children, ['previous']);
        assert.equal(select.value, '');
    });
}

test('returning to Current clears dimming from a previous namespace', async () => {
    // Arrange
    const { harness, change, select, dimmed } = await historyHarness();
    await change();
    select.value = '';
    dimmed.active = true;

    // Act
    await change();

    // Assert
    assert.equal(harness.elements.get('#domain-label').textContent, 'All namespaces');
    assert.equal(harness.elements.get('#node-list').children.length, 1);
    assert.equal(dimmed.active, false);
});

for (const reducedMotion of [true, false]) {
    test(`changing namespace repaints once while paused, reduced motion ${reducedMotion}`, async () => {
        // Arrange
        const harness = await browserHarness({ reducedMotion });
        let draws = 0;
        harness.context.requestAnimationFrame = () => {};
        harness.context.renderer = { render() { draws++; } };
        harness.evaluate(`app.renderer = renderer; app.layer = 'systems'; app.running = false; app.dirty = false;
            app.domainCycle.push('first'); app.state = {profile: {variant: 'personal'}}; app.palette = {};
            buildVisualFrame = () => ({}); drawOverlay = () => {};`);

        // Act
        harness.handlers.get('#domain-button:click')();
        harness.evaluate('frame(16); frame(32); frame(48)');

        // Assert
        assert.equal(draws, 1);
        assert.equal(harness.evaluate('app.running'), false);
    });
}

test('a domain named all can be selected and does not trap the filter', async () => {
    // Arrange
    const harness = await browserHarness();
    const labels = [];
    harness.context.document.querySelector('.identity').querySelector = () => ({});
    harness.elements.get('#domain-button').setAttribute = (key, value) => {
        if (key === 'aria-label') labels.push(value);
    };
    harness.evaluate(`app.state = {profile: {variant:'personal', username:'owner'}, edges: [], nodes: [
        {kind:'domain', label:'First', domain:'all'}, {kind:'domain', label:'Second', domain:'other'}
    ]}; configureIdentity(app.state);`);

    // Act
    for (let index = 0; index < 3; index++) harness.handlers.get('#domain-button:click')();

    // Assert
    assert.deepEqual(labels, ['All namespaces', 'First', 'Second', 'All namespaces']
        .map(label => `Change namespace filter, current selection ${label}`));
});

for (const ok of [true, false]) {
    test(`stale light response cannot replace a newer dark SVG, success ${ok}`, async () => {
        // Arrange
        const harness = await browserHarness();
        const light = Promise.withResolvers();
        harness.context.fetch = path => path.includes('light') ? light.promise : { ok: true, text: () => 'dark' };
        harness.evaluate(`app.renderer = {}; mediaLight.matches = true; updateMotionButton = () => {};
            parseProfileSvg = name => ({ name, setAttribute() {}, querySelectorAll: () => [] });
            updateLayer = () => {};`);
        const first = harness.evaluate('loadProfile()');
        await harness.evaluate('mediaLight.matches = false; loadProfile()');

        // Act
        light.resolve({ ok, text: () => 'light' });
        await first;

        // Assert
        assert.equal(harness.elements.get('#profile-view').children[0].name, 'dark');
        assert.equal(harness.elements.get('#profile-view').textContent, '');
    });
}

test('resizing the overview leaves hidden canvas backing stores untouched', async () => {
    // Arrange
    const harness = await browserHarness();
    harness.evaluate(`app.renderer = { resize() { throw Error('hidden resize'); } };
        stage.getBoundingClientRect = () => ({ width: 900, height: 700 });`);

    // Act
    harness.evaluate('resize()');

    // Assert
    assert.equal(harness.elements.get('#gl-canvas').width, undefined);
    assert.equal(harness.elements.get('#label-canvas').height, undefined);
});

for (const [offset, expected] of [[0, 'near'], [13, 'near'], [14, undefined]]) {
    test(`panned and zoomed hit targets retain their minimum screen radius at offset ${offset}`, async () => {
        // Arrange
        const harness = await browserHarness();
        harness.evaluate(`app.layer = 'systems'; app.size = { width: 900, height: 840, fit: .5 };
            app.camera = { x: 30, y: 40, zoom: 2 };
            app.nodes = [{ kind: 'component', id: 'far' }, { kind: 'component', id: 'near' }];
            app.positions = [894, 840, 900, 840];`);

        // Act
        const hit = harness.evaluate(`hitTest(${480 + offset}, 460)`);

        // Assert
        assert.equal(hit?.id, expected);
    });
}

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

test('canvas node radius is consumed while legacy nodes retain their kind default', async () => {
    const harness = await browserHarness();

    const full = harness.evaluate("nodeSize({kind:'domain',radius:64})");
    const legacy = harness.evaluate("nodeSize({kind:'project'})");

    assert.equal(full, 64);
    assert.equal(legacy, 25);
});

/** Put the package first to catch ambiguous hit tests at a shared family anchor. */
async function familyHarness(layout) {
    const harness = await browserHarness({ reducedMotion: true });
    harness.context.layout = layout;
    harness.evaluate(`
        app.state = { presentation: { publication_layout: layout } };
        app.layer = 'systems';
        app.nodes = [
            { id: 'package:Core', kind: 'package', label: 'Core' },
            { id: 'publication:core', kind: 'publication', label: 'Family', details: ['Core'] },
        ];
        app.nodeById = new Map(app.nodes.map((node, index) => [node.id, { node, index }]));
        app.positions = [300, 400, 300, 400];
        app.size = { fit: 1, width: 1800, height: 1680 };
    `);

    return harness;
}

test('compact Systems draws only the family at a shared package anchor', async () => {
    const harness = await familyHarness('compact');

    const ids = harness.evaluate('buildVisualFrame(0, {}).nodes.map(item => item.node.id)');

    assert.deepEqual([...ids], ['publication:core']);
});

test('compact hit testing reaches the family regardless of package order', async () => {
    const harness = await familyHarness('compact');

    const hit = harness.evaluate('hitTest(...Object.values(logicalToScreen(300, 400)))');

    assert.equal(hit.id, 'publication:core');
});

for (const layout of ['detailed', 'legacy', undefined]) {
    test(`Systems retains individual packages for ${layout ?? 'unversioned'} profiles`, async () => {
        const harness = await familyHarness(layout);

        const ids = harness.evaluate('buildVisualFrame(0, {}).nodes.map(item => item.node.id)');

        assert.deepEqual([...ids], ['package:Core', 'publication:core']);
    });
}

test('a matching package name outside the family stays plain text', async () => {
    const harness = await familyHarness('compact');
    harness.evaluate("app.neighbors = new Map([['publication:core', new Set()]])");

    const item = harness.evaluate("detailItem(app.nodes[1], 'Core')");

    assert.equal(item.textContent, 'Core');
    assert.equal(item.children.length, 0);
});

test('a versioned NuGet anchor retains native navigation inside its publication group', async () => {
    // Arrange
    const href = 'https://www.nuget.org/packages/Example.Core/10.7.2/';
    const source = `<svg><g data-node-id="family"><a href="${href}">10.7.2</a></g></svg>`;
    const harness = await profileHarness(source);
    const anchor = { localName: 'a', attributes: [{ localName: 'href', value: href }] };
    const handlers = [];
    const family = {
        localName: 'g', attributes: [], dataset: { nodeId: 'family' },
        querySelector: selector => selector === 'a' ? anchor : null,
        setAttribute() {},
        addEventListener: name => handlers.push(name),
    };

    harness.svg.setAttribute = () => {};
    harness.svg.querySelectorAll = selector => selector === '*' ? [family, anchor] : [family];
    harness.context.fetch = async () => ({ ok: true, text: async () => source });
    harness.evaluate(`app.renderer = {};
        app.nodeById.set('family', { node: { kind: 'publication' } });
        updateMotionButton = () => {};
        updateLayer = () => {};`);

    // Act
    await harness.evaluate('loadProfile()');

    // Assert
    const host = harness.elements.get('#profile-view');
    assert.equal(host.textContent, '');
    assert.equal(host.children[0], harness.svg);
    assert.deepEqual(handlers, []);
    assert.equal(anchor.attributes[0].value, href);
});

test('the SVG link guard rejects credentials on a versioned package URL', async () => {
    // Arrange
    const href = 'https://user@www.nuget.org/packages/Example.Core/10.7.2/';
    const harness = await profileHarness(`<svg><a href="${href}">10.7.2</a></svg>`);
    harness.svg.querySelectorAll = () => [{ localName: 'a', attributes: [{ localName: 'href', value: href }] }];

    // Act
    const parse = () => harness.evaluate('parseProfileSvg(source)');

    // Assert
    assert.throws(parse, /Invalid profile link/);
});

test('the package inspector preserves release lines as separate plain text details', async () => {
    // Arrange
    const harness = await familyHarness('compact');
    const details = ['11.0.2 / .NET 11', '10.7.2 / .NET 10'];
    harness.context.details = details;
    harness.evaluate('app.nodes[0].details = details');

    // Act
    harness.evaluate('openDetails(app.nodes[0])');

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

/** One detached row with independently mutable markup and link attributes. */
function publicationCard() {
    const [section] = publicationState().sections;
    const [row] = section.rows;
    const text = ['Toolkit', '@kit/core', 'latest / 2.0.0', 'live / verified'];
    const lines = text.map(textContent => ({ textContent }));
    const name = ['npm', ...text].join(' / ');
    const anchor = {
        href: row.url,
        label: name,
        getAttribute(field) { return field === 'href' ? this.href : this.label; },
        querySelector: field => field === 'rect',
        contains: element => lines.includes(element),
    };
    const card = {
        dataset: { member: row.name, selector: row.selector, status: row.status },
        getAttribute: () => name,
        querySelectorAll: selector => selector === 'a' ? [anchor] : lines,
    };

    return { card, section, row, anchor, lines };
}

test('published SVG text, selector, accessible name and URL must share an anchor', async () => {
    const harness = await browserHarness();
    const { card, section, row } = publicationCard();

    const check = () => harness.evaluate('bindPublicationCard')(card, section, row);

    assert.doesNotThrow(check);
});

for (const [field, tamper] of [
    ['swapped URL', ({ anchor, section }) => { anchor.href = section.rows[1].url; }],
    ['wrong selector', ({ card }) => { card.dataset.selector = 'next'; }],
    ['wrong accessible name', ({ anchor }) => { anchor.label = 'other'; }],
    ['inconsistent visible version', ({ lines }) => { lines[2].textContent = 'latest / 3.0.0'; }],
    ['detached text', ({ anchor }) => { anchor.contains = () => false; }],
]) {
    test(`SVG publication admission rejects ${field}`, async () => {
        const harness = await browserHarness();
        const fixture = publicationCard();
        tamper(fixture);

        const check = () => harness.evaluate('bindPublicationCard')(fixture.card, fixture.section, fixture.row);

        assert.throws(check, /publication card/);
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
