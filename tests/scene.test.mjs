import assert from 'node:assert/strict';
import test from 'node:test';
import { drawIcon, nodeAccent, resolveIcon } from '../runtime/icons.js';
import { MAX_FAMILY, MAX_SATELLITES, buildModel } from '../runtime/model.js';
import { svgDocument } from './support/svg-document.mjs';
import { artworkOf } from '../runtime/icons.js';
import { arrangeProjects, arrangeRepositories } from '../runtime/projects.js';
import { basis, project } from '../runtime/scene-camera.js';
import { layoutScene } from '../runtime/scene-layout.js';
import { SOLID_FLOATS, grains, solids } from '../runtime/scene-shapes.js';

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

test('the field lists projects clockwise from the top, whatever their coordinates are', () => {
    const state = fixture();
    state.nodes = [state.nodes[0], ...['second', 'fourth', 'first', 'third']
        .map(name => ({ id: `project:${name}`, kind: 'project', domain: 'labs', label: name, x: 700, y: 500 }))];
    state.presentation = { order: { projects: ['first', 'second', 'third', 'fourth'].map(name => `project:${name}`) } };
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
    assert.ok(place('project:first')[1] < y - 100 && place('project:third')[1] > y + 100);
    assert.ok(place('project:second')[0] > x + 100 && place('project:fourth')[0] < x - 100);
});

/** Two owners whose projects alternate in the order, against their IDs and coordinates. */
function mixed() {
    const state = fixture();
    const projects = [['a', 'labs'], ['b', 'me'], ['c', 'labs'], ['d', 'me'], ['e', 'labs']];

    state.nodes = state.nodes.filter(node => node.kind === 'domain');
    state.edges = [];
    state.sections = [];
    projects.forEach(([name, domain], index) => {
        state.nodes.push(
            { id: `project:${name}`, kind: 'project', domain, label: name, x: 100 * index, y: 100 * index },
            { id: `publication:${name}`, kind: 'publication', domain, label: name, x: 1, y: 1 },
            { id: `package:${name}`, kind: 'package', domain, label: name, x: 1, y: 1 });
        state.edges.push({ from: `publication:${name}`, to: `package:${name}`, kind: 'publishes' });
    });
    state.presentation = { order: { projects: ['e', 'd', 'a', 'b', 'c'].map(name => `project:${name}`) } };

    return state;
}

const names = entries => entries.map(entry => entry.name).join('');

for (const [form, width] of [['systems', 900], ['systems', 1440], ['capabilities', 1440]]) {
    test(`${form} follows a mixed order at a width of ${width} pixels`, () => {
        const model = buildModel(mixed());

        const plan = layoutScene(model, {
            form, focus: null, domain: null, role: 'all', width, height: 800, labels: new Map(),
            insets: { left: 20, right: 20, top: 150, bottom: 140, dock: 120 },
        });

        // Columns read from top to bottom, then to the right.
        const shown = model.owners.toSorted((left, right) => {
            const [first, second] = [left, right].map(owner => plan.items.get(owner.id).point);
            return Math.abs(first[0] - second[0]) > .01 ? first[0] - second[0] : second[1] - first[1];
        });
        assert.equal(names(shown), 'edabc');
    });
}

test('project cards and release lines follow a mixed order', () => {
    const state = mixed();

    const same = buildModel(state);
    state.presentation.order.release_lines = ['publication:c', 'project:b'];
    const own = buildModel(state);

    assert.equal(names(arrangeProjects(same.owners, {}).list), 'edabc');
    assert.equal(names(same.families), 'edabc');
    assert.equal(names(own.owners), 'edabc');
    assert.equal(names(own.families), 'cbeda');
});

test('projects outside the order stand at the end', () => {
    const state = mixed();
    state.presentation.order.projects = ['project:c'];

    assert.equal(names(buildModel(state).owners), 'cabde');
});

test('an earlier state without an order can follow the published one', () => {
    const { presentation: { order }, ...state } = mixed();

    assert.equal(names(buildModel(state).owners), 'abcde');
    assert.equal(names(buildModel(state, order).owners), 'edabc');
});

test('named technologies lead their group', () => {
    const state = fixture();
    for (const label of ['Ada', 'Zig']) {
        state.nodes.push({ id: `technology:${label}`, kind: 'technology', label, tags: ['language'], x: 1, y: 1 });
    }
    state.presentation = { order: { technologies: ['technology:odd', 'technology:Zig'] } };

    assert.deepEqual(buildModel(state).technologies.map(technology => technology.name), ['Zig', 'Ada', 'Rust', 'SQL', 'Odd']);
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

/** Two repositories without a place in the ring, and more that are only counted. */
function repositories() {
    const state = fixture();

    state.nodes.push(
        { id: 'repository:lint', kind: 'repository', domain: 'me', label: 'lint', summary: 'Checks files', x: 1, y: 1,
            icon: 'lint', visibility: 'public', url: 'https://github.com/me/lint',
            image: { name: 'ghcr.io/me/lint', version: '1.4.0' } },
        { id: 'repository:labs/spec', kind: 'repository', domain: 'labs', label: 'spec', summary: 'Checks text',
            x: 1, y: 1, visibility: 'public', url: 'https://github.com/labs/spec' });
    state.nodes.find(node => node.id === 'project:app').visibility = 'private-abstract';
    state.nodes.find(node => node.id === 'project:kit').visibility = 'public';
    state.edges.push({ from: 'project:app', to: 'repository:lint', kind: 'uses' });
    state.stats = { personal_public_repositories: 4, organization_public_repositories: 5, private_repository_count: 3 };

    return state;
}

const viewOf = (width, height, options) => ({
    form: 'field', focus: null, domain: null, role: 'all', width, height, labels: new Map(),
    insets: { left: 20, right: 20, top: 150, bottom: 140, dock: 120 }, ...options,
});
const count = (entries, accepts) => entries.filter(accepts).length;

test('repositories know their users and reduce the number of unnamed ones', () => {
    const model = buildModel(repositories());

    assert.deepEqual(model.repositories.map(entry => entry.name), ['lint', 'spec']);
    assert.deepEqual(model.byId.get('repository:lint').usedBy.map(owner => owner.id), ['project:app']);
    assert.ok(model.owners.every(owner => owner.kind !== 'repository'));
    // Four public ones without lint, three private ones without App, five of the organization without Kit and spec.
    assert.equal(count(model.unnamed, entry => entry.domain === 'me' && !entry.sealed), 3);
    assert.equal(count(model.unnamed, entry => entry.domain === 'me' && entry.sealed), 2);
    assert.equal(count(model.unnamed, entry => entry.domain === 'labs'), 3);
    assert.equal(model.unnamed.find(entry => entry.sealed).text, 'One of 2 more private repositories');
});

test('counts that are missing, shared by organizations or too small show no unnamed repositories', () => {
    const state = repositories();
    state.stats = { personal_public_repositories: 0, organization_public_repositories: 90 };
    state.nodes.push({ id: 'domain:other', kind: 'domain', scope: 'organization', domain: 'other', label: 'Other',
        x: 1, y: 1 });

    assert.deepEqual(buildModel(state).unnamed, []);
    assert.deepEqual(buildModel(fixture()).unnamed, []);
});

for (const [width, height] of [[1440, 900], [390, 844]]) {
    test(`the field shows repositories only from further away at ${width} by ${height} pixels`, () => {
        const model = buildModel(repositories());

        const [near, galaxies, universe] = [0, 1, 2].map(depth => layoutScene(model, viewOf(width, height, { depth })));

        assert.equal(near.items.has('repository:lint'), false);
        assert.equal(near.discs.length + near.clouds.length, 0);
        assert.equal(galaxies.items.size, near.items.size + model.repositories.length + model.unnamed.length +
            model.owners.flatMap(owner => owner.satellites).length);
        assert.ok(model.technologies.every(item => !galaxies.items.has(item.id) && universe.items.has(item.id)));
        assert.deepEqual([near.level, galaxies.level, universe.level], [0, 1, 2]);
        assert.ok(universe.clouds.length > 1);
        // Every value reaches the graphics card, where a single broken one would hide its entry.
        for (const plan of [galaxies, universe]) {
            for (const [id, { point, size }] of plan.items) assert.ok([...point, size].every(Number.isFinite), id);
            assert.ok(Object.values(plan.camera).flat().every(Number.isFinite));
        }
    });

    test(`everything far out stays on the stage at ${width} by ${height} pixels`, () => {
        const model = buildModel(repositories());

        for (const options of [{ depth: 1 }, { depth: 2 }, { form: 'capabilities', depth: 1 }]) {
            const plan = layoutScene(model, viewOf(width, height, options));
            const axes = basis(plan.camera);

            for (const [id, { point }] of plan.items) {
                const [x, y] = project(point, plan.camera, axes, { width, height });
                assert.ok(x > 0 && x < width && y > 0 && y < height, `${JSON.stringify(options)} ${id}`);
            }
        }
    });
}

test('an empty model and one owner without projects have a finite camera at every depth', () => {
    const lonely = { nodes: [{ id: 'domain:me', kind: 'domain', scope: 'personal', domain: 'me', label: 'Me', x: 1, y: 1 }],
        edges: [], sections: [] };

    for (const state of [{ nodes: [], edges: [], sections: [] }, lonely]) {
        for (const [form, depth] of [['field', 1], ['field', 2], ['capabilities', 1], ['systems', 2]]) {
            const plan = layoutScene(buildModel(state), viewOf(1440, 900, { form, depth }));
            assert.ok(Object.values(plan.camera).flat().every(Number.isFinite), `${form} ${depth}`);
        }
    }
});

test('neighboring discs turn against each other and large ones have three arms', () => {
    const state = mixed();
    for (let index = 0; index < 9; index++) {
        state.nodes.push({ id: `component:${index}`, kind: 'component', domain: 'labs', label: `${index}`, x: 1, y: 1 });
        state.edges.push({ from: 'project:c', to: `component:${index}`, kind: 'component' });
    }

    const { discs } = layoutScene(buildModel(state), viewOf(1440, 900, { depth: 1 }));

    const labs = ['e', 'a', 'c'].map(name => discs.find(disc => disc.id === `project:${name}`));
    assert.deepEqual(labs.map(disc => Math.sign(disc.spin)), [1, -1, 1]);
    assert.deepEqual(labs.map(disc => disc.arms), [2, 2, 3]);
});

test('details of a project use the normal picture, and a technology stays where it was chosen', () => {
    const model = buildModel(repositories());
    const level = options => layoutScene(model, viewOf(1440, 900, options)).level;

    assert.equal(level({ depth: 2, focus: 'project:app' }), 0);
    assert.equal(level({ depth: 1, focus: 'domain:me' }), 0);
    assert.equal(level({ depth: 2, focus: 'technology:rust' }), 2);
    assert.equal(level({ form: 'capabilities', depth: 2, focus: 'technology:rust' }), 1);
    assert.equal(level({ form: 'systems', depth: 2 }), 0);
});

for (const form of ['field', 'systems', 'capabilities']) {
    test(`a repository opens in ${form} with itself in the free area`, () => {
        const plan = layoutScene(buildModel(repositories()),
            viewOf(1440, 900, { form, focus: 'repository:lint', panel: { right: 480 } }));

        const [x, y] = project(plan.items.get('repository:lint').point, plan.camera, basis(plan.camera),
            { width: 1440, height: 900 });
        assert.ok(x > 20 && x < 960 && y > 150 && y < 760, `${x} ${y}`);
    });
}

test('Systems puts repositories below all columns, and on a phone behind the projects of their owner', () => {
    const model = buildModel(repositories());

    const wide = layoutScene(model, viewOf(1440, 900, { form: 'systems' }));
    const phone = layoutScene(model, viewOf(390, 844, { form: 'systems' }));

    const height = (plan, id) => plan.items.get(id).point[1];
    const lowest = Math.min(...model.owners.flatMap(owner => [owner, ...owner.satellites])
        .map(entry => height(wide, entry.id)));
    for (const { id } of model.repositories) assert.ok(height(wide, id) < lowest, id);

    const rows = ['project:kit', 'project:app', 'repository:lint', 'publication:solo', 'repository:labs/spec'];
    assert.deepEqual(rows.toSorted((left, right) => height(phone, right) - height(phone, left)), rows);
});

test('the owner filter also applies to repositories', () => {
    const model = buildModel(repositories());

    const galaxies = layoutScene(model, viewOf(1440, 900, { depth: 1, domain: 'labs' }));

    assert.ok(galaxies.items.has('repository:labs/spec'));
    assert.equal([...galaxies.items.keys()].some(id => id === 'repository:lint' || id.startsWith('unnamed:domain:me')), false);
    assert.deepEqual(arrangeRepositories(model.repositories, { domain: 'labs' }).map(item => item.name), ['spec']);
});

test('repositories are found by text, in their own order or by name', () => {
    const { repositories: list } = buildModel(repositories());
    const reversed = list.toReversed();

    assert.deepEqual(arrangeRepositories(reversed, {}).map(item => item.name), ['spec', 'lint']);
    assert.deepEqual(arrangeRepositories(reversed, { order: 'name' }).map(item => item.name), ['lint', 'spec']);
    assert.deepEqual(arrangeRepositories(reversed, { query: ' FILES ' }).map(item => item.name), ['lint']);
});

test('grains and solids are complete triangles and points without broken numbers', () => {
    const shapes = [[grains(), 8, 1], [solids(), SOLID_FLOATS, 3]];

    for (const [{ data, ranges }, floats, corners] of shapes) {
        assert.ok(data.every(Number.isFinite));
        assert.equal(Object.values(ranges).reduce((sum, [, size]) => sum + size, 0) * floats, data.length);
        assert.ok(Object.values(ranges).every(([, size]) => size > 0 && size % corners === 0));
    }
});

test('a repository without an icon gets the crystal, and its own icon has no rings', () => {
    const elements = [{ geometry: { shape: 'circle', center: [0, 0], radius: 9 } }];
    const catalog = { lint: { radius: 40, accent: { dark: '#fff', light: '#000' }, elements } };

    assert.equal(artworkOf(catalog, { kind: 'repository' }).radius, 42);
    assert.deepEqual(artworkOf(catalog, { kind: 'repository', icon: 'lint' }).layers, [{ elements }]);
    assert.equal(artworkOf(catalog, { kind: 'project', icon: 'lint' }), catalog.lint);
    assert.equal(artworkOf(catalog, { kind: 'project' }), null);
});

/** Two owners with seven projects each and names of common lengths. */
function crowded() {
    const state = fixture();
    state.nodes = state.nodes.slice(0, 2);
    state.edges = [];
    state.sections = [];

    for (const domain of ['labs', 'me']) {
        for (let index = 0; index < 7; index++) {
            state.nodes.push({ id: `project:${domain}-${index}`, kind: 'project', domain, label: `${domain} ${index}`,
                x: 1, y: 1 });
        }
    }

    return buildModel(state);
}

const LABELS = new Map([...crowded().owners.map(({ id }) => [id, 32]), ['domain:labs', 40], ['domain:me', 40]]);
const PHONE = { left: 14, right: 14, top: 190, bottom: 240, dock: 230 };

/** Where an entry stands on the stage after the reader turned the field. */
const turned = (plan, point, yaw, size) => {
    const camera = { ...plan.camera, yaw: plan.camera.yaw + yaw };

    return project(point, camera, basis(camera), size);
};

for (const [width, height, insets] of [[1440, 900, { left: 60, right: 20, top: 150, bottom: 110, dock: 90 }],
    [390, 844, PHONE]]) {
    test(`the field of ${width} pixels turns around a chosen owner or the middle of both`, () => {
        const size = { width, height };
        const middle = (insets.left + width - insets.right) / 2;

        for (const domain of ['labs', 'me', null]) {
            const plan = layoutScene(crowded(), viewOf(width, height, { domain, insets, labels: LABELS }));
            const hubs = plan.hubs.map(hub => hub.center);
            const point = [0, 1, 2].map(axis => hubs.reduce((sum, hub) => sum + hub[axis], 0) / hubs.length);
            const [x, y] = turned(plan, point, 0, size);

            assert.ok(Math.abs(x - middle) < .5, `${domain}: ${x} instead of ${middle}`);
            assert.ok(y > insets.top && y < height - insets.bottom);
            for (const yaw of [1, 2, 3, 4, 5, 6]) {
                const place = turned(plan, point, yaw, size);
                assert.ok(Math.hypot(place[0] - x, place[1] - y) < .5, `${domain} moves at ${yaw}`);
            }
        }
    });
}

/** Areas of the artwork and of the names that the stage shows. */
function areas(plan, size, { ids = [...plan.items.keys()], named = () => true } = {}) {
    return ids.map(id => {
        const { point, size: artwork } = plan.items.get(id);
        const [x, y, , depth] = turned(plan, point, 0, size);
        const half = artwork * Math.min(2.2, Math.max(.5, plan.camera.distance / depth)) / 2;
        const label = LABELS.get(id);

        return { id, boxes: [[x - half, x + half, y - half, y + half],
            ...(named(id) ? [[x - label, x + label, y + half + 4, y + half + 19]] : [])] };
    });
}

/** Pairs of entries that cover each other by more than a hairline. */
const covered = entries => entries.flatMap((first, index) => entries.slice(index + 1)
    .filter(second => first.boxes.some(a => second.boxes.some(b =>
        Math.min(a[1], b[1]) - Math.max(a[0], b[0]) > 2 && Math.min(a[3], b[3]) - Math.max(a[2], b[2]) > 2)))
    .map(second => `${first.id} / ${second.id}`));

test('a phone shows two owners without names or artwork on top of each other', () => {
    const size = { width: 390, height: 844 };

    for (const domain of [null, 'labs', 'me']) {
        const plan = layoutScene(crowded(), viewOf(390, 844, { domain, insets: PHONE, labels: LABELS }));
        assert.deepEqual(covered(areas(plan, size)), []);
    }
});

test('an open owner on a phone keeps its projects apart above the details', () => {
    const size = { width: 390, height: 844 };
    const plan = layoutScene(crowded(), viewOf(390, 844, {
        focus: 'domain:me', insets: PHONE, labels: LABELS, panel: { bottom: 480 },
    }));
    const ids = [...plan.items.keys()].filter(id => id === 'domain:me' || id.startsWith('project:me'));
    const entries = areas(plan, size, { ids, named: id => id === 'domain:me' });

    assert.equal(ids.length, 8);
    assert.deepEqual(covered(entries), []);
    for (const { id, boxes: [[left, right, , bottom]] } of entries) {
        assert.ok(left >= 0 && right <= 390 && bottom <= 844 - 480, `${id} leaves the free area`);
    }
});
