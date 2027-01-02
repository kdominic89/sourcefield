import assert from 'node:assert/strict';
import test from 'node:test';
import { contributionRhythm, projectChanges } from '../runtime/activity.js';
import { destination, detailContent, kindLabel, summary } from '../runtime/details.js';
import { LAYERS, buildModel } from '../runtime/model.js';
import { familyOptions, familyTargets } from '../runtime/packages.js';
import { arrangeProjects } from '../runtime/projects.js';
import { closestUse, findTechnology } from '../runtime/setup.js';
import { svgDocument } from './support/svg-document.mjs';

globalThis.document = svgDocument;

/** A project with a technology, a NuGet family with a planned package, and one npm section. */
function sampleModel(connections = []) {
    const row = {
        label: 'Toolkit', name: '@kit/core', group: 'Base', selector: 'latest', version: '2.0.0',
            summary: 'Shared base',
        url: 'https://www.npmjs.com/package/@kit/core/v/2.0.0', status: 'live', verified: true, deprecated: false,
        metrics: [{ kind: 'downloads', period: 'last-week', value: 1200 }],
    };

    return buildModel({
        profile: { variant: 'personal' }, stats: {},
        packages: [{ owner: 'one', id: 'Kit.Core', version: '1.0.0', total_downloads: 1500 }],
        nodes: [
            { id: 'domain:one', kind: 'domain', domain: 'one', label: 'One', x: 1, y: 1 },
            { id: 'project:kit', kind: 'project', domain: 'one', label: 'Kit', visibility: 'public', x: 2, y: 2,
                display_stack: ['SQL', 'Zig'], details: ['Notes'], url: 'https://github.com/one/kit' },
            { id: 'technology:sql', kind: 'technology', label: 'SQL', tags: ['database'], x: 3, y: 3 },
            { id: 'package:Kit.Core', kind: 'package', domain: 'one', label: 'Kit.Core', x: 4, y: 4 },
            { id: 'publication:kit', kind: 'publication', domain: 'one', label: 'Kit', x: 5, y: 5,
                url: 'https://github.com/one/kit',
                family_info: { badges: [], package_icons: {}, planned: [
                    { id: 'Kit.Next', label: 'Kit.Next', summary: 'Later' }, { id: 'kit.core', label: 'Kit.Core' },
                ] } },
        ],
        edges: [
            ...connections,
            { from: 'technology:sql', to: 'project:kit', kind: 'targets', purpose: 'Supported <server>' },
            { from: 'technology:sql', to: 'project:kit', kind: 'integrates' },
            { from: 'project:kit', to: 'publication:kit', kind: 'publishes' },
            { from: 'publication:kit', to: 'package:Kit.Core', kind: 'publishes' },
        ],
        sections: [{ id: 'kit-npm', project: 'kit', domain: 'one', label: 'Kit npm', provider: 'npm', count: 1,
            rows: [row, { ...row, selector: 'next', version: '3.0.0-rc.1', status: 'fallback', deprecated: true,
                url: 'https://www.npmjs.com/package/@kit/core/v/3.0.0-rc.1' }] }],
    });
}

const viewOf = (model, state = {}) => ({
    model, state, timeline: null, color: () => 'red', ownerColor: () => 'blue', ownerName: () => '',
    artwork: () => svgDocument.createElement('svg'),
});
const textOf = nodes => nodes.map(node => node.textContent);
const find = (node, tag) => [...node.tag === tag ? [node] : [],
    ...(node.children ?? []).filter(child => child.children).flatMap(child => find(child, tag))];

test('a planned package belongs to its family but not to the field', () => {
    const model = sampleModel();
    const [family] = model.families;
    const [owner] = model.owners;

    assert.deepEqual(family.packages.map(member => [member.label, member.status]),
        [['Kit.Core', 'live'], ['Kit.Next', 'planned']]);
    assert.equal(owner.satellites.some(member => member.label === 'Kit.Next'), false);
    assert.equal(model.byId.get('package:Kit.Next').parent, owner);
});

test('project details explain technologies by role and purpose as text', () => {
    const model = sampleModel();

    const content = detailContent(viewOf(model), model.byId.get('project:kit'));

    assert.ok(textOf(content).includes('SQLSupported <server>'));
    assert.deepEqual(content.filter(node => node.tag === 'h3').map(node => node.textContent),
        ['Built with', 'Integrates with', 'Supports', '1 NuGet package', '1 npm package', 'Planned packages']);
    assert.ok(textOf(content).includes('Notes'));
});

test('package details keep counters with their period and every channel with its own link', () => {
    const model = sampleModel();
    const member = model.byId.get('package:npm:@kit/core');

    const content = detailContent(viewOf(model), member);

    assert.equal(kindLabel(member), 'npm package');
    assert.equal(summary(member, LAYERS), 'Shared base');
    assert.ok(textOf(content).includes('1,200 downloads (last-week)'));
    assert.deepEqual(content.flatMap(node => find(node, 'a')).map(link => link.attributes.href), [
        'https://www.npmjs.com/package/@kit/core/v/2.0.0', 'https://www.npmjs.com/package/@kit/core/v/3.0.0-rc.1',
    ]);
    assert.deepEqual(content.flatMap(node => find(node, 'code')).map(node => node.textContent),
        ['npm install @kit/core@2.0.0', 'npm install @kit/core@3.0.0-rc.1']);
});

test('project details name an approved maintainer', () => {
    const model = sampleModel();
    const maintainer = { username: 'maintainer', role: 'Core maintainer', url: 'https://github.com/maintainer' };

    const content = detailContent(viewOf(model, { organizations: [{ id: 'one', maintainer }] }),
        model.byId.get('project:kit'));

    assert.ok(textOf(content).includes('maintainer / Core maintainer'));
});

test('links lead only to public pages and say where', () => {
    assert.equal(destination({ kind: 'project', url: 'javascript:alert(1)' }), null);
    assert.equal(destination({ kind: 'project', url: 'https://github.com/one/kit' }).label, 'Open on GitHub');
    assert.equal(destination({ kind: 'project', url: 'https://example.org' }).label, 'Open website');
    assert.equal(destination({ kind: 'package', provider: 'ghcr', url: 'https://ghcr.io/x' }).label,
        'Open current listing');
});

test('a version of a NuGet package leads to its own page', () => {
    const model = buildModel({
        profile: { variant: 'personal' }, stats: {}, edges: [
            { from: 'publication:kit', to: 'package:Kit.Core', kind: 'publishes' },
        ],
        packages: [{ owner: 'one', id: 'Kit.Core', version: '2.0.0', total_downloads: 0 }],
        release_lines: { 'one/kit': [{ major: 2, frameworks: [10, 11], versions: { 'kit.core': '2.0.0' } }] },
        nodes: [
            { id: 'domain:one', kind: 'domain', domain: 'one', label: 'One', x: 1, y: 1 },
            { id: 'package:Kit.Core', kind: 'package', domain: 'one', label: 'Kit.Core', x: 4, y: 4,
                url: 'https://www.nuget.org/packages/Kit.Core/' },
            { id: 'publication:kit', kind: 'publication', domain: 'one', label: 'Kit', x: 5, y: 5,
                url: 'https://github.com/one/kit' },
        ],
    });

    const links = detailContent(viewOf(model), model.byId.get('package:Kit.Core')).flatMap(node => find(node, 'a'));

    assert.deepEqual(links.map(link => [link.attributes.href, link.children[0].textContent,
        link.children[1].textContent]),
        [['https://www.nuget.org/packages/Kit.Core/2.0.0/', '2.0.0', '.NET 10 / 11']]);
});

const project = (id, { domain = 'one', downloads = null, packages = [] } = {}) =>
    ({ id, name: id, label: id, text: '', domain, downloads, packages });

test('leading projects come first, and large cards need enough others', () => {
    const many = Array.from({ length: 11 }, (_, index) => project(`p${index}`));
    const featured = ['p5', 'p2'];
    const names = options => arrangeProjects(many, { featured, ...options }).list.map(item => item.id);

    assert.deepEqual(names().slice(0, 3), ['p5', 'p2', 'p0']);
    assert.equal(arrangeProjects(many, { featured }).leads, 3);
    assert.equal(arrangeProjects(many.slice(0, 7), { featured }).leads, 0);
    assert.deepEqual(names({ order: 'name' }).slice(0, 2), ['p0', 'p1']);
    assert.deepEqual(names({ query: 'P10' }), ['p10']);
    assert.deepEqual(names({ domain: 'other' }), []);
});

test('five small cards share the row below three large ones', () => {
    const entries = count => Array.from({ length: count }, (_, index) =>
        ({ id: `project:${index}`, name: `Project ${index}`, domain: 'me', packages: [] }));
    const arranged = (count, options) =>
        arrangeProjects(entries(count), { featured: ['project:5', 'project:1', 'project:3'], ...options });

    assert.deepEqual([7, 8, 9, 15].map(count => [arranged(count).leads, arranged(count).row]),
        [[0, 4], [3, 5], [3, 4], [3, 4]]);
    assert.deepEqual(arranged(8).list.slice(0, 4).map(entry => entry.id),
        ['project:5', 'project:1', 'project:3', 'project:0']);
    assert.equal(arranged(8, { order: 'name' }).row, 4);
    assert.equal(arranged(8, { featured: ['project:5', 'project:1'] }).row, 4);
});

test('the builder offers add-ons for NuGet and single packages elsewhere', () => {
    const [nuget, npm] = sampleModel().families;

    assert.equal(familyOptions(nuget).title, 'Add-ons');
    assert.equal(familyOptions(nuget).base.label, 'Kit.Core');
    assert.deepEqual(familyOptions(npm).list.map(option => [option.key, option.name]), [['@kit/core', 'Toolkit']]);
    assert.deepEqual(familyTargets(npm), ['latest', 'next']);
});

test('contributions give active days, the longest streak and the busiest times', () => {
    const activity = [['2026-01-30', 2], ['2026-01-31', 5], ['2026-02-01', 0], ['2026-02-02', 9]]
        .map(([date, count]) => ({ date, count }));

    const rhythm = contributionRhythm(activity);

    assert.deepEqual([rhythm.active, rhythm.streak, rhythm.busiest.date, rhythm.month],
        [3, 2, '2026-02-02', ['2026-02', 9]]);
});

test('changes of one day are grouped by project, and unknown packages keep their own name', () => {
    const step = { from: '1.0.0', to: '1.1.0' };
    const change = (provider, id) => ({ project: false, provider, id, label: id, added: 0, removed: 0, steps: [step] });

    const groups = projectChanges([change('nuget', 'Kit.Core'), change('npm', '@kit/core'), change('npm', 'gone')],
        sampleModel());

    assert.deepEqual(groups.map(group => [group.name, group.steps.length]), [['Kit', 1], ['gone', 1]]);
});

test('a stack name finds its technology and counts each project once', () => {
    const model = sampleModel();
    const technologies = [{ id: 'technology:x', name: 'Go modules' }, ...model.technologies];

    assert.equal(findTechnology(technologies, 'sql').name, 'SQL');
    assert.equal(findTechnology(technologies, 'Go').name, 'Go modules');
    assert.equal(findTechnology(technologies, 'Zig'), null);
    assert.equal(closestUse(model.technologies[0]).text, 'Used by 1 project');
    assert.equal(closestUse(null).text, '');
});

test('package details link each explicit role with the purpose of that package', () => {
    const model = sampleModel([
        { from: 'technology:sql', to: 'package:Kit.Core', kind: 'targets', purpose: 'Storage <adapter>' },
        { from: 'technology:sql', to: 'package:Kit.Core', kind: 'integrates' },
    ]);

    const content = detailContent(viewOf(model), model.byId.get('package:Kit.Core'));

    assert.ok(textOf(content).includes('SQLStorage <adapter>'));
    assert.ok(textOf(content).includes('SQL'));
    assert.deepEqual(content.flatMap(node => find(node, 'button')).map(button => button.dataset.open).filter(Boolean),
        ['technology:sql', 'technology:sql', 'project:kit']);
    assert.deepEqual(textOf(content.filter(node => node.tag === 'h3')),
        ['Install', 'Integrates with', 'Supports', 'Part of']);
});

test('a package does not inherit the roles of its parent or its siblings', () => {
    const model = sampleModel([{ from: 'technology:sql', to: 'package:Kit.Core', kind: 'targets' }]);

    const content = detailContent(viewOf(model), model.byId.get('package:npm:@kit/core'));

    assert.ok(!textOf(content).includes('Supports'));
    assert.ok(!textOf(content).includes('Integrates with'));
});
