import assert from 'node:assert/strict';
import test from 'node:test';
import { drawIcon, nodeAccent, resolveIcon } from '../runtime/icons.js';
import { MAX_FAMILY, MAX_SATELLITES, buildModel } from '../runtime/model.js';
import { svgDocument } from './support/svg-document.mjs';
import { layoutScene, project, basis } from '../runtime/scene-layout.js';

globalThis.document = svgDocument;

const flatten = element => [element, ...element.children.flatMap(flatten)];

/** Two owners, one package family without a project, and technologies in every role. */
function fixture() {
    return {
        nodes: [
            { id: 'domain:labs', kind: 'domain', scope: 'organization', domain: 'labs', label: 'Labs', x: 900, y: 500 },
            { id: 'domain:me', kind: 'domain', scope: 'personal', domain: 'me', label: 'Me', x: 300, y: 500 },
            { id: 'project:kit', kind: 'project', domain: 'labs', label: 'Kit', x: 900, y: 300, url: 'https://github.com/labs/kit' },
            { id: 'project:app', kind: 'project', domain: 'me', label: 'App', summary: 'Two\n lines', x: 300, y: 300 },
            { id: 'component:core', kind: 'component', domain: 'me', label: 'Core', x: 1, y: 1 },
            { id: 'publication:kit', kind: 'publication', domain: 'labs', label: 'Kit packages', x: 1, y: 1 },
            { id: 'publication:solo', kind: 'publication', domain: 'labs', label: 'Solo', x: 1, y: 1 },
            { id: 'package:Kit', kind: 'package', domain: 'labs', label: 'Kit', x: 1, y: 1 },
            { id: 'package:constructor', kind: 'package', domain: 'labs', label: 'constructor', x: 1, y: 1 },
            { id: 'technology:rust', kind: 'technology', label: 'Rust', tags: ['language'], x: 1, y: 1 },
            { id: 'technology:sql', kind: 'technology', label: 'SQL', tags: ['database'], x: 1, y: 1 },
            { id: 'technology:odd', kind: 'technology', label: 'Odd', tags: ['unheard-of'], x: 1, y: 1 },
        ],
        edges: [
            { from: 'project:app', to: 'component:core', kind: 'component' },
            { from: 'publication:kit', to: 'package:Kit', kind: 'publishes' },
            { from: 'publication:solo', to: 'package:constructor', kind: 'publishes' },
            { from: 'technology:rust', to: 'project:app', kind: 'implemented-with', purpose: 'Core' },
            { from: 'technology:sql', to: 'package:Kit', kind: 'targets', purpose: 'Server' },
            { from: 'domain:me', to: 'technology:odd', kind: 'affinity' },
        ],
        sections: [{
            id: 'npm', project: 'kit', provider: 'npm', domain: 'labs', label: 'npm',
            rows: ['latest', 'next'].map(selector => ({ name: '@kit/core', label: 'Core', selector, group: '' })),
        }],
    };
}

test('packages join their project once, whatever source and channel they come from', () => {
    const model = buildModel(fixture());

    const kit = model.byId.get('project:kit');

    assert.deepEqual(kit.packages.map(item => [item.provider, item.id]),
        [['nuget', 'package:Kit'], ['npm', 'package:npm:@kit/core']]);
    assert.equal(kit.packages[1].rows.length, 2);
    assert.deepEqual(model.owners.map(owner => owner.id), ['project:kit', 'project:app', 'publication:solo']);
});

test('technology relationships come only from edges and keep the package that they name', () => {
    const model = buildModel(fixture());

    const links = Object.fromEntries(model.technologies.map(item =>
        [item.name, item.links.map(link => [link.owner.id, link.role, link.purpose, link.packages.length])]));

    assert.deepEqual(links, {
        Rust: [['project:app', 'built', 'Core', 0]], SQL: [['project:kit', 'supports', '', 1]], Odd: [],
    });
    assert.deepEqual(model.technologies.filter(item => item.personal).map(item => item.name), ['Odd']);
});

test('the personal owner comes first and wrapped summaries become one line', () => {
    const model = buildModel(fixture());

    assert.deepEqual(model.domains.map(domain => domain.id), ['domain:me', 'domain:labs']);
    assert.equal(model.byId.get('project:app').text, 'Two lines');
});

test('a package named like an object method has no artwork', () => {
    const model = buildModel(fixture());

    assert.equal(model.byId.get('package:constructor').icon, null);
    assert.equal(resolveIcon({}, 'constructor'), null);
    assert.equal(resolveIcon({}, 'builtin:unknown'), null);
});

test('large families stay bounded while every package remains reachable by ID', () => {
    const state = fixture();
    state.nodes = state.nodes.filter(node => node.kind === 'domain');
    state.edges = [];
    state.sections = [];
    for (let index = 0; index < 20; index++) {
        state.nodes.push({ id: `project:p${index}`, kind: 'project', domain: 'me', label: `P${index}`, x: 1, y: 1 });
        state.sections.push({ id: `s${index}`, project: `p${index}`, provider: 'npm', domain: 'me', label: 'npm',
            rows: Array.from({ length: 60 }, (_, row) => ({ name: `p${index}-${row}`, selector: 'latest' })) });
    }

    const model = buildModel(state);

    assert.ok(model.owners.every(owner => owner.satellites.length <= MAX_FAMILY));
    assert.equal(model.owners.reduce((sum, owner) => sum + owner.satellites.length, 0), MAX_SATELLITES);
    assert.ok(model.byId.has('package:npm:p19-59'));
});

test('organization projects keep their side of the hub in the README artwork', () => {
    const state = fixture();
    state.nodes = [state.nodes[0], ...[['left', 700, 500], ['top', 900, 300], ['right', 1100, 500], ['bottom', 900, 700]]
        .map(([name, x, y]) => ({ id: name, kind: 'project', domain: 'labs', label: name, x, y }))];
    state.edges = [];
    state.sections = [];
    const model = buildModel(state);
    const size = { width: 1440, height: 900 };

    const plan = layoutScene(model, {
        form: 'field', focus: null, domain: null, role: 'all', ...size, labels: new Map(),
        insets: { left: 20, right: 20, top: 150, bottom: 140, dock: 120 },
    });

    const place = id => project(plan.items.get(id).point, plan.camera, basis(plan.camera), size);
    const [x, y] = place('domain:labs');
    assert.ok(place('left')[0] < x - 100 && place('right')[0] > x + 100);
    assert.ok(place('top')[1] < y - 100 && place('bottom')[1] > y + 100);
});

for (const form of ['systems', 'capabilities']) test(`${form} lists an organization clockwise from its first package family`, () => {
    const state = fixture();
    const entry = (name, domain, x, y) => ({ id: `project:${name}`, kind: 'project', domain, label: name, x, y });
    state.nodes = [...state.nodes.filter(node => node.kind === 'domain'),
        entry('first', 'me', 1, 1), entry('bottom', 'labs', 900, 700), entry('left', 'labs', 700, 500),
        entry('right', 'labs', 1100, 500), entry('top', 'labs', 900, 300), entry('last', 'me', 1, 1),
        { id: 'publication:right', kind: 'publication', domain: 'labs', label: 'right', x: 1, y: 1 }];
    state.edges = [];
    state.sections = [];
    const model = buildModel(state);

    const plan = layoutScene(model, {
        form, focus: null, domain: null, role: 'all', width: 900, height: 800, labels: new Map(),
        insets: { left: 20, right: 20, top: 150, bottom: 140, dock: 120 },
    });

    const names = model.owners.map(owner => owner.name)
        .sort((left, right) => plan.items.get(`project:${right}`).point[1] - plan.items.get(`project:${left}`).point[1]);
    assert.deepEqual(names, ['first', 'right', 'bottom', 'left', 'top', 'last']);
});

test('technologies keep the order of their groups and are alphabetical inside', () => {
    const state = fixture();
    for (const [label, tag] of [['Zig', 'language'], ['.NET', 'framework'], ['ada', 'language'], ['MariaDB', 'database']]) {
        state.nodes.push({ id: `technology:${label}`, kind: 'technology', label, tags: [tag], x: 1, y: 1 });
    }

    const names = buildModel(state).technologies.map(technology => technology.name);

    assert.deepEqual(names, ['ada', 'Rust', 'Zig', '.NET', 'MariaDB', 'SQL', 'Odd']);
});

const sizes = [[1440, 900], [1000, 700], [390, 844], [320, 568]];

for (const form of ['field', 'systems', 'capabilities']) {
    test(`${form} places every entry at a finite position inside the stage`, () => {
        const model = buildModel(fixture());

        for (const [width, height] of sizes) {
            for (const focus of [null, 'domain:me', 'project:kit', 'technology:rust']) {
                const size = { width, height };
                const plan = layoutScene(model, {
                    form, focus, domain: null, role: 'all', ...size, labels: new Map(),
                    insets: { left: 20, right: 20, top: 150, bottom: 140, dock: 120 },
                });
                const axes = basis(plan.camera);
                const visible = [...plan.items].filter(([, item]) => item.dim > .5);

                assert.ok(visible.length > 0);
                for (const [id, item] of plan.items) {
                    assert.ok([...item.point, item.size, item.dim].every(Number.isFinite), `${form} ${focus} ${id}`);
                }

                if (focus) continue;

                for (const [id, item] of visible) {
                    const [x, y] = project(item.point, plan.camera, axes, size);
                    assert.ok(x >= -1 && x <= width + 1 && y >= -1 && y <= height + 1,
                        `${form} ${width}x${height} ${id} at ${x.toFixed()},${y.toFixed()}`);
                }
            }
        }
    });
}

test('long package names push the next column away and are cut only without room', () => {
    // Arrange
    const state = fixture();
    state.edges = [];
    state.sections = [];
    state.nodes = [state.nodes[0]];
    for (const name of ['a', 'b', 'c', 'd']) {
        state.nodes.push({ id: name, kind: 'project', domain: 'labs', label: name, x: 1, y: 1 },
            { id: `${name}1`, kind: 'component', domain: 'labs', label: `${name}1`, x: 1, y: 1 });
        state.edges.push({ from: name, to: `${name}1`, kind: 'component' });
    }
    const model = buildModel(state);
    const size = { width: 1200, height: 800 };
    const place = half => {
        const plan = layoutScene(model, {
            form: 'systems', focus: null, domain: null, role: 'all', ...size, labels: new Map([['a1', half]]),
            insets: { left: 54, right: 54, top: 150, bottom: 140, dock: 120 },
        });
        const x = id => project(plan.items.get(id).point, plan.camera, basis(plan.camera), size)[0];

        return { step: x('b') - x('a'), room: plan.items.get('a1').room };
    };

    // Act
    const [short, long, endless] = [30, 110, 600].map(place);

    // Assert
    assert.ok(!short.room);
    assert.ok(long.step > short.step + 20, `${long.step} / ${short.step}`);
    assert.ok(!long.room);
    assert.ok(endless.room > 0 && endless.room < 1200);
});

test('many packages wrap in small windows and keep a visible size', () => {
    const state = fixture();
    state.sections[0].rows = Array.from({ length: 39 }, (_, index) => ({ name: `p${index}`, selector: 'latest' }));
    const model = buildModel(state);

    for (const [width, height] of [[1200, 800], [390, 844]]) {
        const plan = layoutScene(model, {
            form: 'systems', focus: null, domain: null, role: 'all', width, height, labels: new Map(),
            insets: { left: 20, right: 20, top: 180, bottom: 150, dock: 130 },
        });
        const dots = [...plan.items.values()].filter(item => item.mode === 'dot');

        assert.equal(plan.rows, true);
        assert.ok(dots.length >= 39);
        assert.ok(dots.every(item => item.size >= 12), `${width}: ${Math.min(...dots.map(item => item.size))}`);
    }
});

test('an owner filter leaves only that owner in the field', () => {
    const model = buildModel(fixture());

    const plan = layoutScene(model, {
        form: 'field', focus: null, domain: 'me', role: 'all', width: 1440, height: 900, labels: new Map(),
        insets: { left: 20, right: 20, top: 150, bottom: 140, dock: 120 },
    });

    assert.deepEqual(plan.hubs.map(hub => hub.domain), ['me']);
    assert.equal(plan.items.has('project:kit'), false);
});

test('inset artwork keeps theme colors, defaults and signal phases', () => {
    const definition = {
        radius: 10, elements: [
            { geometry: { shape: 'rect', origin: [-4, -4], size: [8, 8] }, fill: { dark: '#111111', light: '#eeeeee' } },
            { geometry: { shape: 'circle', center: [1, 2], radius: 3 }, fill: 'accent', stroke: 'none',
                motion: { kind: 'signal', phase: 2 } },
        ],
    };

    const [dark, light] = ['dark', 'light'].map(theme => flatten(drawIcon(definition, theme, '#123456')));
    const signal = dark.at(-1);

    assert.equal(dark.find(item => item.tag === 'rect').attributes.fill, '#111111');
    assert.equal(light.find(item => item.tag === 'rect').attributes.fill, '#eeeeee');
    assert.equal(dark.find(item => item.tag === 'rect').attributes.stroke, '#123456');
    assert.equal(signal.attributes.fill, '#123456');
    assert.equal(signal.style['--delay'], '-3.6s');
    assert.ok(signal.classes.has('motion-signal'));
});

test('two drawings of one gradient never share an identifier', () => {
    const definition = {
        radius: 10, gradients: [{ kind: 'linear', start: [0, 0], end: [1, 1],
            stops: [{ offset: 0, color: { dark: '#111111', light: '#eeeeee' } }] }],
        layers: [{ motion: { kind: 'orbit', seconds: 40, reverse: true }, elements: [
            { geometry: { shape: 'circle', center: [0, 0], radius: 3 }, fill: { gradient: 0 } },
        ] }],
    };

    const drawings = [0, 1].map(() => flatten(drawIcon(definition, 'dark', '#123456')));
    const ids = drawings.map(items => items.find(item => item.tag === 'linearGradient').attributes.id);

    assert.notEqual(ids[0], ids[1]);
    drawings.forEach((items, index) => assert.equal(items.at(-1).attributes.fill, `url(#${ids[index]})`));
    const layer = drawings[0].find(item => item.classes.has('motion-orbit'));
    assert.equal(layer.style['--seconds'], '40s');
    assert.ok(layer.classes.has('reverse'));
});

test('an authored accent wins over the color of the visual role', () => {
    const node = { visual: 'packages' };

    assert.equal(nodeAccent(node, { accent: { dark: '#010101', light: '#020202' } }, 'light'), '#020202');
    assert.equal(nodeAccent(node, null, 'dark'), '#ffbd7a');
});

/** Mobile layouts must honor the selected role even when the stage is narrow. */
function mobileCapabilities(role, domain = null) {
    const state = fixture();
    state.edges.push({ from: 'technology:rust', to: 'project:kit', kind: 'integrates' });

    return layoutScene(buildModel(state), {
        form: 'capabilities', focus: null, domain, role, width: 320, height: 785, labels: new Map(),
        insets: { left: 14, right: 14, top: 150, bottom: 140, dock: 120 },
    });
}

test('mobile All places personal technologies and all three types of connection', () => {
    const plan = mobileCapabilities('all');

    assert.ok(plan.items.has('technology:odd'));
    assert.ok(plan.items.has('technology:sql'));
    assert.deepEqual(plan.links.map(link => link.role).sort(), ['built', 'integrates', 'supports']);
});

test('mobile All still respects the selected organization', () => {
    const plan = mobileCapabilities('all', 'labs');

    assert.equal(plan.items.has('technology:odd'), false);
    assert.deepEqual(plan.links.map(link => link.role).sort(), ['integrates', 'supports']);
});

test('mobile Built with leaves integrations and supported targets out', () => {
    const plan = mobileCapabilities('built');

    assert.equal(plan.items.has('technology:sql'), false);
    assert.deepEqual(plan.links.map(link => link.role), ['built']);
});

test('only visible mobile capabilities reserve space for their labels', () => {
    const state = fixture();
    for (let index = 0; index < 48; index++) {
        state.nodes.push({ id: `technology:${index}`, kind: 'technology', label: String(index), tags: ['database'] });
    }

    const model = buildModel(state);
    const view = {
        form: 'capabilities', focus: null, domain: null, width: 320, height: 785, labels: new Map(),
        insets: { left: 14, right: 14, top: 150, bottom: 140, dock: 120 },
    };

    const all = layoutScene(model, { ...view, role: 'all' });
    const filtered = layoutScene(model, { ...view, role: 'built' });

    assert.ok(all.minimumHeight >= model.technologies.length * 22 + view.insets.top + view.insets.bottom);
    assert.ok(filtered.minimumHeight < view.height);
});
