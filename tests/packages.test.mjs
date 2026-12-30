import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import test from 'node:test';
import { dailyHistory, downloadCurve, joinedPackages } from '../runtime/history.js';
import { buildModel, publishedPackages } from '../runtime/model.js';
import { PROVIDER_LABELS, countUnits, installation } from '../runtime/providers.js';

const EXPECTED = {
    nuget: ['Example.Lib', '1.0.0', ['dotnet add package Example.Lib --version 1.0.0']],
    npm: ['@example/lib', '1.0.0', ['npm install @example/lib@1.0.0']],
    'crates-io': ['example_lib', '1.0.0', ['cargo add example_lib@1.0.0']],
    pypi: ['Example.Tools', '1.0.0', ['python -m pip install Example.Tools==1.0.0']],
    'go-modules': ['example.org/lib/v2', 'v2.0.0', ['go get example.org/lib/v2@v2.0.0']],
    packagist: ['example/lib', '1.0.0', ['composer require example/lib:1.0.0']],
    hex: ['example_lib', '1.0.0', ['{:example_lib, "~> 1.0.0"}']],
    opam: ['example-lib', '2.0~beta', ['opam install example-lib.2.0~beta']],
    luarocks: ['example/lib', '2.0-1', ['luarocks install example/lib 2.0-1']],
    'maven-central': ['org.example:demo', '1.0.0', ['<dependency>', '  <groupId>org.example</groupId>',
        '  <artifactId>demo</artifactId>', '  <version>1.0.0</version>', '</dependency>']],
    'github-releases': ['example/demo', 'releases/v2', ['gh release download releases/v2 --repo example/demo']],
    ghcr: ['example/demo', 'stable', ['docker pull ghcr.io/example/demo:stable']],
    'docker-hub': ['example/demo', 'stable', ['docker pull example/demo:stable']],
    'vscode-marketplace': ['example.demo', '1.0.0', ['code --install-extension example.demo@1.0.0']],
    'open-vsx': ['example.demo', '1.0.0', []],
    homebrew: ['formula/libsigc++@2', '2.12.1', ['brew install libsigc++@2']],
    winget: ['Example.Demo', '1.0.0', ['winget install --id Example.Demo --exact --version 1.0.0']],
    'mcp-registry': ['org.example/demo', '1.0.0', []],
};

test('every provider has an installation or none on purpose', () => {
    assert.deepEqual(Object.keys(EXPECTED).sort(), Object.keys(PROVIDER_LABELS).sort());

    for (const [provider, [name, version, lines]] of Object.entries(EXPECTED)) {
        assert.deepEqual(installation(provider, [[name, version]]).lines, lines, provider);
    }

    assert.deepEqual(installation('homebrew', [['cask/demo', '1']]).lines, ['brew install --cask demo']);
    assert.equal(installation('hex', [['demo', '1.0.0']]).file, 'mix.exs');
});

test('several npm packages share one command, NuGet packages do not', () => {
    const list = [['a', '1.0.0'], ['b', '2.0.0']];

    assert.deepEqual(installation('npm', list).lines, ['npm install a@1.0.0 b@2.0.0']);
    assert.equal(installation('nuget', list).lines.length, 2);
});

for (const text of ['a;b', 'a b', '$(a)', '`a`', '-a', 'a|b', 'a&b', 'a>b', "a'b", 'a"b', 'a\nb', '', null, '~a',
    'a*']) {
    test(`no command contains ${JSON.stringify(text)}`, () => {
        for (const provider of Object.keys(PROVIDER_LABELS)) {
            assert.deepEqual(installation(provider, [['name', text]]).lines, [], provider);
            if (text !== null) assert.deepEqual(installation(provider, [[text, '1.0.0']]).lines, [], provider);
        }
    });
}

test('counts use the unit of their source', () => {
    assert.equal(countUnits('nuget', 1), '1 NuGet package');
    assert.equal(countUnits('go-modules', 2), '2 Go modules');
    assert.equal(countUnits('docker-hub', 1200), '1,200 Docker Hub images');
});

const row = (id, values, extra = {}) =>
    ({ provider: 'nuget', id, kind: 'downloads', period: 'lifetime', values, ...extra });
const timeline = {
    dates: ['2026-01-01', '2026-01-02', '2026-01-05', '2026-01-09'],
    since: { nuget: { '2026-01-09': '2026-01-05' } },
    series: [
        row('A', [100, 110, 115, 155]), row('B', [null, 1000, 1002, 1002]),
        row('C', [5, 6, 7, 8], { provider: 'npm', period: 'last-week' }),
    ],
    changes: [
        { date: '2026-01-01', kind: 'project-added', id: 'demo', label: 'Demo' },
        { date: '2026-01-01', kind: 'package-added', provider: 'nuget', id: 'A' },
        { date: '2026-01-02', kind: 'package-added', provider: 'nuget', id: 'B' },
        { date: '2026-01-02', kind: 'version', provider: 'nuget', id: 'B', channel: 'latest', to: '1.0.0' },
        { date: '2026-01-05', kind: 'baseline', provider: 'nuget', id: 'A', channel: '10', to: '1.0.0' },
        { date: '2026-01-09', kind: 'version', provider: 'nuget', id: 'A', channel: 'latest', from: '1.0.0',
            to: '1.1.0' },
        { date: '2026-01-09', kind: 'version', provider: 'nuget', id: 'A', channel: '10', from: '1.0.0', to: '1.1.0' },
    ],
};

test('the curve adds lifetime counters of one provider only', () => {
    assert.deepEqual(downloadCurve(timeline, '2026-01-07').map(point => point.value), [100, 1110, 1117]);
    assert.deepEqual(downloadCurve(timeline, '2026-01-09', new Set(['B'])).map(point => point.value),
        [1000, 1002, 1002]);
    assert.deepEqual(downloadCurve(timeline, '2025-12-31'), []);
    assert.deepEqual([...joinedPackages(timeline, '2026-01-09')], [['2026-01-02', 1]]);
});

test('every calendar day is listed, and a first number is not growth', () => {
    const { days } = dailyHistory(timeline);

    assert.equal(days.length, 8);
    assert.deepEqual(days.map(day => day.gain), [10, 0, 0, 7, 0, 0, 0, 40]);
});

test('a jump after a standstill belongs to its whole period', () => {
    const { days, periods } = dailyHistory(timeline);

    assert.deepEqual(periods, [{ from: '2026-01-06', to: '2026-01-09', days: 4, gain: 40 }]);
    assert.equal(days.filter(day => day.period).length, 4);
});

test('a release appears once, and first records are no changes', () => {
    const { days } = dailyHistory(timeline);
    const items = days.flatMap(day => day.items.map(item => [day.date, item.id, item.added, item.steps]));

    assert.deepEqual(items, [
        ['2026-01-02', 'B', true, []], ['2026-01-09', 'A', false, [{ from: '1.0.0', to: '1.1.0' }]],
    ]);
});

test('package facts follow the published lines and sections without a project stay separate', async () => {
    const url = 'https://github.com/example/demo';
    const node = (id, kind, extra) => ({ id, kind, domain: 'one', label: id, x: 1, y: 1, ...extra });
    const section = (id, project) => ({
        id, domain: 'one', label: id, provider: 'npm', layout: 'compact', count: 1, ...(project && { project }),
        rows: ['latest', 'next'].map((selector, index) => ({
            name: `@${id}/lib`, label: 'Lib', group: '', selector, version: index ? '' : '1.0.0',
            url: index ? null : `https://www.npmjs.com/package/@${id}/lib/v/1.0.0`,
            status: index ? 'planned' : 'live', deprecated: false, verified: false,
        })),
    });
    const model = buildModel({
        nodes: [
            node('domain:one', 'domain'), node('project:demo', 'project', { url }),
            node('publication:demo', 'publication', { url }),
                node('package:Demo.Lib', 'package', { label: 'Demo.Lib' }),
        ],
        edges: [{ from: 'publication:demo', to: 'package:Demo.Lib', kind: 'publishes' }],
        packages: [{ id: 'demo.lib', version: '2.0.0', total_downloads: 12 }],
        release_lines: { 'example/demo': [{ major: 2, frameworks: [10, 11], versions: { 'demo.lib': '2.0.0' } }] },
        sections: [section('own', 'demo'), section('free')],
    });

    const [library, own, free] = model.families;

    assert.equal(model.downloads, 12);
    assert.deepEqual(library.packages[0].versions.map(item => [item.version, item.target]),
        [['2.0.0', '.NET 10 / 11']]);
    assert.equal(own.owner.id, 'project:demo');
    assert.deepEqual(own.packages[0].versions.map(item => item.target), ['latest']);
    assert.equal(free.owner, null);
    assert.equal(model.byId.get('package:npm:@free/lib').parent, undefined);
    assert.equal(model.byId.get('publication:demo').id, 'project:demo');
    assert.equal(publishedPackages(model.owners[0].packages).length, 2);
});

test('the documented command sources name every provider with an installation', async () => {
    const sources = await readFile(new URL('../SOURCES.md', import.meta.url), 'utf8');

    for (const [provider, [, , lines]] of Object.entries(EXPECTED)) {
        assert.equal(sources.includes(`| ${PROVIDER_LABELS[provider]} | http`), lines.length > 0, provider);
    }
});
